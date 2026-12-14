pub mod fmp4;

// HLS playlist generation.
#[derive(Debug, Clone, Copy)]
pub struct PlaylistSegment {
    pub seq: u64,
    pub duration: f64,
}

pub fn playlist(segments: &[PlaylistSegment], target_secs: u64) -> String {
    let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:3\n");
    out.push_str(&format!("#EXT-X-TARGETDURATION:{}\n", target_secs.max(1)));
    out.push_str(&format!(
        "#EXT-X-MEDIA-SEQUENCE:{}\n",
        segments.first().map(|s| s.seq).unwrap_or(0)
    ));
    for segment in segments {
        out.push_str(&format!(
            "#EXTINF:{:.3},\nseg-{}.ts\n",
            segment.duration, segment.seq
        ));
    }
    out
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub bandwidth: u32,
    pub resolution: String,
    pub uri: String,
}

/// Multivariant (master) playlist.
pub fn master_playlist(variants: &[Variant]) -> String {
    let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:3\n");
    for v in variants {
        out.push_str(&format!(
            "#EXT-X-STREAM-INF:BANDWIDTH={},RESOLUTION={}\n{}\n",
            v.bandwidth, v.resolution, v.uri
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use m7s_sdk::Tag;

    #[test]
    fn segmenter_emits_audio_pid() {
        let mut seg = Segmenter::new(1);
        let mut vcfg = vec![0x17, 0, 0, 0, 0, 0x01, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4];
        vcfg.extend_from_slice(&[0x67, 0x42, 0, 0x1e]);
        vcfg.push(1);
        vcfg.extend_from_slice(&[0, 4, 0x68, 0xce, 6, 0xe2]);
        let mut out = Vec::new();
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 0,
                data: vcfg,
            },
            &mut out,
        );
        seg.push(
            &Tag {
                tag_type: 8,
                timestamp: 0,
                data: vec![0xaf, 0, 0x12, 0x10],
            },
            &mut out,
        );
        let mut key = vec![0x17, 1, 0, 0, 0, 0, 0, 0, 4];
        key.extend_from_slice(&[0x65, 1, 2, 3]);
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 0,
                data: key.clone(),
            },
            &mut out,
        );
        seg.push(
            &Tag {
                tag_type: 8,
                timestamp: 100,
                data: vec![0xaf, 1, 1, 2, 3],
            },
            &mut out,
        );
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 1500,
                data: key,
            },
            &mut out,
        );
        let data = &out.last().expect("segment").data;
        let mut audio = 0;
        for p in data.chunks(188) {
            if p.len() == 188
                && p[0] == 0x47
                && (((p[1] as u16 & 0x1f) << 8) | p[2] as u16) == 0x101
            {
                audio += 1;
            }
        }
        assert!(audio > 0, "no audio packets");
    }

    #[test]
    fn renders() {
        let text = playlist(
            &[PlaylistSegment {
                seq: 3,
                duration: 2.0,
            }],
            2,
        );
        assert!(text.contains("#EXTM3U"));
        assert!(text.contains("#EXT-X-MEDIA-SEQUENCE:3"));
        assert!(text.contains("seg-3.ts"));
    }

    #[test]
    fn master() {
        let text = master_playlist(&[Variant {
            bandwidth: 800_000,
            resolution: "640x360".into(),
            uri: "low.m3u8".into(),
        }]);
        assert!(text.contains("BANDWIDTH=800000"));
        assert!(text.contains("low.m3u8"));
    }
}

// HLS segmenter.
use m7s_codec::TsMuxer;

#[derive(Debug, Clone)]
pub struct Output {
    pub seq: u64,
    pub duration: f64,
    pub data: Vec<u8>,
}
pub struct Segmenter {
    mux: TsMuxer,
    buffer: Vec<u8>,
    enabled: bool,
    seq: u64,
    seg_start_ms: u32,
    seg_start_set: bool,
    target_ms: u32,
    sps_pps: Vec<u8>,
    nal_len: usize,
    asc: Vec<u8>,
    last_audio_pts: u64,
    hvcc: Vec<u8>,
    hevc: bool,
    has_video: bool,
}

