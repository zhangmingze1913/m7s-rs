//! RTMP push proxies: republish a local stream to a remote RTMP server.

use m7s_plugin_rtmp::amf0::{self, Amf0};
use m7s_plugin_rtmp::chunk::{ChunkWriter, RtmpMessage, client_handshake};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::AsyncWriteExt;

#[derive(Clone, Serialize)]
pub struct PushProxy {
    pub id: u64,
    pub stream: String,
    pub url: String,
    pub started: u64,
    pub status: String,
}

struct Entry {
    info: PushProxy,
    task: tokio::task::JoinHandle<()>,
    last_bytes: u64,
    last_ms: u64,
    bitrate_kbps: u64,
}

static PROXIES: OnceLock<Mutex<HashMap<u64, Entry>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn map() -> &'static Mutex<HashMap<u64, Entry>> {
    PROXIES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn command(name: &str, tx: f64, stream_id: u32, args: Vec<Amf0>) -> RtmpMessage {
    let mut payload = amf0::encode(&Amf0::String(name.to_string()));
    payload.extend_from_slice(&amf0::encode(&Amf0::Number(tx)));
    for value in args {
        payload.extend_from_slice(&amf0::encode(&value));
    }
    RtmpMessage {
        type_id: 20,
        timestamp: 0,
        stream_id,
        payload,
    }
}

fn parse_url(url: &str) -> Option<(String, String, String)> {
    let rest = url.strip_prefix("rtmp://")?;
    let (host, path) = rest.split_once('/')?;
    let (app, name) = path.split_once('/')?;
    let host = if host.contains(':') {
        host.to_string()
    } else {
        format!("{host}:1935")
    };
    Some((host, app.to_string(), name.to_string()))
}

async fn run(stream: Arc<crate::stream::Stream>, url: String, _name: String) -> anyhow::Result<()> {
    let (host, app, target) = parse_url(&url).ok_or_else(|| anyhow::anyhow!("bad rtmp url"))?;
    let tcp = tokio::net::TcpStream::connect(&host).await?;
    let mut tcp = tcp;
    client_handshake(&mut tcp).await?;
    let mut writer = ChunkWriter::new();
    writer.set_chunk_size(4096);
    let set_chunk = RtmpMessage {
        type_id: 1,
        timestamp: 0,
        stream_id: 0,
        payload: 4096u32.to_be_bytes().to_vec(),
    };
    writer.write_message(&mut tcp, &set_chunk).await?;
    let connect = command(
        "connect",
        1.0,
        0,
        vec![Amf0::Object(vec![
            ("app".to_string(), Amf0::String(app.clone())),
            ("tcUrl".to_string(), Amf0::String(url.clone())),
            ("flashVer".to_string(), Amf0::String("FMLE/3.0".to_string())),
        ])],
    );
    writer.write_message(&mut tcp, &connect).await?;
    let create = command("createStream", 2.0, 0, vec![]);
    writer.write_message(&mut tcp, &create).await?;
    let publish = command(
        "publish",
        3.0,
        1,
        vec![
            Amf0::Null,
            Amf0::String(target),
            Amf0::String("live".to_string()),
        ],
    );
    writer.write_message(&mut tcp, &publish).await?;
    let (_cache, mut rx) = stream.subscribe();
    loop {
        match rx.recv().await {
            Ok(tag) => {
                let msg = RtmpMessage {
                    type_id: tag.tag_type,
                    timestamp: tag.timestamp,
                    stream_id: 1,
                    payload: tag.data.clone(),
                };
                if writer.write_message(&mut tcp, &msg).await.is_err() {
                    break;
                }
            }
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => break,
        }
    }
    let _ = tcp.shutdown().await;
    Ok(())
}

pub fn start(
    streams: Arc<crate::stream::StreamManager>,
    app: &str,
    name: &str,
    url: &str,
) -> Option<u64> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let stream_path = format!("{app}/{name}");
    let mut url = url.to_string();
    if let Ok(key) = std::env::var("M7S_PUSH_KEY") {
        if !key.is_empty() && !url.contains('?') {
            url = format!("{url}?key={key}");
        }
    }
    if let Some(db) = crate::meta_db::global() {
        let _ = db.insert_push_proxy(&url, &stream_path);
    }
    let info = PushProxy {
        id,
        stream: stream_path,
        url: url.to_string(),
        started: crate::time::now_ms() as u64,
        status: "waiting".to_string(),
    };
    let url = url.to_string();
    let target = name.to_string();
    let (app, name) = (app.to_string(), name.to_string());
    let task = tokio::spawn(async move {
        // Wait for the source stream to appear (supports startup restore).
        while streams.get(&app, &name).is_none() {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        if let Some(e) = map().lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id) {
            e.info.status = "running".to_string();
        }
        loop {
            if let Some(stream) = streams.get(&app, &name) {
                if let Err(e) = run(stream, url.clone(), target.clone()).await {
                    log::warn!("push {id} {url}: {e:#}");
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        }
    });
    map().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        Entry {
            info,
            task,
            last_bytes: 0,
            last_ms: 0,
            bitrate_kbps: 0,
        },
    );
    Some(id)
}

pub fn list() -> Vec<PushProxy> {
    map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|e| e.info.clone())
        .collect()
}

/// Sample source-stream bytes and bitrate; returns id -> (bytes, subscribers, kbps).
pub fn sample(streams: &crate::stream::StreamManager) -> HashMap<u64, (u64, usize, u64)> {
    let now = crate::time::now_ms() as u64;
    let mut out = HashMap::new();
    let mut map = map().lock().unwrap_or_else(|e| e.into_inner());
    for (id, entry) in map.iter_mut() {
        let Some((app, name)) = entry.info.stream.split_once('/') else {
            continue;
        };
        let Some(stream) = streams.get(app, name) else {
            continue;
        };
        let bytes = stream.json()["bytes"].as_u64().unwrap_or(0);
        let subscribers = stream.subscriber_count();
        let dt = now.saturating_sub(entry.last_ms);
        if dt > 0 && entry.last_ms > 0 {
            entry.bitrate_kbps = bytes.saturating_sub(entry.last_bytes).saturating_mul(8) / dt;
        }
        entry.last_bytes = bytes;
        entry.last_ms = now;
        out.insert(*id, (bytes, subscribers, entry.bitrate_kbps));
    }
    out
}

pub fn stop(id: u64) -> bool {
    let entry = map().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    match entry {
        Some(e) => {
            e.task.abort();
            if let Some(db) = crate::meta_db::global() {
                let _ = db.delete_push_proxy(&e.info.stream);
            }
            true
        }
        None => false,
    }
}

/// Restart persisted push proxies at startup.
pub fn restore(streams: &Arc<crate::stream::StreamManager>) {
    let Some(db) = crate::meta_db::global() else {
        return;
    };
    let Ok(rows) = db.list_push_proxies() else {
        return;
    };
    for (url, stream) in rows {
        if let Some((app, name)) = stream.split_once('/') {
            let _ = start(streams.clone(), app, name, &url);
        }
    }
}
