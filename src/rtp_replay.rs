//! RTP dump replay: publish PS dump file(s) as a live stream.

use std::path::{Path, PathBuf};

fn dump_files(path: &Path) -> Result<Vec<PathBuf>, String> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    if !path.is_dir() {
        return Err("dump path not found".to_string());
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(path)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    if files.is_empty() {
        return Err("dump directory is empty".to_string());
    }
    Ok(files)
}

/// Replay PS dump(s) into `app/name`; returns `(tags, bytes)`.
pub fn replay_ps(
    streams: &crate::stream::StreamManager,
    stream_path: &str,
    dump: &Path,
) -> Result<(usize, u64), String> {
    let (app, name) = stream_path
        .split_once('/')
        .ok_or_else(|| "stream path must be app/name".to_string())?;
    let stream = streams
        .try_get_or_create(app, name)
        .ok_or_else(|| "cannot create stream".to_string())?;
    let mut tags = 0usize;
    let mut bytes = 0u64;
    for file in dump_files(dump)? {
        let data = std::fs::read(&file).map_err(|e| e.to_string())?;
        let (parts, _, _) =
            m7s_plugin_gb28181::ps_flv::ps_tags(&data).map_err(|e| e.to_string())?;
        for (kind, timestamp, payload) in parts {
            bytes += payload.len() as u64;
            tags += 1;
            m7s_sdk::TagSink::push_tag(stream.as_ref(), kind, timestamp, payload);
        }
    }
    Ok((tags, bytes))
}