impl Segmenter {
    pub fn new(target_secs: u64) -> Self {
        Self {
            mux: TsMuxer::new(),
            buffer: Vec::new(),
            enabled: false,
            seq: 0,
            seg_start_ms: 0,
            seg_start_set: false,
            target_ms: (target_secs * 1000) as u32,
            sps_pps: Vec::new(),
            nal_len: 4,
            asc: Vec::new(),
            last_audio_pts: 0,
            hvcc: Vec::new(),
            hevc: false,
            has_video: false,
        }
    }

    pub fn push(&mut self, tag: &m7s_sdk::Tag, out: &mut Vec<Output>) {
        match tag.tag_type {
            9 => self.video(tag, out),
            8 => self.audio(tag, out),
            _ => {}
        }
    }

    /// Flush the buffered segment (used by offline PS/TS conversion).
    pub fn flush(&mut self, out: &mut Vec<Output>) {
        self.finalize(out);
    }

    /// Bytes accumulated for the segment currently being built.
    pub fn buffer(&self) -> &[u8] {
        &self.buffer
    }

    /// Sequence number of the segment currently being built.
    pub fn current_seq(&self) -> u64 {
        self.seq
    }

    fn video(&mut self, tag: &m7s_sdk::Tag, out: &mut Vec<Output>) {
        if tag.data.len() > 8
            && tag.data[0] & 0x80 != 0
            && (&tag.data[1..5] == b"hvc1" || &tag.data[1..5] == b"hev1")
        {
            self.video_hevc(tag, out);
            return;
        }
        if tag.data.len() < 5 || (tag.data[0] & 0x0f) != 7 {
            return;
        }
        self.has_video = true;
        let keyframe = (tag.data[0] >> 4) == 1;
        match tag.data[1] {
            0 => self.parse_avc_config(&tag.data[5..]),
            1 => {
                if keyframe
                    && self.seg_start_set
                    && self.enabled
                    && tag.timestamp.wrapping_sub(self.seg_start_ms) >= self.target_ms
                    && !self.buffer.is_empty()
                {
                    self.finalize(out);
                }
                if !self.enabled {
                    // Start a segment only on a keyframe: a mid-GOP start has
                    // no decodable reference frame and breaks HLS players.
                    if !keyframe {
                        return;
                    }
                    self.enabled = true;
                    self.seg_start_ms = tag.timestamp;
                    self.seg_start_set = true;
                    self.buffer.clear();
                    self.mux.write_tables(&mut self.buffer);
                }
                let mut annex = Vec::with_capacity(tag.data.len() + self.sps_pps.len());
                if keyframe {
                    annex.extend_from_slice(&self.sps_pps);
                }
                let mut pos = 5;
                while pos + self.nal_len <= tag.data.len() {
                    let len = read_nal_len(&tag.data[pos..], self.nal_len);
                    pos += self.nal_len;
                    if len == 0 || pos + len > tag.data.len() {
                        break;
                    }
                    annex.extend_from_slice(&[0, 0, 0, 1]);
                    annex.extend_from_slice(&tag.data[pos..pos + len]);
                    pos += len;
                }
                let cts = read_cts(&tag.data[2..5]);
                let dts = tag.timestamp as u64 * 90;
                let pts = ((tag.timestamp as i64 + cts as i64).max(0) as u64) * 90;
                self.mux.write_video(&mut self.buffer, &annex, pts, dts);
            }
            _ => {}
        }
    }

