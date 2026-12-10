//! MP4 recording adapter.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static JOBS: OnceLock<Mutex<std::collections::HashMap<u64, Arc<AtomicBool>>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn jobs() -> &'static Mutex<std::collections::HashMap<u64, Arc<AtomicBool>>> {
    JOBS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

static HLS_JOBS: OnceLock<Mutex<std::collections::HashMap<u64, Arc<AtomicBool>>>> = OnceLock::new();

fn hls_jobs() -> &'static Mutex<std::collections::HashMap<u64, Arc<AtomicBool>>> {
    HLS_JOBS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Start an incremental HLS recorder; returns a job id.
pub fn start_hls(hls: Arc<crate::hls::HlsManager>, app: String, name: String) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    hls_jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, stop.clone());
    tokio::spawn(async move {
        let mut seen = std::collections::HashSet::new();
        let mut durations = std::collections::HashMap::new();
        let dir = PathBuf::from(format!("data/hls/{app}_{name}_{}", crate::time::now_ms()));
        let _ = std::fs::create_dir_all(&dir);
        let mut total_ms = 0u64;
        while !stop.load(Ordering::Relaxed) {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let Some(stream) = hls.ensure(&app, &name) else {
                continue;
            };
            for seg in stream.segments() {
                if !seen.insert(seg.seq) {
                    continue;
                }
                let _ =
                    std::fs::write(dir.join(format!("seg-{}.ts", seg.seq)), seg.data.as_slice());
                durations.insert(seg.seq, seg.duration);
                total_ms += (seg.duration * 1000.0) as u64;
            }
            let mut playlist = String::from(
                "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:8\n#EXT-X-MEDIA-SEQUENCE:0\n",
            );
            let mut seqs: Vec<_> = durations.keys().copied().collect();
            seqs.sort_unstable();
            for seq in &seqs {
                playlist.push_str(&format!("#EXTINF:{:.3},\nseg-{}.ts\n", durations[seq], seq));
            }
            playlist.push_str("#EXT-X-ENDLIST\n");
            let _ = std::fs::write(dir.join("index.m3u8"), playlist);
        }
        let size = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| m.len())
                    .sum()
            })
            .unwrap_or(0);
        if let Some(db) = crate::meta_db::global() {
            let _ = db.insert_record(
                &format!("{app}/{name}"),
                &dir.display().to_string(),
                "hls",
                crate::time::now_ms() as u64 - total_ms,
                crate::time::now_ms() as u64,
                size,
            );
        }
        hls_jobs()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    });
    id
}

pub fn stop_hls(id: u64) -> bool {
    hls_jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .map(|s| {
            s.store(true, Ordering::Relaxed);
            true
        })
        .unwrap_or(false)
}

pub fn start_mp4box(
    streams: Arc<crate::stream::StreamManager>,
    app: String,
    name: String,
    secs: u32,
) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, stop.clone());
    tokio::spawn(async move {
        let _ = record_mp4_box_until(&streams, &app, &name, secs, Some(stop)).await;
        jobs().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    });
    id
}

pub fn start_flv(
    streams: Arc<crate::stream::StreamManager>,
    app: String,
    name: String,
    secs: u32,
) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, stop.clone());
    tokio::spawn(async move {
        let _ = record_flv_until(&streams, &app, &name, secs, Some(stop)).await;
        jobs().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    });
    id
}

pub fn start_fmp4(
    streams: Arc<crate::stream::StreamManager>,
    app: String,
    name: String,
    secs: u32,
    segmented: bool,
) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, stop.clone());
    tokio::spawn(async move {
        if segmented {
            let _ = record_segmented(&streams, &app, &name, secs, stop).await;
        } else {
            let start = crate::time::now_ms() as u64;
            if let Ok(path) = record_fmp4_until(&streams, &app, &name, secs, Some(stop)).await {
                let end = crate::time::now_ms() as u64;
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                if let Some(db) = crate::meta_db::global() {
                    let _ = db.insert_record(
                        &format!("{app}/{name}"),
                        &path.display().to_string(),
                        "fmp4",
                        start,
                        end,
                        size,
                    );
                }
            }
        }
        jobs().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    });
    id
}

