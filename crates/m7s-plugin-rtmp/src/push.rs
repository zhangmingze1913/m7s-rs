//! RTMP push-out client (publish a local stream to a remote RTMP server).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Result, anyhow, bail};
use m7s_sdk::TagStream;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use crate::amf0::{self, Amf0};
use crate::chunk::{self, ChunkReader, ChunkWriter, RtmpMessage};

#[derive(Clone)]
pub struct PushStatus {
    pub id: u64,
    pub stream: String,
    pub url: String,
    pub started_ms: i64,
    pub bytes: u64,
    pub tags: u64,
    pub running: bool,
    pub error: String,
}

type PushRegistry = HashMap<u64, (PushStatus, Arc<AtomicBool>)>;
fn registry() -> &'static Mutex<PushRegistry> {
    static REG: OnceLock<Mutex<PushRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Start a push job. `stream` is the local source; errors are reported through
/// `list()`.
pub fn start(stream: Arc<dyn TagStream>, stream_key: String, url: String) -> u64 {
    let id = next_id();
    let stop = Arc::new(AtomicBool::new(false));
    registry().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        (
            PushStatus {
                id,
                stream: stream_key,
                url: url.clone(),
                started_ms: now_ms(),
                bytes: 0,
                tags: 0,
                running: true,
                error: String::new(),
            },
            stop.clone(),
        ),
    );
    tokio::spawn(async move {
        let result = run(stream, &url, stop, id).await;
        let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((status, _)) = reg.get_mut(&id) {
            status.running = false;
            if let Err(e) = result {
                status.error = e.to_string();
                log::warn!("RTMP push {url} stopped: {e:#}");
            }
        }
    });
    id
}

pub fn list() -> Vec<Value> {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|(s, _)| {
            json!({
                "id": s.id,
                "stream": s.stream,
                "url": s.url,
                "running": s.running,
                "bytes": s.bytes,
                "tags": s.tags,
                "started": s.started_ms,
                "error": s.error,
            })
        })
        .collect()
}

pub fn stop(id: u64) -> bool {
    let reg = registry().lock().unwrap_or_else(|e| e.into_inner());
    match reg.get(&id) {
        Some((_, stop)) => {
            stop.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

fn credentials(stream: &mut PushStatus, bytes: usize, tags: u64) {
    stream.bytes += bytes as u64;
    stream.tags += tags;
}

/// Run one push connection until the source ends or `stop` is set.
pub async fn run(
    stream: Arc<dyn TagStream>,
    url: &str,
    stop: Arc<AtomicBool>,
    job_id: u64,
) -> Result<()> {
    let rest = url
        .strip_prefix("rtmp://")
        .ok_or_else(|| anyhow!("only rtmp:// URLs are supported"))?;
    let (authority, path) = rest
        .split_once('/')
        .ok_or_else(|| anyhow!("RTMP URL must contain /app/stream"))?;
    let (app, name) = path
        .split_once('/')
        .ok_or_else(|| anyhow!("RTMP URL must contain /app/stream"))?;
    let name = name.split('?').next().unwrap_or(name);
    let addr = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:1935")
    };
    let mut tcp = TcpStream::connect(&addr).await?;
    tcp.set_nodelay(true)?;
    chunk::client_handshake(&mut tcp).await?;
    let (mut rd, mut wr) = tcp.into_split();
    let mut reader = ChunkReader::new();
    let mut out = ChunkWriter::new();

    // Set incoming chunk size for the peer before switching our writer.
    send_control(&mut out, &mut wr, 1, (4096u32).to_be_bytes().to_vec()).await?;
    out.set_chunk_size(4096);

    send_command(
        &mut out,
        &mut wr,
        "connect",
        1.0,
        vec![Amf0::Object(vec![
            ("app".into(), Amf0::String(app.to_string())),
            (
                "tcUrl".into(),
                Amf0::String(format!("rtmp://{authority}/{app}")),
            ),
            ("flashVer".into(), Amf0::String("FMLE/3.0".into())),
            ("fpad".into(), Amf0::Boolean(false)),
            ("audioCodecs".into(), Amf0::Number(0x0400 as f64)),
            ("videoCodecs".into(), Amf0::Number(0x0080 as f64)),
        ])],
    )
    .await?;
    expect_result(&mut reader, &mut rd, "_result").await?;

    send_command(&mut out, &mut wr, "createStream", 2.0, vec![Amf0::Null]).await?;
    let values = expect_result(&mut reader, &mut rd, "_result").await?;
    let stream_id = values
        .iter()
        .rev()
        .find_map(|v| v.as_f64())
        .filter(|v| *v > 0.0)
        .unwrap_or(1.0) as u32;
    send_command_stream(
        &mut out,
        &mut wr,
        "publish",
        3.0,
        stream_id,
        vec![
            Amf0::Null,
            Amf0::String(name.to_string()),
            Amf0::String("live".into()),
        ],
    )
    .await?;
    expect_publish_start(&mut reader, &mut rd).await?;

    if let Some(meta) = stream.metadata() {
        let msg = RtmpMessage {
            type_id: 18,
            stream_id,
            timestamp: meta.timestamp,
            payload: meta.data,
        };
        out.write_message(&mut wr, &msg).await?;
    }
    let mut tag_reader = stream.tag_reader();
    let mut sent_tags = 0u64;
    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let mut got = false;
        while let Some(tag) = tag_reader.try_next() {
            got = true;
            let msg = RtmpMessage {
                type_id: tag.tag_type,
                stream_id,
                timestamp: tag.timestamp,
                payload: tag.data,
            };
            let len = msg.payload.len();
            out.write_message(&mut wr, &msg).await?;
            sent_tags += 1;
            if job_id > 0 {
                if let Ok(mut reg) = registry().lock() {
                    if let Some((status, _)) = reg.get_mut(&job_id) {
                        credentials(status, len, 1);
                    }
                }
            }
        }
        if !got {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
    let _ = wr.shutdown().await;
    if sent_tags == 0 {
        bail!("push closed without tags");
    }
    Ok(())
}

async fn send_command<W>(
    out: &mut ChunkWriter,
    wr: &mut W,
    name: &str,
    tx: f64,
    args: Vec<Amf0>,
) -> Result<()>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    send_command_stream(out, wr, name, tx, 0, args).await
}

async fn send_command_stream<W>(
    out: &mut ChunkWriter,
    wr: &mut W,
    name: &str,
    tx: f64,
    stream_id: u32,
    args: Vec<Amf0>,
) -> Result<()>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    let mut values = vec![Amf0::String(name.to_string()), Amf0::Number(tx)];
    values.extend(args);
    let mut payload = Vec::new();
    for value in values {
        payload.extend_from_slice(&amf0::encode(&value));
    }
    out.write_message(
        wr,
        &RtmpMessage {
            type_id: 20,
            stream_id,
            timestamp: 0,
            payload,
        },
    )
    .await
}

async fn send_control<W>(
    out: &mut ChunkWriter,
    wr: &mut W,
    type_id: u8,
    payload: Vec<u8>,
) -> Result<()>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    out.write_message(
        wr,
        &RtmpMessage {
            type_id,
            stream_id: 0,
            timestamp: 0,
            payload,
        },
    )
    .await
}