    fn video_hevc(&mut self, tag: &m7s_sdk::Tag, out: &mut Vec<Output>) {
        if tag.data.len() < 13 {
            return;
        }
        self.has_video = true;
        if tag.data[0] & 1 == 0 || (tag.data[5] == 1 && tag.data[6] == 1) {
            self.parse_hevc_config(&tag.data[5..]);
            return;
        }
        if !self.hevc {
            return;
        }
        let len_at = |off: usize| -> Option<u32> {
            let b = tag.data.get(off..off + 4)?;
            let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
            (n > 0 && n <= tag.data.len().saturating_sub(off + 4)).then_some(n as u32)
        };
        let off = if len_at(5).is_some() { 5 } else { 8 };
        let keyframe = tag
            .data
            .get(off + 4)
            .map(|b| (16..=21).contains(&(b >> 1)))
            .unwrap_or(false);
        if keyframe
            && self.seg_start_set
            && self.enabled
            && tag.timestamp.wrapping_sub(self.seg_start_ms) >= self.target_ms
            && !self.buffer.is_empty()
        {
            self.finalize(out);
        }
        if !self.enabled {
            if !keyframe {
                return;
            }
            self.enabled = true;
            self.seg_start_ms = tag.timestamp;
            self.seg_start_set = true;
            self.buffer.clear();
            self.mux.write_tables(&mut self.buffer);
        }
        let mut annex = Vec::new();
        if keyframe {
            annex.extend_from_slice(&self.hvcc);
        }
        let mut pos = off;
        while pos + 4 <= tag.data.len() {
            let len = u32::from_be_bytes([
                tag.data[pos],
                tag.data[pos + 1],
                tag.data[pos + 2],
                tag.data[pos + 3],
            ]) as usize;
            pos += 4;
            if len == 0 || pos + len > tag.data.len() {
                break;
            }
            annex.extend_from_slice(&[0, 0, 0, 1]);
            annex.extend_from_slice(&tag.data[pos..pos + len]);
            pos += len;
        }
        let cts = if off == 8 {
            ((tag.data[5] as i32) << 16 | (tag.data[6] as i32) << 8 | tag.data[7] as i32) as i64
        } else {
            0
        };
        let dts = tag.timestamp as u64 * 90;
        let pts = ((tag.timestamp as i64 + cts).max(0) as u64) * 90;
        self.mux.write_video(&mut self.buffer, &annex, pts, dts);
    }

    fn parse_hevc_config(&mut self, data: &[u8]) {
        if data.len() < 23 {
            return;
        }
        self.hevc = true;
        self.mux = TsMuxer::new_hevc();
        self.enabled = false;
        self.buffer.clear();
        self.hvcc.clear();
        let mut pos = 23;
        while pos + 3 <= data.len() {
            let num = ((data[pos + 1] as usize) << 8) | data[pos + 2] as usize;
            pos += 3;
            for _ in 0..num {
                if pos + 2 > data.len() {
                    return;
                }
                let len = ((data[pos] as usize) << 8) | data[pos + 1] as usize;
                pos += 2;
                if len == 0 || pos + len > data.len() {
                    return;
                }
                self.hvcc.extend_from_slice(&[0, 0, 0, 1]);
                self.hvcc.extend_from_slice(&data[pos..pos + len]);
                pos += len;
            }
        }
    }

    fn audio(&mut self, tag: &m7s_sdk::Tag, out: &mut Vec<Output>) {
        if tag.data.len() < 2 || (tag.data[0] >> 4) != 10 {
            return;
        }
        match tag.data[1] {
            0 => self.asc = tag.data[2..].to_vec(),
            1 if !self.asc.is_empty() => {
                if self.has_video {
                    // For A/V streams, segment boundaries follow video
                    // keyframes; audio before the first keyframe is dropped
                    // instead of starting an undecodable segment.
                    if !self.enabled {
                        return;
                    }
                } else if !self.enabled {
                    self.enabled = true;
                    self.seg_start_ms = tag.timestamp;
                    self.seg_start_set = true;
                    self.buffer.clear();
                    self.mux.write_tables(&mut self.buffer);
                } else if tag.timestamp.wrapping_sub(self.seg_start_ms) >= self.target_ms
                    && !self.buffer.is_empty()
                {
                    self.finalize(out);
                    self.enabled = true;
                    self.seg_start_ms = tag.timestamp;
                    self.seg_start_set = true;
                    self.buffer.clear();
                    self.mux.write_tables(&mut self.buffer);
                }
                let adts = adts_frame(&self.asc, &tag.data[2..]);
                let mut pts = tag.timestamp as u64 * 90;
                if pts <= self.last_audio_pts {
                    pts = self.last_audio_pts + 1;
                }
                self.last_audio_pts = pts;
                self.mux.write_audio(&mut self.buffer, &adts, pts);
            }
            _ => {}
        }
    }