/// Extract a time range from a recorded FLV into a fragmented MP4 file.
pub fn extract_flv(input: &std::path::Path, start_ms: u64, end_ms: u64) -> Result<PathBuf, String> {
    let data = std::fs::read(input).map_err(|e| e.to_string())?;
    let mut reader = crate::flv::FlvReader::new();
    reader.push(&data);
    let mut all: Vec<crate::flv::FlvTag> = Vec::new();
    while let Some(tag) = reader.next_tag().map_err(|e| e.to_string())? {
        all.push(tag);
    }
    if all.is_empty() {
        return Err("empty FLV".to_string());
    }
    let start = start_ms;
    let mut configs: Vec<crate::flv::FlvTag> = Vec::new();
    let mut seen_video_cfg = false;
    let mut seen_audio_cfg = false;
    for tag in &all {
        if tag.tag_type == 9 && tag.data.get(1) == Some(&0) && !seen_video_cfg {
            configs.push(tag.clone());
            seen_video_cfg = true;
        } else if tag.tag_type == 8 && tag.data.get(1) == Some(&0) && !seen_audio_cfg {
            configs.push(tag.clone());
            seen_audio_cfg = true;
        }
    }
    let start_idx = all
        .iter()
        .position(|t| {
            t.tag_type == 9
                && t.data.get(1) == Some(&1)
                && t.data.first().is_some_and(|b| b >> 4 == 1)
                && (t.timestamp as u64) + 3000 >= start
        })
        .unwrap_or(0);
    let mut tags = configs;
    for tag in all.into_iter().skip(start_idx) {
        let ts = tag.timestamp as u64;
        if ts < start.saturating_sub(3000) {
            continue;
        }
        if end_ms > 0 && ts > end_ms {
            break;
        }
        tags.push(tag);
    }
    let out = if let Some((init, segs)) = crate::fmp4::pack_av_all(&tags) {
        let mut b = init;
        for (seg, _) in segs {
            b.extend_from_slice(&seg);
        }
        b
    } else if let Some((init, segs)) = crate::fmp4::pack_all(&tags) {
        let mut b = init;
        for seg in segs {
            b.extend_from_slice(&seg.data);
        }
        b
    } else {
        return Err("no keyframe in range".to_string());
    };
    let path = PathBuf::from(format!("data/mp4/extract_{}.mp4", crate::time::now_ms()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path)
}

fn pack_write(tags: &[crate::flv::SharedTag], app: &str, name: &str) -> Result<PathBuf, String> {
    let plain: Vec<crate::flv::FlvTag> = tags.iter().map(|t| (**t).clone()).collect();
    let out = if let Some((init, segs)) = crate::fmp4::pack_av_all(&plain) {
        let mut b = init;
        for (seg, _) in segs {
            b.extend_from_slice(&seg);
        }
        b
    } else if let Some((init, segs)) = crate::fmp4::pack_all_hevc(&plain) {
        let mut b = init;
        for seg in segs {
            b.extend_from_slice(&seg.data);
        }
        b
    } else if let Some((init, segs)) = crate::fmp4::pack_all(&plain) {
        let mut b = init;
        for seg in segs {
            b.extend_from_slice(&seg.data);
        }
        b
    } else {
        return Err("no audio/video keyframe".to_string());
    };
    let path = PathBuf::from(format!(
        "data/mp4/{app}_{name}_{}.mp4",
        crate::time::now_ms()
    ));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path)
}

