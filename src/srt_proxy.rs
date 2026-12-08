//! SRT push proxy: mux a local stream to an external SRT listener.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static JOBS: OnceLock<Mutex<HashMap<u64, tokio::task::AbortHandle>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn jobs() -> &'static Mutex<HashMap<u64, tokio::task::AbortHandle>> {
    JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn start(
    streams: std::sync::Arc<crate::stream::StreamManager>,
    app: &str,
    name: &str,
    url: &str,
    stream_id: &str,
) -> Option<u64> {
    let stream = streams.get(app, name)?;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let target = format!("srt://{url}");
    let sid = stream_id.to_string();
    let task = tokio::spawn(async move {
        let sink: std::sync::Arc<dyn m7s_sdk::TagStream> = stream;
        let _ = m7s_plugin_srt::push(sink, &target, &sid).await;
        jobs().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    });
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, task.abort_handle());
    Some(id)
}

pub fn stop(id: u64) -> bool {
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id)
        .map(|h| {
            h.abort();
            true
        })
        .unwrap_or(false)
}

pub fn list() -> Vec<u64> {
    let mut ids: Vec<u64> = jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .keys()
        .copied()
        .collect();
    ids.sort_unstable();
    ids
}
