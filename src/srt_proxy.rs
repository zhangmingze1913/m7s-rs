//! SRT push proxy: mux a local stream to an external SRT listener.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

struct Job {
    handle: tokio::task::AbortHandle,
    stream: String,
    url: String,
    stream_id: String,
    started_ms: i64,
}

static JOBS: OnceLock<Mutex<HashMap<u64, Job>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn jobs() -> &'static Mutex<HashMap<u64, Job>> {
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
    let target = if url.starts_with("srt://") {
        url.to_string()
    } else {
        format!("srt://{url}")
    };
    let sid = stream_id.to_string();
    let key = format!("{app}/{name}");
    let url_owned = url.to_string();
    let sid_owned = sid.clone();
    let task = tokio::spawn(async move {
        let sink: std::sync::Arc<dyn m7s_sdk::TagStream> = stream;
        let _ = m7s_plugin_srt::push(sink, &target, &sid).await;
        jobs().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    });
    jobs().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        Job {
            handle: task.abort_handle(),
            stream: key,
            url: url_owned,
            stream_id: sid_owned,
            started_ms: crate::time::now_ms(),
        },
    );
    Some(id)
}

pub fn stop(id: u64) -> bool {
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id)
        .map(|job| {
            job.handle.abort();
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

pub fn list_json() -> Vec<serde_json::Value> {
    let jobs = jobs().lock().unwrap_or_else(|e| e.into_inner());
    let mut ids: Vec<u64> = jobs.keys().copied().collect();
    ids.sort_unstable();
    ids.into_iter()
        .filter_map(|id| {
            let job = jobs.get(&id)?;
            Some(serde_json::json!({
                "id": id,
                "stream": job.stream,
                "url": if job.url.starts_with("srt://") {
                    job.url.clone()
                } else {
                    format!("srt://{}", job.url)
                },
                "stream_id": job.stream_id,
                "started_ms": job.started_ms,
            }))
        })
        .collect()
}
