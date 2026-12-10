//! HLS segmenter: FLV tags -> MPEG-TS segments + m3u8 playlist.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use anyhow::{Result, bail};

use crate::config::HlsConfig;
use crate::stream::StreamManager;

#[derive(Debug, Clone)]
pub struct Segment {
    pub seq: u64,
    pub duration: f64,
    pub data: std::sync::Arc<Vec<u8>>,
}

#[derive(Clone)]
pub struct VodAsset {
    pub segments: Vec<Segment>,
    pub target_secs: u64,
}

#[derive(Clone)]
struct HlsPart {
    start: usize,
    len: usize,
    duration: f64,
}

#[derive(Default)]
struct PartialSegment {
    seq: u64,
    data: Vec<u8>,
    parts: Vec<HlsPart>,
    duration: f64,
}

pub struct HlsStream {
    segments: RwLock<VecDeque<Segment>>,
    partial: RwLock<PartialSegment>,
    running: AtomicBool,
    max_segments: usize,
    segment_secs: u64,
    part_ms: u64,
    dvr_secs: u64,
    disk_dir: Option<std::path::PathBuf>,
    encrypt: bool,
    key: [u8; 16],
}

impl HlsStream {
    #[cfg(test)]
    fn new(max_segments: usize, encrypt: bool, key_hex: &str) -> Self {
        Self::with_dvr(max_segments, 4, 500, encrypt, key_hex, 0, false, "", "", "")
    }

    #[allow(clippy::too_many_arguments)]
    fn with_dvr(
        max_segments: usize,
        segment_secs: u64,
        part_ms: u64,
        encrypt: bool,
        key_hex: &str,
        dvr_secs: u64,
        write_to_disk: bool,
        output_dir: &str,
        app: &str,
        name: &str,
    ) -> Self {
        let mut key = [0u8; 16];
        if key_hex.len() >= 32 {
            for (i, slot) in key.iter_mut().enumerate() {
                *slot = u8::from_str_radix(&key_hex[i * 2..i * 2 + 2], 16).unwrap_or(0);
            }
        }
        let disk_dir = if write_to_disk && dvr_secs > 0 {
            Some(std::path::Path::new(output_dir).join(app).join(name))
        } else {
            if dvr_secs > 0 {
                log::warn!("hls dvr_window requires write_to_disk; DVR disabled");
            }
            None
        };
        let mut restored = VecDeque::new();
        if let Some(dir) = &disk_dir {
            if let Ok(text) = std::fs::read_to_string(dir.join("index.m3u8")) {
                let mut duration: Option<f64> = None;
                for line in text.lines() {
                    if let Some(rest) = line.strip_prefix("#EXTINF:") {
                        duration = rest.trim_end_matches(',').trim().parse::<f64>().ok();
                    } else if line.starts_with("seg-") && line.ends_with(".ts") {
                        if let (Some(duration), Some(seq)) = (
                            duration,
                            line.strip_prefix("seg-")
                                .and_then(|s| s.strip_suffix(".ts"))
                                .and_then(|s| s.parse::<u64>().ok()),
                        ) {
                            if let Ok(data) = std::fs::read(dir.join(line)) {
                                restored.push_back(Segment {
                                    seq,
                                    duration,
                                    data: Arc::new(data),
                                });
                            }
                        }
                        duration = None;
                    }
                }
            }
        }
        Self {
            segments: RwLock::new(restored),
            partial: RwLock::new(PartialSegment::default()),
            running: AtomicBool::new(false),
            max_segments: max_segments.max(1),
            segment_secs: segment_secs.max(1),
            part_ms: part_ms.max(50),
            dvr_secs,
            disk_dir,
            encrypt,
            key,
        }
    }

