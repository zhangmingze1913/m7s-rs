//! Built-in stress API (`/stress/api/*`).
//!
//! The production recommendation is still an external load generator
//! (`examples/rtmp_push_load`, `examples/flv_pull_load`). These endpoints
//! provide a bounded, in-process alternative for Apifox compatibility and
//! quick smoke tests:
//!
//! - `push`: synthetic H.264/AAC streams published into `StreamManager`;
//! - `pull`: HTTP-FLV readers against the local HTTP listener (or `url=`);
//! - `stop`/`count`/`status`: lifecycle and statistics.
//!
//! Tasks are bounded (`MAX_TASKS`) and removed by stop or on completion.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::stream::StreamManager;

const MAX_TASKS: usize = 2000;

struct PushTask {
    app: String,
    name: String,
    stop: Arc<AtomicBool>,
}

struct PullTask {
    url: String,
    stop: Arc<AtomicBool>,
    bytes: Arc<AtomicU64>,
    connected: Arc<AtomicU64>,
}

#[derive(Default)]
struct Inner {
    push: Vec<PushTask>,
    pull: Vec<PullTask>,
}

fn inner() -> &'static Mutex<Inner> {
    static INNER: OnceLock<Mutex<Inner>> = OnceLock::new();
    INNER.get_or_init(|| Mutex::new(Inner::default()))
}

/// Active task counts for `/stress/api/count`.
pub fn counts() -> Value {
    let g = inner().lock().unwrap_or_else(|e| e.into_inner());
    json!({"push": g.push.len(), "pull": g.pull.len()})
}

/// Detailed task status for `/stress/api/status`.
pub fn status() -> Value {
    let g = inner().lock().unwrap_or_else(|e| e.into_inner());
    let push: Vec<Value> = g
        .push
        .iter()
        .map(|t| json!({"stream": format!("{}/{}", t.app, t.name)}))
        .collect();
    let pull: Vec<Value> = g
        .pull
        .iter()
        .map(|t| {
            json!({
                "url": t.url,
                "bytes": t.bytes.load(Ordering::Relaxed),
                "connected": t.connected.load(Ordering::Relaxed),
            })
        })
        .collect();
    json!({"code":0,"data":{"push":push,"pull":pull}})
}

fn split_stream(path: &str) -> Result<(&str, &str), String> {
    path.split_once('/')
        .filter(|(a, n)| !a.is_empty() && !n.is_empty())
        .ok_or_else(|| "prefix/stream must be app/name".to_string())
}

/// Stop all push tasks; returns the number stopped.
pub fn stop_push() -> usize {
    let mut g = inner().lock().unwrap_or_else(|e| e.into_inner());
    let n = g.push.len();
    for t in g.push.drain(..) {
        t.stop.store(true, Ordering::Relaxed);
    }
    n
}

/// Stop all pull tasks; returns the number stopped.
pub fn stop_pull() -> usize {
    let mut g = inner().lock().unwrap_or_else(|e| e.into_inner());
    let n = g.pull.len();
    for t in g.pull.drain(..) {
        t.stop.store(true, Ordering::Relaxed);
    }
    n
}

pub fn stop_all() {
    stop_push();
    stop_pull();
}

fn stream_url(stream: &str) -> Result<String, String> {
    let cfg = crate::config_value();
    let bind = cfg
        .pointer("/server/http_bind")
        .and_then(|v| v.as_str())
        .unwrap_or("0.0.0.0:8180");
    let port = bind
        .rsplit_once(':')
        .map(|(_, p)| p)
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(8180);
    Ok(format!("http://127.0.0.1:{port}/flv/{stream}.flv"))
}