async fn record_segmented(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    secs: u32,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    use tokio::time::{Duration, Instant, timeout};
    let stream = streams
        .get(app, name)
        .ok_or_else(|| "stream not found".to_string())?;
    let (cache, mut rx) = stream.subscribe();
    let mut tags = cache;
    let deadline = Instant::now() + Duration::from_secs(secs.clamp(1, 3600) as u64);
    let mut next_flush = Instant::now() + Duration::from_secs(2);
    let mut seg_start = crate::time::now_ms() as u64;
    let mut written = 0usize;
    loop {
        if stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
            break;
        }
        match timeout(Duration::from_millis(200), rx.recv()).await {
            Ok(Ok(tag)) => {
                let key = tag.tag_type == 9
                    && tag.data.len() > 5
                    && tag.data[1] == 1
                    && tag.data[0] >> 4 == 1;
                if key && Instant::now() >= next_flush {
                    if let Ok(path) = pack_write(&tags, app, name) {
                        let end = crate::time::now_ms() as u64;
                        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                        if let Some(db) = crate::meta_db::global() {
                            let _ = db.insert_record(
                                &format!("{app}/{name}"),
                                &path.display().to_string(),
                                "fmp4",
                                seg_start,
                                end,
                                size,
                            );
                        }
                        written += 1;
                    }
                    tags.retain(|t| {
                        (t.tag_type == 9 || t.tag_type == 8) && t.data.len() > 1 && t.data[1] == 0
                    });
                    seg_start = crate::time::now_ms() as u64;
                    next_flush = Instant::now() + Duration::from_secs(2);
                }
                tags.push(tag);
            }
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            _ => {}
        }
    }
    if written == 0 || crate::time::now_ms() as u64 >= seg_start.saturating_add(500) {
        if let Ok(path) = pack_write(&tags, app, name) {
            let end = crate::time::now_ms() as u64;
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if let Some(db) = crate::meta_db::global() {
                let _ = db.insert_record(
                    &format!("{app}/{name}"),
                    &path.display().to_string(),
                    "fmp4",
                    seg_start,
                    end,
                    size,
                );
            }
        }
    }
    stream.leave();
    Ok(())
}

pub fn stop_job(id: u64) -> bool {
    jobs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .map(|s| {
            s.store(true, Ordering::Relaxed);
            true
        })
        .unwrap_or(false)
}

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

/// Event recording: pre-roll from cache + post-roll from live tags.
pub async fn record_event(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    pre_secs: u32,
    post_secs: u32,
) -> Result<PathBuf, String> {
    use tokio::time::{Duration, Instant, timeout};
    let stream = streams
        .get(app, name)
        .ok_or_else(|| "stream not found".to_string())?;
    let mut tags = stream.cache_snapshot_all();
    if tags.is_empty() {
        return Err("no cached tags".to_string());
    }
    let last_ts = tags.iter().map(|t| t.timestamp).max().unwrap_or(0);
    let cutoff = last_ts.saturating_sub(pre_secs.saturating_mul(1000));
    tags.retain(|t| {
        t.timestamp >= cutoff
            || ((t.tag_type == 8 || t.tag_type == 9) && t.data.len() > 1 && t.data[1] == 0)
    });
    let start = crate::time::now_ms() as u64 - pre_secs as u64 * 1000;
    let (_cache, mut rx) = stream.subscribe();
    let deadline = Instant::now() + Duration::from_secs(post_secs.clamp(0, 300) as u64);
    while Instant::now() < deadline {
        match timeout(Duration::from_millis(200), rx.recv()).await {
            Ok(Ok(tag)) => tags.push(tag),
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            _ => {}
        }
    }
    stream.leave();
    let path = pack_write(&tags, app, name)?;
    let end = crate::time::now_ms() as u64;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if let Some(db) = crate::meta_db::global() {
        let _ = db.insert_record(
            &format!("{app}/{name}"),
            &path.display().to_string(),
            "event",
            start,
            end,
            size,
        );
    }
    Ok(path)
}

/// Native FLV recording (no ffmpeg).
pub async fn record_flv(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    secs: u32,
) -> Result<PathBuf, String> {
    record_flv_until(streams, app, name, secs, None).await
}