    fn parse_avc_config(&mut self, data: &[u8]) {
        if data.len() < 7 {
            return;
        }
        self.nal_len = (data[4] & 0x03) as usize + 1;
        let mut pos = 6;
        let num_sps = (data[5] & 0x1f) as usize;
        let mut out = Vec::new();
        for _ in 0..num_sps {
            if pos + 2 > data.len() {
                return;
            }
            let len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
            pos += 2;
            if pos + len > data.len() {
                return;
            }
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&data[pos..pos + len]);
            pos += len;
        }
        if pos >= data.len() {
            return;
        }
        let num_pps = data[pos] as usize;
        pos += 1;
        for _ in 0..num_pps {
            if pos + 2 > data.len() {
                return;
            }
            let len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
            pos += 2;
            if pos + len > data.len() {
                return;
            }
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&data[pos..pos + len]);
            pos += len;
        }
        self.sps_pps = out;
    }

    fn finalize(&mut self, out: &mut Vec<Output>) {
        if self.buffer.is_empty() {
            return;
        }
        let duration = (self.target_ms as f64 / 1000.0).max(0.1);
        out.push(Output {
            seq: self.seq,
            duration,
            data: std::mem::take(&mut self.buffer),
        });
        self.seq += 1;
        self.mux = if self.hevc {
            TsMuxer::new_hevc()
        } else {
            TsMuxer::new()
        };
        self.enabled = false;
        self.seg_start_set = false;
    }
}

fn read_nal_len(data: &[u8], n: usize) -> usize {
    match n {
        1 => data[0] as usize,
        2 => u16::from_be_bytes([data[0], data[1]]) as usize,
        3 => u32::from_be_bytes([0, data[0], data[1], data[2]]) as usize,
        _ => u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize,
    }
}

fn read_cts(data: &[u8]) -> i32 {
    let v = u32::from_be_bytes([0, data[0], data[1], data[2]]);
    if v & 0x80_0000 != 0 {
        (v | 0xff00_0000) as i32
    } else {
        v as i32
    }
}

pub fn adts_frame(asc: &[u8], frame: &[u8]) -> Vec<u8> {
    let object_type = asc.first().map(|b| (b >> 3) & 0x1f).unwrap_or(2).max(1);
    let profile = (object_type - 1).min(3);
    let freq = asc
        .first()
        .map(|b| ((b & 0x07) << 1) | (asc.get(1).copied().unwrap_or(0) >> 7))
        .unwrap_or(4);
    let channel = asc.get(1).map(|b| (b >> 3) & 0x0f).unwrap_or(2).max(1);
    let len = frame.len() + 7;
    let mut out = Vec::with_capacity(len);
    out.push(0xff);
    out.push(0xf1);
    out.push((profile << 6) | (freq << 2) | (channel >> 2));
    out.push(((channel & 3) << 6) | ((len >> 11) as u8 & 0x03));
    out.push((len >> 3) as u8);
    out.push((((len & 0x07) as u8) << 5) | 0x1f);
    out.push(0xfc);
    out.extend_from_slice(frame);
    out
}

#[cfg(test)]
mod segment_tests {
    use super::*;
    use m7s_sdk::Tag;

