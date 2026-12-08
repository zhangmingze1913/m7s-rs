//! MP4 recording adapter.

use std::path::PathBuf;

pub async fn record(app: &str, name: &str, secs: u32) -> Result<PathBuf, String> {
    let input = format!("rtsp://127.0.0.1:8554/{app}/{name}");
    let path = PathBuf::from(format!("data/mp4/{app}_{name}.mp4"));
    let out = path.clone();
    let secs = secs.clamp(1, 3600);
    tokio::task::spawn_blocking(move || m7s_plugin_mp4::record(&input, &out, secs))
        .await
        .map_err(|e| e.to_string())??;
    if !m7s_plugin_mp4::is_mp4(&path) {
        return Err("recording is not MP4".to_string());
    }
    Ok(path)
}

/// Native fMP4 recording from the live FLV tag stream (no ffmpeg/RTSP loop).
pub async fn record_fmp4(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    secs: u32,
) -> Result<PathBuf, String> {
    use tokio::time::{Duration, Instant, timeout};
    let stream = streams
        .get(app, name)
        .ok_or_else(|| "stream not found".to_string())?;
    let (cache, mut rx) = stream.subscribe();
    let mut tags = cache;
    let deadline = Instant::now() + Duration::from_secs(secs.clamp(1, 60) as u64);
    while Instant::now() < deadline {
        match timeout(Duration::from_millis(200), rx.recv()).await {
            Ok(Ok(tag)) => tags.push(tag),
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(_)) | Err(_) => {}
        }
    }
    stream.leave();
    let plain: Vec<crate::flv::FlvTag> = tags.iter().map(|t| (**t).clone()).collect();
    let mut out = if let Some((init, segs)) = crate::fmp4::pack_av_all(&plain) {
        let mut b = init;
        for (seg, _) in segs {
            b.extend_from_slice(&seg);
        }
        b
    } else if let Some((init, segs)) = crate::fmp4::pack_all(&plain) {
        let mut b = init;
        for seg in segs {
            b.extend_from_slice(&seg.data);
        }
        b
    } else {
        return Err("no audio/video keyframe to record".to_string());
    };
    if out.is_empty() {
        return Err("empty fmp4".to_string());
    }
    let path = PathBuf::from(format!("data/mp4/{app}_{name}_{}.mp4", crate::time::now_ms()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, &mut out).map_err(|e| e.to_string())?;
    Ok(path)
}