/// Start `count` synthetic publishers into `prefix + index` streams.
pub fn start_push(
    streams: Arc<StreamManager>,
    protocol: &str,
    count: usize,
    prefix: Option<&str>,
) -> Result<usize, String> {
    if count == 0 || count > MAX_TASKS {
        return Err(format!("count must be 1..={MAX_TASKS}"));
    }
    let protocol = protocol.trim();
    if protocol.is_empty() {
        return Err("protocol is required".to_string());
    }
    let prefix = prefix.unwrap_or("live/stress_");
    let (app, name_prefix) = split_stream(prefix)?;
    if name_prefix.is_empty() {
        return Err("prefix must be app/name".to_string());
    }
    let _ = stop_push();
    let mut started = Vec::with_capacity(count);
    for i in 0..count {
        let name = format!("{name_prefix}{i}");
        let stream = streams.get_or_create(app, &name);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_task = stop.clone();
        let streams_task = streams.clone();
        let app_task = app.to_string();
        let name_task = name.clone();
        tokio::spawn(async move {
            let config = vec![
                0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e, 0x01, 0x00,
                0x03, 0x68, 0xce, 0x06, 0xe2,
            ];
            let mut seq = vec![0x17, 0, 0, 0, 0];
            seq.extend_from_slice(&config);
            stream.push(Arc::new(crate::flv::FlvTag::new(9, 0, seq)));
            stream.push(Arc::new(crate::flv::FlvTag::new(
                8,
                0,
                vec![0xaf, 0, 0x12, 0x10],
            )));
            let mut ts = 0u32;
            let mut frame = 0u32;
            while !stop_task.load(Ordering::Relaxed) {
                let key = frame % 25 == 0;
                let mut data = vec![if key { 0x17 } else { 0x27 }, 1, 0, 0, 0, 0, 0, 0, 4];
                data.extend_from_slice(&[if key { 0x65 } else { 0x41 }, 1, 2, 3]);
                stream.push(Arc::new(crate::flv::FlvTag::new(9, ts, data)));
                stream.push(Arc::new(crate::flv::FlvTag::new(
                    8,
                    ts,
                    vec![0xaf, 1, 1, 2, 3],
                )));
                ts = ts.wrapping_add(40);
                frame = frame.wrapping_add(1);
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            streams_task.remove(&app_task, &name_task);
        });
        started.push(PushTask {
            app: app.to_string(),
            name,
            stop,
        });
    }
    let n = started.len();
    inner()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push
        .extend(started);
    Ok(n)
}

/// Start `count` HTTP-FLV pull clients.
///
/// `url` overrides the target (supports `%d`); otherwise the target is built
/// from `stream` (default `live/stress_0`) on the local HTTP listener.
pub fn start_pull(
    protocol: &str,
    count: usize,
    url: Option<&str>,
    stream: Option<&str>,
) -> Result<usize, String> {
    if count == 0 || count > MAX_TASKS {
        return Err(format!("count must be 1..={MAX_TASKS}"));
    }
    let proto = protocol.trim().to_ascii_lowercase();
    if !matches!(proto.as_str(), "flv" | "http-flv" | "http") {
        return Err(format!(
            "unsupported pull protocol '{protocol}' (supported: flv/http-flv)"
        ));
    }
    let base = match url {
        Some(u) if !u.trim().is_empty() => {
            let parsed = url::Url::parse(u).map_err(|e| format!("invalid url: {e}"))?;
            if parsed.scheme() != "http" {
                return Err(
                    "url must use http:// (use external tool for other protocols)".to_string(),
                );
            }
            u.trim().to_string()
        }
        _ => stream_url(stream.unwrap_or("live/stress_0"))?,
    };
    let _ = stop_pull();
    let mut started = Vec::with_capacity(count);
    for i in 0..count {
        let target = base.replace("%d", &i.to_string());
        let stop = Arc::new(AtomicBool::new(false));
        let bytes = Arc::new(AtomicU64::new(0));
        let connected = Arc::new(AtomicU64::new(0));
        let stop_task = stop.clone();
        let bytes_task = bytes.clone();
        let connected_task = connected.clone();
        let target_task = target.clone();
        tokio::spawn(async move {
            while !stop_task.load(Ordering::Relaxed) {
                let Ok(url) = url::Url::parse(&target_task) else {
                    break;
                };
                let host = url.host_str().unwrap_or("127.0.0.1");
                let port = url.port().unwrap_or(80);
                let path = format!("{}?{}", url.path(), url.query().unwrap_or(""));
                let addr = format!("{host}:{port}");
                let Ok(mut sock) = TcpStream::connect(&addr).await else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let req =
                    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
                if sock.write_all(req.as_bytes()).await.is_err() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
                connected_task.fetch_add(1, Ordering::Relaxed);
                let mut buf = [0u8; 16 * 1024];
                loop {
                    if stop_task.load(Ordering::Relaxed) {
                        break;
                    }
                    match tokio::time::timeout(Duration::from_millis(250), sock.read(&mut buf))
                        .await
                    {
                        Ok(Ok(0)) | Ok(Err(_)) => break,
                        Ok(Ok(n)) => {
                            bytes_task.fetch_add(n as u64, Ordering::Relaxed);
                        }
                        Err(_) => {}
                    }
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        started.push(PullTask {
            url: target,
            stop,
            bytes,
            connected,
        });
    }
    let n = started.len();
    inner()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pull
        .extend(started);
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_counts_and_protocols() {
        let streams = StreamManager::new(8);
        assert!(start_push(streams.clone(), "rtmp", 0, None).is_err());
        assert!(start_push(streams, "rtmp", MAX_TASKS + 1, None).is_err());
        assert!(start_pull("rtmp", 1, None, None).is_err());
        assert!(start_pull("flv", 0, None, None).is_err());
        assert!(start_pull("flv", 1, Some("ftp://x"), None).is_err());
    }
}