    fn push(&self, mut segment: Segment) {
        if self.encrypt {
            segment.data =
                std::sync::Arc::new(encrypt_segment(&segment.data, &self.key, segment.seq));
        }
        if let Some(dir) = &self.disk_dir {
            if let Err(e) = std::fs::create_dir_all(dir) {
                log::warn!("hls create {}: {e}", dir.display());
            } else if let Err(e) = std::fs::write(
                dir.join(format!("seg-{}.ts", segment.seq)),
                segment.data.as_slice(),
            ) {
                log::warn!("hls write segment {}: {e}", segment.seq);
            }
        }
        {
            let mut segments = self.segments.write().unwrap_or_else(|e| e.into_inner());
            segments.push_back(segment);
            let live_span = self.segment_secs * self.max_segments as u64;
            let keep_span = live_span.saturating_add(self.dvr_secs);
            let mut total: f64 = segments.iter().map(|s| s.duration).sum();
            while total > keep_span as f64 && segments.len() > self.max_segments {
                let Some(old) = segments.pop_front() else {
                    break;
                };
                total -= old.duration;
                if let Some(dir) = &self.disk_dir {
                    let path = dir.join(format!("seg-{}.ts", old.seq));
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        if let Some(dir) = &self.disk_dir {
            let text = self.render_playlist(self.segment_secs, true);
            let _ = std::fs::write(dir.join("index.m3u8"), text);
        }
    }

    fn render_playlist(&self, target_secs: u64, rewind: bool) -> String {
        let segments = self.segments.read().unwrap_or_else(|e| e.into_inner());
        let start = if rewind {
            0
        } else {
            segments.len().saturating_sub(self.max_segments)
        };
        let items: Vec<m7s_plugin_hls::PlaylistSegment> = segments
            .iter()
            .skip(start)
            .map(|s| m7s_plugin_hls::PlaylistSegment {
                seq: s.seq,
                duration: s.duration,
            })
            .collect();
        let mut out = m7s_plugin_hls::playlist(&items, target_secs);
        if rewind {
            out = out.replacen(
                "#EXT-X-VERSION:3\n",
                "#EXT-X-VERSION:3\n#EXT-X-PLAYLIST-TYPE:EVENT\n",
                1,
            );
        }
        if self.encrypt {
            out = out.replacen(
                "#EXTM3U\n",
                "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n",
                1,
            );
        }
        out
    }

    pub fn playlist(&self, target_secs: u64) -> String {
        self.render_playlist(target_secs, false)
    }

    /// Full retained DVR window as an EVENT playlist (`?_HLS_rewind=YES`).
    pub fn playlist_rewind(&self, target_secs: u64) -> String {
        self.render_playlist(target_secs, true)
    }

    /// Append bytes produced for the segment currently being built.
    pub fn partial_append(&self, seq: u64, bytes: &[u8], duration: f64) {
        if bytes.is_empty() {
            return;
        }
        let mut partial = self.partial.write().unwrap_or_else(|e| e.into_inner());
        if partial.seq != seq {
            partial.seq = seq;
            partial.data.clear();
            partial.parts.clear();
        }
        let start = partial.data.len();
        partial.data.extend_from_slice(bytes);
        partial.parts.push(HlsPart {
            start,
            len: bytes.len(),
            duration,
        });
        partial.duration = duration;
    }

    pub fn partial_finish(&self) {
        let mut partial = self.partial.write().unwrap_or_else(|e| e.into_inner());
        *partial = PartialSegment::default();
    }

    pub fn part_target_ms(&self) -> u64 {
        self.part_ms
    }

    pub fn has_segments(&self) -> bool {
        !self
            .segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    /// Next sequence number after the newest completed or in-progress segment.
    pub fn latest_seq(&self) -> u64 {
        let segments = self.segments.read().unwrap_or_else(|e| e.into_inner());
        if let Some(last) = segments.back() {
            return last.seq + 1;
        }
        let partial = self.partial.read().unwrap_or_else(|e| e.into_inner());
        partial.seq
    }

    /// In-progress segment bytes, for LL-HLS parts / PRELOAD-HINT ranges.
    pub fn partial_segment(&self, seq: u64) -> Option<Arc<Vec<u8>>> {
        let partial = self.partial.read().unwrap_or_else(|e| e.into_inner());
        if partial.seq == seq && !partial.data.is_empty() {
            Some(Arc::new(partial.data.clone()))
        } else {
            None
        }
    }

    /// LL-HLS playlist with `EXT-X-PART` and `EXT-X-PRELOAD-HINT`.
    pub fn llhls_playlist(&self, target_secs: u64) -> String {
        let segments = self.segments.read().unwrap_or_else(|e| e.into_inner());
        let start = segments.len().saturating_sub(self.max_segments);
        let items: Vec<m7s_plugin_hls::PlaylistSegment> = segments
            .iter()
            .skip(start)
            .map(|s| m7s_plugin_hls::PlaylistSegment {
                seq: s.seq,
                duration: s.duration,
            })
            .collect();
        let partial = self.partial.read().unwrap_or_else(|e| e.into_inner());
        let first_seq = items.first().map(|s| s.seq).unwrap_or(partial.seq);
        let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:9\n");
        out.push_str(&format!("#EXT-X-TARGETDURATION:{}\n", target_secs.max(1)));
        out.push_str(&format!("#EXT-X-MEDIA-SEQUENCE:{first_seq}\n"));
        out.push_str(&format!(
            "#EXT-X-PART-INF:PART-TARGET={:.3}\n",
            self.part_ms as f64 / 1000.0
        ));
        out.push_str(&format!(
            "#EXT-X-SERVER-CONTROL:CAN-BLOCK-RELOAD=YES,PART-HOLD-BACK={:.3}\n",
            (self.part_ms as f64 / 1000.0) * 3.0
        ));
        for segment in &items {
            out.push_str(&format!(
                "#EXTINF:{:.3},\nseg-{}.ts\n",
                segment.duration, segment.seq
            ));
        }
        for part in &partial.parts {
            out.push_str(&format!(
                "#EXT-X-PART:DURATION={:.3},URI=\"seg-{}.ts\",BYTERANGE=\"{}@{}\"\n",
                part.duration, partial.seq, part.len, part.start
            ));
        }
        if !partial.data.is_empty() {
            out.push_str(&format!(
                "#EXT-X-PRELOAD-HINT:TYPE=PART,URI=\"seg-{}.ts\",BYTERANGE-START={}\n",
                partial.seq,
                partial.data.len()
            ));
        }
        out
    }

    pub fn key(&self) -> [u8; 16] {
        self.key
    }

    pub fn segment(&self, seq: u64) -> Option<std::sync::Arc<Vec<u8>>> {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|s| s.seq == seq)
            .map(|s| s.data.clone())
    }

    pub fn segment_count(&self) -> usize {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    pub fn segments(&self) -> Vec<Segment> {
        self.segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }
}

pub struct HlsManager {
    streams: Arc<StreamManager>,
    cfg: std::sync::RwLock<HlsConfig>,
    playlists: RwLock<HashMap<String, Arc<HlsStream>>>,
    vod: RwLock<HashMap<String, Arc<VodAsset>>>,
}

impl HlsManager {
    pub fn new(streams: Arc<StreamManager>, cfg: HlsConfig) -> Arc<Self> {
        Arc::new(Self {
            streams,
            cfg: std::sync::RwLock::new(cfg),
            playlists: RwLock::new(HashMap::new()),
            vod: RwLock::new(HashMap::new()),
        })
    }

    /// Apply a new HLS config at runtime. Existing playlists keep running;
    /// new/restarted playlists use the new segment/encryption settings.
    pub fn reload(&self, cfg: HlsConfig) {
        *self.cfg.write().unwrap_or_else(|e| e.into_inner()) = cfg;
        self.playlists
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn encrypt(&self) -> bool {
        self.cfg.read().unwrap_or_else(|e| e.into_inner()).encrypt
    }

    pub fn target_secs(&self) -> u64 {
        self.cfg
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .segment_secs
            .max(1)
    }

    /// Configured ABR master for `app/name`, if any.
    pub fn master_playlist(&self, app: &str, name: &str) -> Option<String> {
        let key = format!("{app}/{name}");
        let cfg = self.cfg.read().unwrap_or_else(|e| e.into_inner());
        let abr = cfg.abr.iter().find(|a| a.master == key)?;
        if abr.renditions.is_empty() {
            return None;
        }
        let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-INDEPENDENT-SEGMENTS\n");
        for r in &abr.renditions {
            out.push_str(&format!("#EXT-X-STREAM-INF:BANDWIDTH={}", r.bandwidth));
            if !r.resolution.is_empty() {
                out.push_str(&format!(",RESOLUTION={}", r.resolution));
            }
            if !r.codecs.is_empty() {
                out.push_str(&format!(",CODECS=\"{}\"", r.codecs));
            }
            out.push('\n');
            let path = r.path.trim_matches('/');
            if path.starts_with("http://") || path.starts_with("https://") {
                out.push_str(path);
            } else {
                out.push_str(&format!("/hls/{path}/index.m3u8"));
            }
            out.push('\n');
        }
        Some(out)
    }

    pub fn key_bytes(&self) -> [u8; 16] {
        parse_key(&self.cfg.read().unwrap_or_else(|e| e.into_inner()).key)
    }

    /// Export retained DVR segments [start,end] as a stable VOD asset.
    pub fn export_dvr(
        &self,
        app: &str,
        name: &str,
        start: u64,
        end: u64,
        asset: &str,
    ) -> Result<(String, usize, f64)> {
        let source = {
            let playlists = self.playlists.read().unwrap_or_else(|e| e.into_inner());
            playlists.get(&format!("{app}/{name}")).cloned()
        };
        let Some(source) = source else {
            bail!("stream {app}/{name} has no HLS/DVR history");
        };
        let segments: Vec<Segment> = source
            .segments
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|s| s.seq >= start && s.seq <= end)
            .cloned()
            .collect();
        if segments.is_empty() {
            bail!("no DVR segments in {start}-{end}");
        }
        let cfg = self.cfg.read().unwrap_or_else(|e| e.into_inner()).clone();
        let dir = std::path::Path::new(&cfg.output_dir)
            .join("vod")
            .join(asset);
        std::fs::create_dir_all(&dir)?;
        for seg in &segments {
            std::fs::write(dir.join(format!("seg-{}.ts", seg.seq)), seg.data.as_slice())?;
        }
        let target = source.segment_secs.max(1);
        let items: Vec<m7s_plugin_hls::PlaylistSegment> = segments
            .iter()
            .map(|s| m7s_plugin_hls::PlaylistSegment {
                seq: s.seq,
                duration: s.duration,
            })
            .collect();
        let mut playlist = m7s_plugin_hls::playlist(&items, target);
        if cfg.encrypt {
            playlist = playlist.replacen(
                "#EXTM3U\n",
                "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n",
                1,
            );
        }
        std::fs::write(dir.join("index.m3u8"), playlist.as_bytes())?;
        let duration: f64 = segments.iter().map(|s| s.duration).sum();
        let count = segments.len();
        self.vod.write().unwrap_or_else(|e| e.into_inner()).insert(
            asset.to_string(),
            Arc::new(VodAsset {
                segments,
                target_secs: target,
            }),
        );
        Ok((format!("/hls/vod/{asset}/index.m3u8"), count, duration))
    }

    pub fn vod_playlist(&self, asset: &str) -> Option<String> {
        let vod = self.vod.read().unwrap_or_else(|e| e.into_inner());
        let vod = vod.get(asset)?;
        let items: Vec<m7s_plugin_hls::PlaylistSegment> = vod
            .segments
            .iter()
            .map(|s| m7s_plugin_hls::PlaylistSegment {
                seq: s.seq,
                duration: s.duration,
            })
            .collect();
        let mut out = m7s_plugin_hls::playlist(&items, vod.target_secs);
        if self.cfg.read().unwrap_or_else(|e| e.into_inner()).encrypt {
            out = out.replacen(
                "#EXTM3U\n",
                "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n",
                1,
            );
        }
        Some(out)
    }

    pub fn vod_segment(&self, asset: &str, seq: u64) -> Option<Arc<Vec<u8>>> {
        let vod = self.vod.read().unwrap_or_else(|e| e.into_inner());
        vod.get(asset)?
            .segments
            .iter()
            .find(|s| s.seq == seq)
            .map(|s| s.data.clone())
    }

    pub fn ensure(&self, app: &str, name: &str) -> Option<Arc<HlsStream>> {
        if !self.cfg.read().unwrap_or_else(|e| e.into_inner()).enabled {
            return None;
        }
        let key = format!("{app}/{name}");
        let hls = {
            let mut map = self.playlists.write().unwrap_or_else(|e| e.into_inner());
            map.entry(key.clone())
                .or_insert_with(|| {
                    let cfg = self.cfg.read().unwrap_or_else(|e| e.into_inner());
                    Arc::new(HlsStream::with_dvr(
                        cfg.max_segments,
                        cfg.segment_secs,
                        cfg.ll_part_ms,
                        cfg.encrypt,
                        &cfg.key,
                        cfg.dvr_window,
                        cfg.write_to_disk,
                        &cfg.output_dir,
                        app,
                        name,
                    ))
                })
                .clone()
        };
        if hls
            .running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let Some(stream) = self.streams.get(app, name) else {
                hls.running.store(false, Ordering::Release);
                return Some(hls);
            };
            let target = self
                .cfg
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .segment_secs;
            let hls_task = hls.clone();
            tokio::spawn(async move {
                segment_loop(stream, hls_task.clone(), target).await;
                hls_task.running.store(false, Ordering::Release);
            });
        }
        Some(hls)
    }
}

async fn segment_loop(stream: Arc<crate::stream::Stream>, hls: Arc<HlsStream>, target_secs: u64) {
    let mut reader = stream.tag_reader_all();
    let mut segmenter = m7s_plugin_hls::Segmenter::new(target_secs.max(1));
    let part_ms = hls.part_target_ms();
    let mut last_part_len = 0usize;
    let mut segment_start_ts = 0u32;
    loop {
        let mut got = false;
        while let Some(tag) = reader.try_next() {
            got = true;
            let mut outputs = Vec::new();
            segmenter.push(&tag, &mut outputs);
            if outputs.is_empty() {
                let buffer = segmenter.buffer();
                let len = buffer.len();
                if len > last_part_len {
                    if last_part_len == 0 {
                        segment_start_ts = tag.timestamp;
                    }
                    let elapsed = tag.timestamp.saturating_sub(segment_start_ts);
                    if last_part_len == 0 || elapsed >= part_ms as u32 {
                        let duration = if last_part_len == 0 {
                            part_ms as f64 / 1000.0
                        } else {
                            elapsed as f64 / 1000.0
                        };
                        hls.partial_append(
                            segmenter.current_seq(),
                            &buffer[last_part_len..len],
                            duration,
                        );
                        last_part_len = len;
                    }
                }
            } else {
                hls.partial_finish();
                last_part_len = 0;
                for output in outputs {
                    hls.push(Segment {
                        seq: output.seq,
                        duration: output.duration,
                        data: std::sync::Arc::new(output.data),
                    });
                }
            }
        }
        if !got {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flv::FlvTag;
    use crate::stream::StreamManager;
    use m7s_plugin_hls::adts_frame;
    use std::sync::Arc;

    #[test]
    fn adts_header() {
        let frame = adts_frame(&[0x12, 0x10], &[1, 2, 3, 4]);
        assert_eq!(frame[0], 0xff);
        assert_eq!(frame[1], 0xf1);
        assert_eq!(frame.len(), 11);
    }

    #[test]
    fn segments_h264_keyframes() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let streams = StreamManager::new(100);
            let stream = streams.get_or_create("live", "test");
            let config = vec![
                0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e, 0x01, 0x00,
                0x03, 0x68, 0xce, 0x06, 0xe2,
            ];
            let mut seq = vec![0x17, 0, 0, 0, 0];
            seq.extend_from_slice(&config);
            stream.push(Arc::new(FlvTag::new(9, 0, seq)));
            for (ts, payload) in [(0u32, vec![0x65, 1, 2, 3]), (1500, vec![0x65, 4, 5, 6])] {
                let mut data = vec![0x17, 1, 0, 0, 0, 0, 0, 0, 0x04];
                data.extend_from_slice(&payload);
                stream.push(Arc::new(FlvTag::new(9, ts, data)));
            }
            let hls = HlsManager::new(
                streams.clone(),
                HlsConfig {
                    enabled: true,
                    segment_secs: 1,
                    max_segments: 4,
                    ..Default::default()
                },
            );
            let playlist = hls.ensure("live", "test").unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            let text = playlist.playlist(1);
            assert!(text.contains("#EXTM3U"), "{text}");
            assert!(text.contains("seg-0.ts"), "{text}");
            let segment = playlist.segment(0).expect("segment");
            assert_eq!(segment[0], 0x47);
        });
    }

    #[test]
    fn abr_master_from_config() {
        use crate::config::{AbrConfig, AbrRendition, HlsConfig};
        let cfg = HlsConfig {
            enabled: true,
            abr: vec![AbrConfig {
                master: "live/show".to_string(),
                renditions: vec![
                    AbrRendition {
                        path: "live/show_720p".to_string(),
                        bandwidth: 2_500_000,
                        resolution: "1280x720".to_string(),
                        codecs: "avc1.64001f,mp4a.40.2".to_string(),
                    },
                    AbrRendition {
                        path: "live/show_480p".to_string(),
                        bandwidth: 1_200_000,
                        resolution: "854x480".to_string(),
                        codecs: String::new(),
                    },
                ],
            }],
            ..Default::default()
        };
        let manager = HlsManager::new(StreamManager::new(1), cfg);
        let master = manager.master_playlist("live", "show").unwrap();
        assert!(master.contains("BANDWIDTH=2500000"), "{master}");
        assert!(master.contains("RESOLUTION=1280x720"), "{master}");
        assert!(
            master.contains("/hls/live/show_720p/index.m3u8"),
            "{master}"
        );
        assert!(
            master.contains("/hls/live/show_480p/index.m3u8"),
            "{master}"
        );
        assert!(manager.master_playlist("live", "other").is_none());
    }

    #[test]
    fn llhls_parts_playlist() {
        let h = HlsStream::with_dvr(4, 1, 500, false, "", 0, false, "", "", "");
        h.push(Segment {
            seq: 0,
            duration: 1.0,
            data: Arc::new(vec![0x47; 188]),
        });
        h.partial_append(1, &[0x47; 188], 0.5);
        h.partial_append(1, &[0x47; 188], 0.5);
        let text = h.llhls_playlist(1);
        assert!(text.contains("#EXT-X-PART-INF:PART-TARGET=0.500"), "{text}");
        assert!(text.contains("#EXT-X-PART:DURATION=0.500"), "{text}");
        assert!(text.contains("BYTERANGE=\"188@0\""), "{text}");
        assert!(text.contains("BYTERANGE=\"188@188\""), "{text}");
        assert!(text.contains("#EXT-X-PRELOAD-HINT"), "{text}");
        assert!(text.contains("BYTERANGE-START=376"), "{text}");
        assert!(h.partial_segment(1).is_some());
    }

    #[test]
    fn dvr_export_creates_vod_asset() {
        use crate::config::HlsConfig;
        let dir = std::env::temp_dir().join(format!(
            "m7s-hls-vod-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cfg = HlsConfig {
            enabled: true,
            segment_secs: 1,
            max_segments: 4,
            write_to_disk: true,
            output_dir: dir.to_str().unwrap().to_string(),
            dvr_window: 10,
            ..Default::default()
        };
        let manager = HlsManager::new(StreamManager::new(1), cfg.clone());
        let hls = HlsStream::with_dvr(
            4,
            1,
            500,
            false,
            "",
            10,
            true,
            cfg.output_dir.as_str(),
            "live",
            "show",
        );
        for seq in 0..4u64 {
            hls.push(Segment {
                seq,
                duration: 1.0,
                data: Arc::new(vec![0x47, seq as u8]),
            });
        }
        manager
            .playlists
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert("live/show".to_string(), Arc::new(hls));
        let (url, count, duration) = manager.export_dvr("live", "show", 1, 2, "clip").unwrap();
        assert_eq!(url, "/hls/vod/clip/index.m3u8");
        assert_eq!(count, 2);
        assert!((duration - 2.0).abs() < 0.001);
        let playlist = manager.vod_playlist("clip").unwrap();
        assert!(playlist.contains("seg-1.ts"), "{playlist}");
        assert!(playlist.contains("seg-2.ts"), "{playlist}");
        assert!(manager.vod_segment("clip", 2).is_some());
        assert!(
            dir.join("vod/clip/index.m3u8").exists(),
            "exported playlist missing"
        );
        assert!(dir.join("vod/clip/seg-2.ts").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dvr_reloads_from_disk() {
        let dir = std::env::temp_dir().join(format!(
            "m7s-hls-reload-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let first = HlsStream::with_dvr(
            2,
            1,
            500,
            false,
            "",
            10,
            true,
            dir.to_str().unwrap(),
            "live",
            "reload",
        );
        for seq in 0..4u64 {
            first.push(Segment {
                seq,
                duration: 1.0,
                data: Arc::new(vec![0x47, seq as u8]),
            });
        }
        drop(first);
        let restored = HlsStream::with_dvr(
            2,
            1,
            500,
            false,
            "",
            10,
            true,
            dir.to_str().unwrap(),
            "live",
            "reload",
        );
        let playlist = restored.playlist_rewind(1);
        assert!(playlist.contains("seg-0.ts"), "{playlist}");
        assert!(playlist.contains("seg-3.ts"), "{playlist}");
        assert!(restored.segment(3).is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dvr_rewind_and_disk_retention() {
        let dir = std::env::temp_dir().join(format!(
            "m7s-hls-dvr-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let h = HlsStream::with_dvr(
            2,
            1,
            500,
            false,
            "",
            3,
            true,
            dir.to_str().unwrap(),
            "live",
            "dvr",
        );
        for seq in 0..10u64 {
            h.push(Segment {
                seq,
                duration: 1.0,
                data: Arc::new(vec![0x47, seq as u8]),
            });
        }
        let live = h.playlist(1);
        assert!(live.contains("seg-9.ts"), "{live}");
        assert!(!live.contains("seg-0.ts"), "{live}");
        let rewind = h.playlist_rewind(1);
        assert!(rewind.contains("#EXT-X-PLAYLIST-TYPE:EVENT"), "{rewind}");
        assert!(rewind.contains("seg-5.ts"), "{rewind}");
        assert!(rewind.contains("seg-9.ts"), "{rewind}");
        assert!(!rewind.contains("seg-4.ts"), "{rewind}");
        let seg_dir = dir.join("live").join("dvr");
        assert!(seg_dir.join("seg-9.ts").exists());
        assert!(!seg_dir.join("seg-4.ts").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}

pub(crate) fn encrypt_segment(data: &[u8], key: &[u8; 16], seq: u64) -> Vec<u8> {
    use aes::cipher::block_padding::Pkcs7;
    use aes::cipher::{BlockModeEncrypt, KeyIvInit};
    let mut iv = [0u8; 16];
    iv[8..].copy_from_slice(&seq.to_be_bytes());
    let enc = cbc::Encryptor::<aes::Aes128>::new(key.into(), (&iv).into());
    enc.encrypt_padded_vec::<Pkcs7>(data)
}

#[cfg(test)]
mod encrypt_tests {
    use super::*;
    use aes::cipher::block_padding::Pkcs7;
    use aes::cipher::{BlockModeDecrypt, KeyIvInit};

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let key = [7u8; 16];
        let plain = b"hello hls segment";
        let cipher = encrypt_segment(plain, &key, 3);
        assert_ne!(&cipher[..], &plain[..]);
        let mut iv = [0u8; 16];
        iv[8..].copy_from_slice(&3u64.to_be_bytes());
        let dec = cbc::Decryptor::<aes::Aes128>::new((&key).into(), (&iv).into());
        let out = dec.decrypt_padded_vec::<Pkcs7>(&cipher).unwrap();
        assert_eq!(out, plain);
    }

    #[test]
    fn playlist_has_key() {
        let h = HlsStream::new(6, true, &"11".repeat(16));
        assert!(h.playlist(4).contains("EXT-X-KEY"));
        let h2 = HlsStream::new(6, false, "");
        assert!(!h2.playlist(4).contains("EXT-X-KEY"));
    }
}

fn parse_key(key_hex: &str) -> [u8; 16] {
    let mut key = [0u8; 16];
    if key_hex.len() >= 32 {
        for (i, slot) in key.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&key_hex[i * 2..i * 2 + 2], 16).unwrap_or(0);
        }
    }
    key
}
