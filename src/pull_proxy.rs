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
}

struct Entry {
    info: PullProxy,
    task: tokio::task::JoinHandle<()>,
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
) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let info = PullProxy {
        id,
        url: url.clone(),
        stream: format!("{app}/{name}"),
        started: crate::time::now_ms() as u64,
        status: "running".to_string(),
    };
    let s = streams.clone();
    let (a, n) = (app.clone(), name.clone());
    let task = tokio::spawn(async move {
        if let Err(e) = crate::rtsp_pull::pull(&url, s, &a, &n).await {
            log::warn!("pull {id} {url}: {e:#}");
        }
        map()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    });
    map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, Entry { info, task });
    id
}

pub fn list() -> Vec<PullProxy> {
    map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|e| e.info.clone())
        .collect()
}

pub fn stop(id: u64, streams: &crate::stream::StreamManager) -> bool {
    let entry = map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    let Some(entry) = entry else {
        return false;
    };
    entry.task.abort();
    if let Some((app, name)) = entry.info.stream.split_once('/') {
        streams.remove(app, name);
    }
    true
}
