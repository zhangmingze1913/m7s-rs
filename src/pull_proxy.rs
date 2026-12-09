//! RTSP pull proxies with ids, status and stop (v5 pull proxy surface subset).

use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Serialize)]
pub struct PullProxy {
    pub id: u64,
    pub url: String,
    pub stream: String,
    pub started: u64,
    pub status: String,
    pub record_id: Option<u64>,
    pub rtt_ms: u64,
}

struct Entry {
    info: PullProxy,
    task: tokio::task::JoinHandle<()>,
    monitor: Option<tokio::task::JoinHandle<()>>,
    last_bytes: u64,
    last_ms: u64,
    bitrate_kbps: u64,
}

static PROXIES: OnceLock<Mutex<HashMap<u64, Entry>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn map() -> &'static Mutex<HashMap<u64, Entry>> {
    PROXIES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn start(
    streams: Arc<crate::stream::StreamManager>,
    app: String,
    name: String,
    url: String,
    record: bool,
    idle_secs: u64,
) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let stream_path = format!("{app}/{name}");
    if let Some(db) = crate::meta_db::global() {
        let _ = db.upsert_proxy(&url, &stream_path);
    }
    let record_id = record
        .then(|| crate::mp4::start_fmp4(streams.clone(), app.clone(), name.clone(), 3600, true));
    let info = PullProxy {
        id,
        url: url.clone(),
        stream: stream_path,
        started: crate::time::now_ms() as u64,
        status: "running".to_string(),
        record_id,
        rtt_ms: 0,
    };
    let s = streams.clone();
    let (a, n) = (app.clone(), name.clone());
    let task = tokio::spawn(async move {
        if let Some(rtt) = measure_rtt(&url).await {
            set_rtt(id, rtt);
        }
        loop {
            match crate::rtsp_pull::pull_with_retry(&url, s.clone(), &a, &n, 1).await {
                Ok(()) => {
                    set_status(id, "running");
                    break;
                }
                Err(e) => {
                    log::warn!("pull {id} {url}: {e:#}");
                    set_status(id, "retrying");
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            }
        }
        map().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    });
    let monitor = if idle_secs > 0 {
        let streams2 = streams.clone();
        let (a, n) = (app.clone(), name.clone());
        Some(tokio::spawn(async move {
            let mut idle_since = crate::time::now_ms() as u64;
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let active = streams2
                    .get(&a, &n)
                    .map(|s| s.subscriber_count() > 0)
                    .unwrap_or(false);
                let now = crate::time::now_ms() as u64;
                if active {
                    idle_since = now;
                } else if now.saturating_sub(idle_since) >= idle_secs.saturating_mul(1000) {
                    log::info!("pull proxy {id} idle for {idle_secs}s, stopping");
                    stop(id, &streams2);
                    break;
                }
            }
        }))
    } else {
        None
    };
    map().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        Entry {
            info,
            task,
            monitor,
            last_bytes: 0,
            last_ms: 0,
            bitrate_kbps: 0,
        },
    );
    id
}

pub fn get(id: u64) -> Option<PullProxy> {
    map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .map(|e| e.info.clone())
}

fn set_status(id: u64, status: &str) {
    if let Some(e) = map().lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id) {
        e.info.status = status.to_string();
    }
}

fn set_rtt(id: u64, rtt_ms: u64) {
    if let Some(e) = map().lock().unwrap_or_else(|e| e.into_inner()).get_mut(&id) {
        e.info.rtt_ms = rtt_ms;
    }
}

async fn measure_rtt(url: &str) -> Option<u64> {
    let rest = url.strip_prefix("rtsp://")?;
    let host_port = rest.split('/').next()?;
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:554")
    };
    let start = std::time::Instant::now();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        tokio::net::TcpStream::connect(&addr),
    )
    .await
    .ok()?
    .ok()?;
    Some((start.elapsed().as_millis() as u64).max(1))
}

pub fn list() -> Vec<PullProxy> {
    map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|e| e.info.clone())
        .collect()
}

/// Sample per-proxy bytes and bitrate; returns id -> (bytes, subscribers, kbps).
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
            let delta = bytes.saturating_sub(entry.last_bytes);
            entry.bitrate_kbps = delta.saturating_mul(8) / dt;
        }
        entry.last_bytes = bytes;
        entry.last_ms = now;
        out.insert(*id, (bytes, subscribers, entry.bitrate_kbps));
    }
    out
}

pub fn stop(id: u64, streams: &crate::stream::StreamManager) -> bool {
    let entry = map().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    let Some(entry) = entry else {
        return false;
    };
    entry.task.abort();
    if let Some(monitor) = entry.monitor {
        monitor.abort();
    }
    if let Some(rec) = entry.info.record_id {
        crate::mp4::stop_job(rec);
    }
    if let Some((app, name)) = entry.info.stream.split_once('/') {
        streams.remove(app, name);
    }
    if let Some(db) = crate::meta_db::global() {
        let _ = db.delete_proxy(&entry.info.stream);
    }
    true
}

/// Restart persisted proxies (best effort, called at startup).
pub fn restore(streams: &Arc<crate::stream::StreamManager>) {
    let Some(db) = crate::meta_db::global() else {
        return;
    };
    let Ok(rows) = db.list_proxies() else {
        return;
    };
    for (url, stream) in rows {
        if let Some((app, name)) = stream.split_once('/') {
            start(
                streams.clone(),
                app.to_string(),
                name.to_string(),
                url,
                false,
                0,
            );
        }
    }
}