    #[test]
    fn segmenter_emits_ts() {
        let mut seg = Segmenter::new(1);
        let mut cfg = vec![0x17, 0, 0, 0, 0, 0x01, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4];
        cfg.extend_from_slice(&[0x67, 0x42, 0, 0x1e]);
        cfg.push(1);
        cfg.extend_from_slice(&[0, 4, 0x68, 0xce, 6, 0xe2]);
        let mut out = Vec::new();
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 0,
                data: cfg,
            },
            &mut out,
        );

        let mut key = vec![0x17, 1, 0, 0, 0, 0, 0, 0, 4];
        key.extend_from_slice(&[0x65, 1, 2, 3]);
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 0,
                data: key.clone(),
            },
            &mut out,
        );
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 1500,
                data: key,
            },
            &mut out,
        );
        assert!(!out.is_empty());
        assert_eq!(out[0].data[0], 0x47);
    }

    #[test]
    fn segmenter_emits_hevc_ts() {
        let mut seg = Segmenter::new(1);
        let mut hvcc = vec![
            1, 1, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 0x1e, 0, 0, 0, 0, 0, 0, 0, 0, 0x0f, 1,
        ];
        hvcc.extend_from_slice(&[0x20, 0x00, 0x01, 0x00, 0x02, 0x40, 0x01]);
        let mut cfg = vec![0x90, b'h', b'v', b'c', b'1'];
        cfg.extend_from_slice(&hvcc);
        let mut out = Vec::new();
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 0,
                data: cfg,
            },
            &mut out,
        );
        let sample = vec![
            0x91, b'h', b'v', b'c', b'1', 0, 0, 0, 0, 0, 0, 2, 0x28, 0x01,
        ];
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 0,
                data: sample.clone(),
            },
            &mut out,
        );
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 2000,
                data: sample,
            },
            &mut out,
        );
        assert!(!out.is_empty());
        assert!(
            out[0]
                .data
                .windows(6)
                .any(|w| w == [0, 0, 0, 1, 0x28, 0x01])
        );
        let pmt = out[0]
            .data
            .windows(3)
            .position(|w| w == [0x02, 0xb0, 0x17])
            .expect("PMT");
        assert_eq!(
            out[0].data[pmt + 12],
            0x24,
            "PMT stream_type should be HEVC"
        );
    }

    #[test]
    fn segmenter_waits_for_keyframe_and_keeps_config() {
        let mut seg = Segmenter::new(1);
        let mut cfg = vec![0x17, 0, 0, 0, 0, 0x01, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4];
        cfg.extend_from_slice(&[0x67, 0x42, 0, 0x1e]);
        cfg.push(1);
        cfg.extend_from_slice(&[0, 4, 0x68, 0xce, 6, 0xe2]);
        let mut out = Vec::new();
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 0,
                data: cfg,
            },
            &mut out,
        );
        // Config + audio + a mid-GOP video frame must not start a segment.
        seg.push(
            &Tag {
                tag_type: 8,
                timestamp: 0,
                data: vec![0xaf, 0, 0x12, 0x10],
            },
            &mut out,
        );
        seg.push(
            &Tag {
                tag_type: 8,
                timestamp: 100,
                data: vec![0xaf, 1, 1, 2, 3, 4],
            },
            &mut out,
        );
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 120,
                data: vec![0x27, 1, 0, 0, 0, 0, 0, 0, 4, 0x41, 1, 2, 3],
            },
            &mut out,
        );
        assert!(out.is_empty(), "no output before a keyframe");
        assert!(seg.buffer().is_empty(), "no segment started mid-GOP");

        let key = vec![0x17, 1, 0, 0, 0, 0, 0, 0, 4, 0x65, 1, 2, 3];
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 1000,
                data: key.clone(),
            },
            &mut out,
        );
        assert!(!seg.buffer().is_empty(), "keyframe starts segment");
        seg.push(
            &Tag {
                tag_type: 9,
                timestamp: 3000,
                data: key,
            },
            &mut out,
        );
        assert_eq!(out.len(), 1);
        assert!(out[0].data.windows(5).any(|w| w == [0, 0, 0, 1, 0x67]));
        assert!(out[0].data.windows(5).any(|w| w == [0, 0, 0, 1, 0x68]));
    }
}