pub async fn record_flv_until(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    secs: u32,
    _stop: Option<Arc<AtomicBool>>,
) -> Result<PathBuf, String> {
    use std::io::Write;
    use tokio::time::{Duration, Instant, timeout};
    let stream = streams
        .get(app, name)
        .ok_or_else(|| "stream not found".to_string())?;
    let (cache, mut rx) = stream.subscribe();
    let path = PathBuf::from(format!(
        "data/flv/{app}_{name}_{}.flv",
        crate::time::now_ms()
    ));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    file.write_all(&crate::flv::flv_header(true, true))
        .map_err(|e| e.to_string())?;
    for tag in &cache {
        file.write_all(&tag.to_bytes()).map_err(|e| e.to_string())?;
    }
    let deadline = Instant::now() + Duration::from_secs(secs.clamp(1, 3600) as u64);
    while Instant::now() < deadline {
        match timeout(Duration::from_millis(200), rx.recv()).await {
            Ok(Ok(tag)) => {
                file.write_all(&tag.to_bytes()).map_err(|e| e.to_string())?;
            }
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            _ => {}
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    stream.leave();
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if let Some(db) = crate::meta_db::global() {
        let _ = db.insert_record(
            &format!("{app}/{name}"),
            &path.display().to_string(),
            "flv",
            crate::time::now_ms() as u64 - secs as u64 * 1000,
            crate::time::now_ms() as u64,
            size,
        );
    }
    Ok(path)
}

/// Native fragmented MP4 recording (init + moof/mdat), no ffmpeg.
pub async fn record_mp4(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    secs: u32,
) -> Result<PathBuf, String> {
    let start = crate::time::now_ms() as u64;
    let path = record_fmp4_until(streams, app, name, secs, None).await?;
    let end = crate::time::now_ms() as u64;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if let Some(db) = crate::meta_db::global() {
        let _ = db.insert_record(
            &format!("{app}/{name}"),
            &path.display().to_string(),
            "mp4",
            start,
            end,
            size,
        );
    }
    Ok(path)
}

/// Record HLS segments to a directory with a VOD playlist.
pub async fn record_hls(
    streams: &crate::stream::StreamManager,
    hls: &crate::hls::HlsManager,
    app: &str,
    name: &str,
    secs: u32,
) -> Result<PathBuf, String> {
    if streams.get(app, name).is_none() {
        return Err("stream not found".to_string());
    }
    let stream = hls
        .ensure(app, name)
        .ok_or_else(|| "HLS disabled".to_string())?;
    tokio::time::sleep(std::time::Duration::from_secs(secs.clamp(1, 300) as u64)).await;
    let segments = stream.segments();
    if segments.is_empty() {
        return Err("no HLS segments yet".to_string());
    }
    let dir = PathBuf::from(format!("data/hls/{app}_{name}_{}", crate::time::now_ms()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut playlist = String::from(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:8\n#EXT-X-MEDIA-SEQUENCE:0\n",
    );
    for seg in &segments {
        std::fs::write(dir.join(format!("seg-{}.ts", seg.seq)), seg.data.as_slice())
            .map_err(|e| e.to_string())?;
        playlist.push_str(&format!(
            "#EXTINF:{:.3},\nseg-{}.ts\n",
            seg.duration, seg.seq
        ));
    }
    playlist.push_str("#EXT-X-ENDLIST\n");
    std::fs::write(dir.join("index.m3u8"), playlist).map_err(|e| e.to_string())?;
    if let Some(db) = crate::meta_db::global() {
        let size = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| m.len())
                    .sum()
            })
            .unwrap_or(0);
        let _ = db.insert_record(
            &format!("{app}/{name}"),
            &dir.display().to_string(),
            "hls",
            crate::time::now_ms() as u64 - secs as u64 * 1000,
            crate::time::now_ms() as u64,
            size,
        );
    }
    Ok(dir)
}

struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.bit / 8)?;
        let v = (byte >> (7 - (self.bit % 8))) & 1;
        self.bit += 1;
        Some(v as u32)
    }
    fn bits(&mut self, n: usize) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Some(v)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let suffix = if zeros == 0 { 0 } else { self.bits(zeros)? };
        Some((1u32 << zeros) - 1 + suffix)
    }
    fn se(&mut self) -> Option<i32> {
        let v = self.ue()? as i32;
        Some(if v % 2 == 0 { -(v / 2) } else { (v + 1) / 2 })
    }
}

