//! Transcode adapter: one-shot API plus long-running launch/close/list sessions.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};

pub async fn run(app: &str, name: &str, secs: u32, width: u32) -> Result<PathBuf, String> {
    let input = format!("rtsp://127.0.0.1:8554/{app}/{name}");
    let path = PathBuf::from(format!("data/transcode/{app}_{name}.flv"));
    let out = path.clone();
    tokio::task::spawn_blocking(move || {
        m7s_plugin_transcode::run_secs(&input, &out.to_string_lossy(), width, 800, secs)
    })
    .await
    .map_err(|e| e.to_string())??;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    if !bytes.starts_with(b"FLV") {
        return Err("transcode output is not FLV".to_string());
    }
    Ok(path)
}

struct Session {
    id: u64,
    stream: String,
    output: String,
    width: u32,
    started_ms: i64,
    child: Child,
    running: bool,
}

fn sessions() -> &'static Mutex<HashMap<u64, Session>> {
    static SESSIONS: OnceLock<Mutex<HashMap<u64, Session>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn ffmpeg() -> String {
    std::env::var("M7S_FFMPEG").unwrap_or_else(|_| {
        if cfg!(windows) && std::path::Path::new("node_modules/ffmpeg-static/ffmpeg.exe").exists() {
            "node_modules/ffmpeg-static/ffmpeg.exe".into()
        } else {
            "ffmpeg".into()
        }
    })
}

/// Launch a long-running transcode session.
pub fn start(
    streams: &crate::stream::StreamManager,
    stream: &str,
    output: &str,
    width: u32,
    bitrate_k: u32,
) -> Result<u64, String> {
    let (app, name) = stream
        .split_once('/')
        .ok_or_else(|| "stream must be app/name".to_string())?;
    if streams.get(app, name).is_none() {
        return Err("stream not found".to_string());
    }
    if output.is_empty() {
        return Err("output is required".to_string());
    }
    if !output.contains("://") {
        if let Some(dir) = std::path::Path::new(output).parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    let input = format!("rtsp://127.0.0.1:8554/{stream}");
    let args = m7s_plugin_transcode::args(&input, output, width, bitrate_k);
    let child = Command::new(ffmpeg())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let id = next_id();
    sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        Session {
            id,
            stream: stream.to_string(),
            output: output.to_string(),
            width,
            started_ms: crate::time::now_ms(),
            child,
            running: true,
        },
    );
    Ok(id)
}

pub fn stop(id: u64) -> bool {
    let mut map = sessions().lock().unwrap_or_else(|e| e.into_inner());
    let Some(session) = map.get_mut(&id) else {
        return false;
    };
    let _ = session.child.kill();
    let _ = session.child.wait();
    session.running = false;
    true
}

pub fn list() -> serde_json::Value {
    let mut map = sessions().lock().unwrap_or_else(|e| e.into_inner());
    let mut tasks = Vec::new();
    for session in map.values_mut() {
        if session.running && session.child.try_wait().ok().flatten().is_some() {
            session.running = false;
        }
        tasks.push(serde_json::json!({
            "id": session.id,
            "stream": session.stream,
            "output": session.output,
            "width": session.width,
            "started": session.started_ms,
            "running": session.running,
            "pid": session.child.id(),
        }));
    }
    tasks.sort_by_key(|v| v["id"].as_u64().unwrap_or(0));
    serde_json::json!({"code":0,"data":{"list":tasks,"count":tasks.len()}})
}

pub fn cleanup() {
    let mut map = sessions().lock().unwrap_or_else(|e| e.into_inner());
    for session in map.values_mut() {
        if session.running {
            let _ = session.child.kill();
        }
    }
}