async fn expect_result<R>(reader: &mut ChunkReader, rd: &mut R, expected: &str) -> Result<Vec<Amf0>>
where
    R: tokio::io::AsyncRead + Unpin,
{
    for _ in 0..32 {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), reader.read_message(rd))
            .await
            .map_err(|_| anyhow!("RTMP response timeout"))??;
        if msg.type_id != 20 {
            if msg.type_id == 1 && msg.payload.len() >= 4 {
                let size = u32::from_be_bytes([
                    msg.payload[0],
                    msg.payload[1],
                    msg.payload[2],
                    msg.payload[3],
                ]) as usize;
                reader.set_chunk_size(size);
            }
            continue;
        }
        let values = amf0::decode_all(&msg.payload)?;
        if values
            .first()
            .and_then(Amf0::as_str)
            .is_some_and(|name| name == expected)
        {
            return Ok(values);
        }
        if values
            .first()
            .and_then(Amf0::as_str)
            .is_some_and(|name| name == "_error")
        {
            bail!("RTMP command error: {:?}", values);
        }
    }
    bail!("RTMP response not received")
}

async fn expect_publish_start<R>(reader: &mut ChunkReader, rd: &mut R) -> Result<()>
where
    R: tokio::io::AsyncRead + Unpin,
{
    for _ in 0..32 {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), reader.read_message(rd))
            .await
            .map_err(|_| anyhow!("publish start timeout"))??;
        if msg.type_id != 20 {
            continue;
        }
        let values = amf0::decode_all(&msg.payload)?;
        if values.first().and_then(Amf0::as_str) == Some("onStatus") {
            let code = values
                .iter()
                .find_map(|v| v.get("code"))
                .and_then(Amf0::as_str)
                .unwrap_or("");
            if code == "NetStream.Publish.Start" {
                return Ok(());
            }
            if code.starts_with("NetStream.Publish.BadName") {
                bail!("RTMP publish rejected: {code}");
            }
        }
    }
    bail!("RTMP publish start not received")
}