/// Parse H.264 SPS dimensions (4:2:0 assumptions for cropping).
fn sps_dimensions(sps: &[u8]) -> Option<(u16, u16)> {
    if sps.len() < 4 {
        return None;
    }
    let mut rbsp = Vec::with_capacity(sps.len() - 1);
    let mut zeros = 0;
    for &b in &sps[1..] {
        if zeros == 2 && b == 3 {
            zeros = 0;
            continue;
        }
        rbsp.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    let mut r = BitReader::new(&rbsp);
    let profile = r.bits(8)?;
    r.bits(8)?;
    r.bits(8)?;
    r.ue()?;
    if matches!(
        profile,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
    ) {
        let chroma = r.ue()?;
        if chroma == 3 {
            r.bit()?;
        }
        r.ue()?;
        r.ue()?;
        r.bit()?;
        if r.bit()? == 1 {
            let n = if chroma != 3 { 8 } else { 12 };
            for i in 0..n {
                if r.bit()? == 1 {
                    let size = if i < 6 { 16 } else { 64 };
                    let mut last = 8;
                    let mut next = 8;
                    for _ in 0..size {
                        if next != 0 {
                            next = (last + r.se()? + 256) % 256;
                        }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    r.ue()?;
    let poc = r.ue()?;
    if poc == 0 {
        r.ue()?;
    } else if poc == 1 {
        r.bit()?;
        r.se()?;
        r.se()?;
        let n = r.ue()?;
        for _ in 0..n {
            r.se()?;
        }
    }
    r.ue()?;
    r.bit()?;
    let w_mbs = r.ue()? + 1;
    let h_map = r.ue()? + 1;
    let frame_only = r.bit()?;
    if frame_only == 0 {
        r.bit()?;
    }
    r.bit()?;
    let (mut crop_l, mut crop_r, mut crop_t, mut crop_b) = (0, 0, 0, 0);
    if r.bit()? == 1 {
        crop_l = r.ue()?;
        crop_r = r.ue()?;
        crop_t = r.ue()?;
        crop_b = r.ue()?;
    }
    let width = (w_mbs * 16).saturating_sub((crop_l + crop_r) * 2) as u16;
    let height = ((2 - frame_only) * h_map * 16)
        .saturating_sub((crop_t + crop_b) * 2 * (2 - frame_only)) as u16;
    if width == 0 || height == 0 {
        None
    } else {
        Some((width, height))
    }
}

/// Native non-fragmented MP4 (moov/mdat) for H.264 video, no ffmpeg.
pub async fn record_mp4_box(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    secs: u32,
) -> Result<PathBuf, String> {
    record_mp4_box_until(streams, app, name, secs, None).await
}

pub async fn record_mp4_box_until(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    secs: u32,
    stop: Option<Arc<AtomicBool>>,
) -> Result<PathBuf, String> {
    use mp4::{AvcConfig, Mp4Config, Mp4Sample, Mp4Writer, TrackConfig};
    use tokio::time::{Duration, Instant, timeout};
    let stream = streams
        .get(app, name)
        .ok_or_else(|| "stream not found".to_string())?;
    let (cache, mut rx) = stream.subscribe();
    let mut tags = cache;
    let deadline = Instant::now() + Duration::from_secs(secs.clamp(1, 300) as u64);
    while Instant::now() < deadline {
        if stop.as_ref().is_some_and(|s| s.load(Ordering::Relaxed)) {
            break;
        }
        match timeout(Duration::from_millis(200), rx.recv()).await {
            Ok(Ok(tag)) => tags.push(tag),
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            _ => {}
        }
    }
    stream.leave();
    let plain: Vec<crate::flv::FlvTag> = tags.iter().map(|t| (**t).clone()).collect();
    if let Some(out) = crate::fmp4::pack_mp4_hevc(&plain) {
        let path = PathBuf::from(format!(
            "data/mp4/{app}_{name}_{}.mp4",
            crate::time::now_ms()
        ));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, &out).map_err(|e| e.to_string())?;
        let end = crate::time::now_ms() as u64;
        if let Some(db) = crate::meta_db::global() {
            let _ = db.insert_record(
                &format!("{app}/{name}"),
                &path.display().to_string(),
                "mp4",
                end - secs as u64 * 1000,
                end,
                out.len() as u64,
            );
        }
        return Ok(path);
    }
    if let Some(out) =
        crate::fmp4::pack_mp4_av1(&plain).or_else(|| crate::fmp4::pack_mp4_vp9(&plain))
    {
        let path = PathBuf::from(format!(
            "data/mp4/{app}_{name}_{}.mp4",
            crate::time::now_ms()
        ));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, &out).map_err(|e| e.to_string())?;
        let end = crate::time::now_ms() as u64;
        if let Some(db) = crate::meta_db::global() {
            let _ = db.insert_record(
                &format!("{app}/{name}"),
                &path.display().to_string(),
                "mp4",
                end - secs as u64 * 1000,
                end,
                out.len() as u64,
            );
        }
        return Ok(path);
    }
    let cfg_tag = tags
        .iter()
        .find(|t| t.tag_type == 9 && t.data.len() > 5 && t.data[1] == 0)
        .cloned();
    let Some(cfg_tag) = cfg_tag else {
        return Err("no AVC config".to_string());
    };
    let cfg = &cfg_tag.data[5..];
    if cfg.len() < 8 {
        return Err("bad AVC config".to_string());
    }
    let sps_len = u16::from_be_bytes([cfg[6], cfg[7]]) as usize;
    if cfg.len() < 8 + sps_len + 3 {
        return Err("bad SPS".to_string());
    }
    let sps = cfg[8..8 + sps_len].to_vec();
    let pps_len = u16::from_be_bytes([cfg[8 + sps_len + 1], cfg[8 + sps_len + 2]]) as usize;
    if cfg.len() < 8 + sps_len + 3 + pps_len {
        return Err("bad PPS".to_string());
    }
    let pps = cfg[8 + sps_len + 3..8 + sps_len + 3 + pps_len].to_vec();
    let path = PathBuf::from(format!(
        "data/mp4/{app}_{name}_{}.mp4",
        crate::time::now_ms()
    ));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let config = Mp4Config {
        major_brand: "isom".parse().map_err(|_| "brand".to_string())?,
        minor_version: 512,
        compatible_brands: vec![
            "isom".parse().unwrap(),
            "avc1".parse().unwrap(),
            "mp41".parse().unwrap(),
        ],
        timescale: 1000,
    };
    let mut writer = Mp4Writer::write_start(std::io::BufWriter::new(file), &config)
        .map_err(|e| e.to_string())?;
    let (width, height) = sps_dimensions(&sps).unwrap_or((320, 240));
    writer
        .add_track(&TrackConfig::from(AvcConfig {
            width,
            height,
            seq_param_set: sps,
            pic_param_set: pps,
        }))
        .map_err(|e| e.to_string())?;
    let audio_cfg = tags
        .iter()
        .find(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 0)
        .cloned();
    let audio_track = if let Some(cfg) = audio_cfg {
        let asc = &cfg.data[2..];
        if asc.len() >= 2 {
            let freq = ((asc[0] & 0x07) << 1) | (asc[1] >> 7);
            let chan = (asc[1] >> 3) & 0x0f;
            let profile = mp4::AudioObjectType::AacLowComplexity;
            if let (Ok(freq_index), Ok(chan_conf)) = (
                mp4::SampleFreqIndex::try_from(freq),
                mp4::ChannelConfig::try_from(chan),
            ) {
                let config = mp4::MediaConfig::AacConfig(mp4::AacConfig {
                    bitrate: 0,
                    profile,
                    freq_index,
                    chan_conf,
                });
                writer
                    .add_track(&TrackConfig {
                        track_type: mp4::TrackType::Audio,
                        timescale: 1000,
                        language: "und".to_string(),
                        media_conf: config,
                    })
                    .is_ok()
            } else {
                false
            }
        } else {
            false
        }
    } else {
        false
    };
    let video: Vec<_> = tags
        .iter()
        .filter(|t| t.tag_type == 9 && t.data.len() > 5 && t.data[1] == 1)
        .collect();
    for (i, tag) in video.iter().enumerate() {
        let next = video
            .get(i + 1)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        let duration = next.saturating_sub(tag.timestamp).max(1);
        writer
            .write_sample(
                1,
                &Mp4Sample {
                    start_time: tag.timestamp as u64,
                    duration,
                    rendering_offset: 0,
                    is_sync: tag.data[0] >> 4 == 1,
                    bytes: mp4::Bytes::copy_from_slice(&tag.data[5..]),
                },
            )
            .map_err(|e| e.to_string())?;
    }
    if audio_track {
        let audio: Vec<_> = tags
            .iter()
            .filter(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 1)
            .collect();
        for (i, tag) in audio.iter().enumerate() {
            let next = audio
                .get(i + 1)
                .map(|t| t.timestamp)
                .unwrap_or(tag.timestamp + 21);
            let duration = next.saturating_sub(tag.timestamp).max(1);
            writer
                .write_sample(
                    2,
                    &Mp4Sample {
                        start_time: tag.timestamp as u64,
                        duration,
                        rendering_offset: 0,
                        is_sync: true,
                        bytes: mp4::Bytes::copy_from_slice(&tag.data[2..]),
                    },
                )
                .map_err(|e| e.to_string())?;
        }
    }
    writer.write_end().map_err(|e| e.to_string())?;
    use std::io::Write;
    let mut inner = writer.into_writer();
    inner.flush().map_err(|e| e.to_string())?;
    let end = crate::time::now_ms() as u64;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if let Some(db) = crate::meta_db::global() {
        let _ = db.insert_record(
            &format!("{app}/{name}"),
            &path.display().to_string(),
            "mp4",
            end - secs as u64 * 1000,
            end,
            size,
        );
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
    record_fmp4_until(streams, app, name, secs, None).await
}

pub async fn record_fmp4_until(
    streams: &crate::stream::StreamManager,
    app: &str,
    name: &str,
    secs: u32,
    stop: Option<Arc<AtomicBool>>,
) -> Result<PathBuf, String> {
    use tokio::time::{Duration, Instant, timeout};
    let stream = streams
        .get(app, name)
        .ok_or_else(|| "stream not found".to_string())?;
    let (cache, mut rx) = stream.subscribe();
    let mut tags = cache;
    let deadline = Instant::now() + Duration::from_secs(secs.clamp(1, 60) as u64);
    while Instant::now() < deadline {
        if stop.as_ref().is_some_and(|s| s.load(Ordering::Relaxed)) {
            break;
        }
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
    } else if let Some((init, segs)) = crate::fmp4::pack_all_hevc(&plain) {
        let mut b = init;
        for seg in segs {
            b.extend_from_slice(&seg.data);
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
    let path = PathBuf::from(format!(
        "data/mp4/{app}_{name}_{}.mp4",
        crate::time::now_ms()
    ));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, &mut out).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod sps_tests {
    use super::sps_dimensions;
    #[test]
    fn parses_baseline_sps() {
        let sps = [
            0x67u8, 0x42, 0x00, 0x1e, 0x95, 0xa8, 0x28, 0x0f, 0x00, 0x44, 0xfc, 0xb8, 0x08,
        ];
        let (w, h) = sps_dimensions(&sps).expect("dims");
        assert!(w > 0 && h > 0);
    }
}
