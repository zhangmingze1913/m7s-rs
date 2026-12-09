//! On-demand fMP4 pack from the current GOP cache (video-only).

use m7s_codec::FlvTag;
use m7s_plugin_hls::fmp4::{
    Sample, init_segment, init_segment_av_av1, init_segment_av_hevc, init_segment_av_vp9,
    init_segment_av1, init_segment_vp9, media_segment,
};

pub struct Part {
    pub data: Vec<u8>,
    pub duration: f64,
}

pub struct Segment {
    pub data: Vec<u8>,
    pub duration: f64,
    pub parts: Vec<Part>,
}

fn avc_config(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if data.len() < 11 || data[0] != 0x17 || data[1] != 0 {
        return None;
    }
    let cfg = &data[5..];
    let sps_len = u16::from_be_bytes([cfg[6], cfg[7]]) as usize;
    if cfg.len() < 8 + sps_len + 3 {
        return None;
    }
    let sps = cfg[8..8 + sps_len].to_vec();
    let pps_len = u16::from_be_bytes([cfg[8 + sps_len + 1], cfg[8 + sps_len + 2]]) as usize;
    if cfg.len() < 8 + sps_len + 3 + pps_len {
        return None;
    }
    let pps = cfg[8 + sps_len + 3..8 + sps_len + 3 + pps_len].to_vec();
    Some((sps, pps))
}

fn build_segment(seq: u32, base: u64, samples: &[Sample]) -> Segment {
    let data = media_segment(seq, base, samples, 90_000);
    let total: u32 = samples.iter().map(|s| s.duration).sum();
    let mut parts = Vec::new();
    let mut start = base;
    let mut first = 0usize;
    let mut dur = 0u32;
    // Slice the sample array instead of cloning every sample into a scratch
    // Vec: `media_segment` only reads, so a sub-slice is enough.
    for (i, s) in samples.iter().enumerate() {
        dur += s.duration;
        if dur >= 45_000 {
            let d = dur as f64 / 90_000.0;
            parts.push(Part {
                data: media_segment(seq, start, &samples[first..=i], 90_000),
                duration: d,
            });
            start += dur as u64;
            dur = 0;
            first = i + 1;
        }
    }
    if first < samples.len() {
        let d = dur as f64 / 90_000.0;
        parts.push(Part {
            data: media_segment(seq, start, &samples[first..], 90_000),
            duration: d,
        });
    }
    Segment {
        data,
        duration: total as f64 / 90_000.0,
        parts,
    }
}
/// Returns (init, all GOP segments).
pub struct HevcSample {
    pub data: Vec<u8>,
    pub duration: u32,
    pub key: bool,
    pub cts: i32,
}

fn be32(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&be32((8 + payload.len()) as u32));
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

fn full(kind: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![version];
    body.extend_from_slice(&flags.to_be_bytes()[1..]);
    body.extend_from_slice(payload);
    bx(kind, &body)
}

fn media_segment_hevc(sequence: u32, base: u64, samples: &[HevcSample]) -> Vec<u8> {
    let mut trun = Vec::new();
    trun.extend_from_slice(&be32(samples.len() as u32));
    trun.extend_from_slice(&be32(0));
    for s in samples {
        trun.extend_from_slice(&be32(s.duration));
        trun.extend_from_slice(&be32(s.data.len() as u32));
        trun.extend_from_slice(&be32(if s.key { 0x0200_0000 } else { 0x0101_0000 }));
        trun.extend_from_slice(&s.cts.to_be_bytes());
    }
    let trun = full(b"trun", 1, 0x000F01, &trun);
    let tfhd = full(b"tfhd", 0, 0x020000, &be32(1));
    let tfdt = full(b"tfdt", 1, 0, &base.to_be_bytes());
    let mut traf_body = Vec::new();
    traf_body.extend_from_slice(&tfhd);
    traf_body.extend_from_slice(&tfdt);
    traf_body.extend_from_slice(&trun);
    let traf = bx(b"traf", &traf_body);
    let mut moof_body = Vec::new();
    moof_body.extend_from_slice(&full(b"mfhd", 0, 0, &be32(sequence)));
    moof_body.extend_from_slice(&traf);
    let mut moof = bx(b"moof", &moof_body);
    let data_offset = (moof.len() + 8) as u32;
    if let Some(pos) = moof.windows(4).position(|w| w == b"trun") {
        moof[pos + 12..pos + 16].copy_from_slice(&data_offset.to_be_bytes());
    }
    let mut mdat = Vec::new();
    for s in samples {
        mdat.extend_from_slice(&s.data);
    }
    let mut out = moof;
    out.extend_from_slice(&bx(b"mdat", &mdat));
    out
}

fn hevc_sample_ts(tag: &FlvTag) -> Option<HevcSample> {
    if tag.tag_type != 9 || tag.data.len() < 13 || tag.data[0] & 0x80 == 0 {
        return None;
    }
    if &tag.data[1..5] != b"hvc1" && &tag.data[1..5] != b"hev1" {
        return None;
    }
    if tag.data[0] & 1 == 0 || (tag.data[5] == 1 && tag.data[6] == 1) {
        return None;
    }
    let len_at = |off: usize| -> Option<u32> {
        let b = tag.data.get(off..off + 4)?;
        let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
        (n > 0 && n <= tag.data.len().saturating_sub(off + 4)).then_some(n as u32)
    };
    let off = if len_at(5).is_some() { 5 } else { 8 };
    let cts = if off == 8 {
        let b = tag.data.get(5..8)?;
        (b[0] as i32) << 16 | (b[1] as i32) << 8 | b[2] as i32
    } else {
        0
    };
    let nal_type = tag.data.get(off + 4).map(|b| b >> 1)?;
    Some(HevcSample {
        data: tag.data[off..].to_vec(),
        duration: 0,
        key: (16..=21).contains(&nal_type),
        cts,
    })
}

fn find_box(data: &[u8], base: usize, kind: &[u8; 4]) -> Option<(usize, usize)> {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let size =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        if size < 8 || pos + size > data.len() {
            return None;
        }
        if &data[pos + 4..pos + 8] == kind {
            return Some((base + pos, size));
        }
        let container = matches!(
            &data[pos + 4..pos + 8],
            b"moov"
                | b"trak"
                | b"mdia"
                | b"minf"
                | b"stbl"
                | b"edts"
                | b"dinf"
                | b"mvex"
                | b"moof"
                | b"traf"
        );
        if container {
            if let Some(found) = find_box(&data[pos + 8..pos + size], base + pos + 8, kind) {
                return Some(found);
            }
        }
        pos += size;
    }
    None
}

fn audio_frames(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<Vec<u8>>)> {
    let asc = tags
        .iter()
        .find(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 0)?
        .data[2..]
        .to_vec();
    let frames: Vec<Vec<u8>> = tags
        .iter()
        .filter(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 1)
        .map(|t| t.data[2..].to_vec())
        .collect();
    if frames.is_empty() {
        return None;
    }
    Some((asc, frames))
}

fn build_stbl(stsd: &[u8], samples: &[(Vec<u8>, u32, i32)]) -> Vec<u8> {
    let mut stts_entries = Vec::new();
    let mut last = None;
    let mut count = 0u32;
    for s in samples {
        if last == Some(s.1) {
            count += 1;
        } else {
            if let Some(d) = last {
                stts_entries.push((count, d));
            }
            last = Some(s.1);
            count = 1;
        }
    }
    if let Some(d) = last {
        stts_entries.push((count, d));
    }
    let mut stts = Vec::new();
    stts.extend_from_slice(&be32(stts_entries.len() as u32));
    for (c, d) in &stts_entries {
        stts.extend_from_slice(&be32(*c));
        stts.extend_from_slice(&be32(*d));
    }
    let has_cts = samples.iter().any(|s| s.2 != 0);
    let mut stsc = Vec::new();
    stsc.extend_from_slice(&be32(1));
    stsc.extend_from_slice(&be32(1));
    stsc.extend_from_slice(&be32(1));
    stsc.extend_from_slice(&be32(1));
    let mut stsz = Vec::new();
    stsz.extend_from_slice(&be32(0));
    stsz.extend_from_slice(&be32(samples.len() as u32));
    for s in samples {
        stsz.extend_from_slice(&be32(s.0.len() as u32));
    }
    let mut stco = Vec::new();
    stco.extend_from_slice(&be32(samples.len() as u32));
    for _ in samples {
        stco.extend_from_slice(&be32(0));
    }
    let mut content = stsd.to_vec();
    content.extend_from_slice(&full(b"stts", 0, 0, &stts));
    if has_cts {
        let mut ctts = Vec::new();
        ctts.extend_from_slice(&be32(samples.len() as u32));
        for s in samples {
            ctts.extend_from_slice(&be32(s.2.max(0) as u32));
        }
        content.extend_from_slice(&full(b"ctts", 0, 0, &ctts));
    }
    content.extend_from_slice(&full(b"stsc", 0, 0, &stsc));
    content.extend_from_slice(&full(b"stsz", 0, 0, &stsz));
    content.extend_from_slice(&full(b"stco", 0, 0, &stco));
    bx(b"stbl", &content)
}

fn patch_stco(moov: &mut [u8], nth: usize, start: u32, sizes: &[usize]) {
    let mut seen = 0usize;
    let mut pos = 0usize;
    while pos + 4 <= moov.len() {
        if &moov[pos..pos + 4] == b"stco" {
            if seen == nth {
                let entries = pos + 12;
                let mut off = start;
                for (i, size) in sizes.iter().enumerate() {
                    let at = entries + i * 4;
                    if at + 4 > moov.len() {
                        return;
                    }
                    moov[at..at + 4].copy_from_slice(&be32(off));
                    off += *size as u32;
                }
                return;
            }
            seen += 1;
        }
        pos += 1;
    }
}

fn pack_mp4_with_audio(
    video_init: &[u8],
    video: &[(Vec<u8>, u32)],
    asc: &[u8],
    audio: &[Vec<u8>],
) -> Option<Vec<u8>> {
    let ftyp_size =
        u32::from_be_bytes([video_init[0], video_init[1], video_init[2], video_init[3]]) as usize;
    let ftyp = video_init[..ftyp_size].to_vec();
    let (mvhd_at, mvhd_size) = find_box(video_init, 0, b"mvhd")?;
    let mvhd = video_init[mvhd_at..mvhd_at + mvhd_size].to_vec();

    let (vtrak_at, vtrak_size) = find_box(video_init, 0, b"trak")?;
    let vtrak = &video_init[vtrak_at..vtrak_at + vtrak_size];
    let (vstsd_at, vstsd_size) = find_box(vtrak, 0, b"stsd")?;
    let vstsd = vtrak[vstsd_at..vstsd_at + vstsd_size].to_vec();
    let (vstbl_at, vstbl_size) = find_box(vtrak, 0, b"stbl")?;
    let vsamples: Vec<(Vec<u8>, u32, i32)> =
        video.iter().map(|(d, dur)| (d.clone(), *dur, 0)).collect();
    let vstbl = build_stbl(&vstsd, &vsamples);
    let mut vpayload = Vec::new();
    vpayload.extend_from_slice(&vtrak[8..vstbl_at]);
    vpayload.extend_from_slice(&vstbl);
    vpayload.extend_from_slice(&vtrak[vstbl_at + vstbl_size..]);
    let vtrak_new = bx(b"trak", &vpayload);

    let audio_init = m7s_plugin_hls::fmp4::init_segment_audio(asc, 44_100);
    let (atrak_at, atrak_size) = find_box(&audio_init, 0, b"trak")?;
    let atrak = &audio_init[atrak_at..atrak_at + atrak_size];
    let (astsd_at, astsd_size) = find_box(atrak, 0, b"stsd")?;
    let astsd = atrak[astsd_at..astsd_at + astsd_size].to_vec();
    let (astbl_at, astbl_size) = find_box(atrak, 0, b"stbl")?;
    let asamples: Vec<(Vec<u8>, u32, i32)> = audio.iter().map(|d| (d.clone(), 1024, 0)).collect();
    let astbl = build_stbl(&astsd, &asamples);
    let mut apayload = Vec::new();
    apayload.extend_from_slice(&atrak[8..astbl_at]);
    apayload.extend_from_slice(&astbl);
    apayload.extend_from_slice(&atrak[astbl_at + astbl_size..]);
    let atrak_new = bx(b"trak", &apayload);

    let mut moov_payload = mvhd;
    moov_payload.extend_from_slice(&vtrak_new);
    moov_payload.extend_from_slice(&atrak_new);
    let mut moov = bx(b"moov", &moov_payload);

    let base = (ftyp.len() + moov.len() + 8) as u32;
    let vsizes: Vec<usize> = video.iter().map(|(d, _)| d.len()).collect();
    let asizes: Vec<usize> = audio.iter().map(|d| d.len()).collect();
    patch_stco(&mut moov, 0, base, &vsizes);
    let video_total: u32 = vsizes.iter().map(|n| *n as u32).sum();
    patch_stco(&mut moov, 1, base + video_total, &asizes);

    let total: usize = vsizes.iter().sum::<usize>() + asizes.iter().sum::<usize>();
    let mut mdat = Vec::with_capacity(8 + total);
    mdat.extend_from_slice(&be32((8 + total) as u32));
    mdat.extend_from_slice(b"mdat");
    for (d, _) in video {
        mdat.extend_from_slice(d);
    }
    for d in audio {
        mdat.extend_from_slice(d);
    }
    let mut out = ftyp;
    out.extend_from_slice(&moov);
    out.extend_from_slice(&mdat);
    Some(out)
}

/// Non-fragmented MP4 (ftyp+moov+mdat) for HEVC video.
pub fn pack_mp4_hevc(tags: &[FlvTag]) -> Option<Vec<u8>> {
    let hvcc = hevc_config(tags)?;
    let mut samples = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = hevc_sample_ts(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        samples.push(s);
    }
    if samples.is_empty() {
        return None;
    }
    let init = m7s_plugin_hls::fmp4::init_segment_hevc(&hvcc, 320, 240, 90_000);
    let plain: Vec<(Vec<u8>, u32, i32)> = samples
        .into_iter()
        .map(|s| (s.data, s.duration, s.cts))
        .collect();
    if let Some((asc, frames)) = audio_frames(tags) {
        let vs: Vec<(Vec<u8>, u32)> = plain.iter().map(|(d, dur, _)| (d.clone(), *dur)).collect();
        if let Some(out) = pack_mp4_with_audio(&init, &vs, &asc, &frames) {
            return Some(out);
        }
    }
    mp4_from_init(init, &plain)
}

pub fn pack_mp4_av1(tags: &[FlvTag]) -> Option<Vec<u8>> {
    let av1c = av1_config(tags)?;
    let mut samples = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = av1_sample(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        samples.push(s);
    }
    if samples.is_empty() {
        return None;
    }
    let init = init_segment_av1(&av1c, 320, 240, 90_000);
    let plain: Vec<(Vec<u8>, u32, i32)> = samples
        .into_iter()
        .map(|s| (s.data, s.duration, 0))
        .collect();
    if let Some((asc, frames)) = audio_frames(tags) {
        let vs: Vec<(Vec<u8>, u32)> = plain.iter().map(|(d, dur, _)| (d.clone(), *dur)).collect();
        if let Some(out) = pack_mp4_with_audio(&init, &vs, &asc, &frames) {
            return Some(out);
        }
    }
    mp4_from_init(init, &plain)
}

pub fn pack_mp4_vp9(tags: &[FlvTag]) -> Option<Vec<u8>> {
    let vpcc = vp9_config(tags)?;
    let mut samples = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = vp9_sample(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        samples.push(s);
    }
    if samples.is_empty() {
        return None;
    }
    let init = init_segment_vp9(&vpcc, 320, 240, 90_000);
    let plain: Vec<(Vec<u8>, u32, i32)> = samples
        .into_iter()
        .map(|s| (s.data, s.duration, 0))
        .collect();
    if let Some((asc, frames)) = audio_frames(tags) {
        let vs: Vec<(Vec<u8>, u32)> = plain.iter().map(|(d, dur, _)| (d.clone(), *dur)).collect();
        if let Some(out) = pack_mp4_with_audio(&init, &vs, &asc, &frames) {
            return Some(out);
        }
    }
    mp4_from_init(init, &plain)
}

fn mp4_from_init(init: Vec<u8>, samples: &[(Vec<u8>, u32, i32)]) -> Option<Vec<u8>> {
    let ftyp_size = u32::from_be_bytes([init[0], init[1], init[2], init[3]]) as usize;
    let ftyp = init[..ftyp_size].to_vec();
    let moov = init[ftyp_size..].to_vec();
    let payload = &moov[8..];
    let stbl_pos = payload.windows(4).position(|w| w == b"stbl")?;
    let stbl_start = stbl_pos - 4;
    let stbl_size = u32::from_be_bytes([
        payload[stbl_start],
        payload[stbl_start + 1],
        payload[stbl_start + 2],
        payload[stbl_start + 3],
    ]) as usize;
    let stbl_end = stbl_start + stbl_size;
    let stbl_payload = &payload[stbl_start + 8..stbl_end - 8];
    let stsd_pos = stbl_payload.windows(4).position(|w| w == b"stsd")?;
    let stsd_start = stsd_pos - 4;
    let stsd_size = u32::from_be_bytes([
        stbl_payload[stsd_start],
        stbl_payload[stsd_start + 1],
        stbl_payload[stsd_start + 2],
        stbl_payload[stsd_start + 3],
    ]) as usize;
    let stsd = &stbl_payload[stsd_start..stsd_start + stsd_size];

    let mut stts_entries = Vec::new();
    let mut last = None;
    let mut count = 0u32;
    for s in samples {
        if last == Some(s.1) {
            count += 1;
        } else {
            if let Some(d) = last {
                stts_entries.push((count, d));
            }
            last = Some(s.1);
            count = 1;
        }
    }
    if let Some(d) = last {
        stts_entries.push((count, d));
    }
    let mut stts = Vec::new();
    stts.extend_from_slice(&be32(stts_entries.len() as u32));
    for (c, d) in &stts_entries {
        stts.extend_from_slice(&be32(*c));
        stts.extend_from_slice(&be32(*d));
    }
    let mut ctts = Vec::new();
    ctts.extend_from_slice(&be32(samples.len() as u32));
    for s in samples {
        ctts.extend_from_slice(&be32(s.2.max(0) as u32));
    }
    let mut stsc = Vec::new();
    stsc.extend_from_slice(&be32(1));
    stsc.extend_from_slice(&be32(1));
    stsc.extend_from_slice(&be32(samples.len() as u32));
    stsc.extend_from_slice(&be32(1));
    let mut stsz = Vec::new();
    stsz.extend_from_slice(&be32(0));
    stsz.extend_from_slice(&be32(samples.len() as u32));
    for s in samples {
        stsz.extend_from_slice(&be32(s.0.len() as u32));
    }
    let mut stco = Vec::new();
    stco.extend_from_slice(&be32(1));
    stco.extend_from_slice(&be32(0));

    let mut stbl_content = stsd.to_vec();
    stbl_content.extend_from_slice(&full(b"stts", 0, 0, &stts));
    stbl_content.extend_from_slice(&full(b"ctts", 0, 0, &ctts));
    stbl_content.extend_from_slice(&full(b"stsc", 0, 0, &stsc));
    stbl_content.extend_from_slice(&full(b"stsz", 0, 0, &stsz));
    stbl_content.extend_from_slice(&full(b"stco", 0, 0, &stco));
    let stbl = bx(b"stbl", &stbl_content);

    let mut new_payload = payload[..stbl_start].to_vec();
    new_payload.extend_from_slice(&stbl);
    new_payload.extend_from_slice(&payload[stbl_end..]);
    let mut new_moov = Vec::with_capacity(8 + new_payload.len());
    new_moov.extend_from_slice(&be32((8 + new_payload.len()) as u32));
    new_moov.extend_from_slice(b"moov");
    new_moov.extend_from_slice(&new_payload);

    let mdat_data_offset = (ftyp.len() + new_moov.len() + 8) as u32;
    if let Some(pos) = new_moov
        .windows(4)
        .position(|w| w == b"stco")
        .map(|p| p + 12)
    {
        new_moov[pos..pos + 4].copy_from_slice(&mdat_data_offset.to_be_bytes());
    }

    let mut mdat = Vec::new();
    mdat.extend_from_slice(&be32(
        (8 + samples.iter().map(|s| s.0.len()).sum::<usize>()) as u32,
    ));
    mdat.extend_from_slice(b"mdat");
    for s in samples {
        mdat.extend_from_slice(&s.0);
    }
    let mut out = ftyp;
    out.extend_from_slice(&new_moov);
    out.extend_from_slice(&mdat);
    Some(out)
}
fn vp9_config(tags: &[FlvTag]) -> Option<Vec<u8>> {
    tags.iter().find_map(|t| {
        if t.tag_type != 9 || t.data.len() < 10 || t.data[0] & 0x80 == 0 || t.data[0] & 1 != 0 {
            return None;
        }
        if &t.data[1..5] != b"vp09" {
            return None;
        }
        Some(t.data[5..].to_vec())
    })
}

fn vp9_sample(tag: &FlvTag) -> Option<Sample> {
    if tag.tag_type != 9 || tag.data.len() < 8 || tag.data[0] & 0x80 == 0 || tag.data[0] & 1 == 0 {
        return None;
    }
    if &tag.data[1..5] != b"vp09" {
        return None;
    }
    Some(Sample {
        data: tag.data[5..].to_vec(),
        duration: 0,
        key: true,
    })
}

pub fn pack_all_vp9(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<Segment>)> {
    let vpcc = vp9_config(tags)?;
    let mut samples = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = vp9_sample(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        samples.push(s);
    }
    if samples.is_empty() {
        return None;
    }
    let init = init_segment_vp9(&vpcc, 320, 240, 90_000);
    let mut segs = Vec::new();
    let mut cur: Vec<Sample> = Vec::new();
    let mut base = 0u64;
    let mut seq = 1u32;
    for s in samples {
        if cur.len() >= 50 {
            let total: u32 = cur.iter().map(|x| x.duration).sum();
            let data = media_segment(seq, base, &cur, 90_000);
            segs.push(seg_part(data, total as f64 / 90_000.0));
            base += total as u64;
            seq += 1;
            cur.clear();
        }
        cur.push(s);
    }
    if !cur.is_empty() {
        let total: u32 = cur.iter().map(|x| x.duration).sum();
        let data = media_segment(seq, base, &cur, 90_000);
        segs.push(seg_part(data, total as f64 / 90_000.0));
    }
    Some((init, segs))
}
fn seg_part(data: Vec<u8>, duration: f64) -> Segment {
    Segment {
        parts: vec![Part {
            data: data.clone(),
            duration,
        }],
        data,
        duration,
    }
}
fn av1_config(tags: &[FlvTag]) -> Option<Vec<u8>> {
    tags.iter().find_map(|t| {
        if t.tag_type != 9 || t.data.len() < 10 || t.data[0] & 0x80 == 0 || t.data[0] & 1 != 0 {
            return None;
        }
        if &t.data[1..5] != b"av01" {
            return None;
        }
        let cfg = &t.data[5..];
        (cfg.len() >= 4 && cfg[0] & 0x80 != 0).then(|| cfg.to_vec())
    })
}

fn av1_sample(tag: &FlvTag) -> Option<Sample> {
    if tag.tag_type != 9 || tag.data.len() < 8 || tag.data[0] & 0x80 == 0 || tag.data[0] & 1 == 0 {
        return None;
    }
    if &tag.data[1..5] != b"av01" {
        return None;
    }
    Some(Sample {
        data: tag.data[5..].to_vec(),
        duration: 0,
        key: true,
    })
}

pub fn pack_all_av1(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<Segment>)> {
    let av1c = av1_config(tags)?;
    let mut samples = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = av1_sample(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        samples.push(s);
    }
    if samples.is_empty() {
        return None;
    }
    let init = init_segment_av1(&av1c, 320, 240, 90_000);
    let mut segs = Vec::new();
    let mut cur: Vec<Sample> = Vec::new();
    let mut base = 0u64;
    let mut seq = 1u32;
    for s in samples {
        if cur.len() >= 50 {
            let total: u32 = cur.iter().map(|x| x.duration).sum();
            let data = media_segment(seq, base, &cur, 90_000);
            segs.push(seg_part(data, total as f64 / 90_000.0));
            base += total as u64;
            seq += 1;
            cur.clear();
        }
        cur.push(s);
    }
    if !cur.is_empty() {
        let total: u32 = cur.iter().map(|x| x.duration).sum();
        let data = media_segment(seq, base, &cur, 90_000);
        segs.push(seg_part(data, total as f64 / 90_000.0));
    }
    Some((init, segs))
}
pub fn pack_all_hevc(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<Segment>)> {
    let hvcc = hevc_config(tags)?;
    let mut samples = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = hevc_sample_ts(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        samples.push(s);
    }
    if samples.is_empty() {
        return None;
    }
    let init = m7s_plugin_hls::fmp4::init_segment_hevc(&hvcc, 320, 240, 90_000);
    let total: u32 = samples.iter().map(|s| s.duration).sum();
    let data = media_segment_hevc(1, 0, &samples);
    Some((init, vec![seg_part(data, total as f64 / 90_000.0)]))
}
pub fn pack_all(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<Segment>)> {
    if vp9_config(tags).is_some() {
        return pack_all_vp9(tags);
    }
    if av1_config(tags).is_some() {
        return pack_all_av1(tags);
    }
    if hevc_config(tags).is_some() {
        return pack_all_hevc(tags);
    }
    let config = tags
        .iter()
        .find(|t| t.tag_type == 9 && t.data.len() > 5 && t.data[1] == 0)?;
    let (sps, pps) = avc_config(&config.data)?;
    let mut samples = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        if tag.tag_type != 9 || tag.data.len() <= 5 || tag.data[1] != 1 {
            continue;
        }
        if tag.data[0] >> 4 != 1 {
            continue;
        }
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        let duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        samples.push(Sample {
            data: tag.data[5..].to_vec(),
            duration,
            key: tag.data[0] >> 4 == 1,
        });
    }
    if samples.is_empty() {
        return None;
    }
    let init = init_segment(&sps, &pps, 320, 240, 90_000);
    let mut segs = Vec::new();
    let mut cur: Vec<Sample> = Vec::new();
    let mut base = 0u64;
    let mut seq = 1u32;
    for s in samples {
        if s.key && !cur.is_empty() {
            let total: u32 = cur.iter().map(|x| x.duration).sum();
            segs.push(build_segment(seq, base, &cur));
            base += total as u64;
            seq += 1;
            cur.clear();
        }
        cur.push(s);
    }
    if !cur.is_empty() {
        segs.push(build_segment(seq, base, &cur));
    }
    if segs.is_empty() {
        return None;
    }
    Some((init, segs))
}

/// Returns (init, first media segment, EXTINF seconds).
pub fn pack(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<u8>, f64)> {
    let (init, segs) = pack_all(tags)?;
    let first = segs.into_iter().next()?;
    Some((init, first.data, first.duration))
}

pub fn playlist(segs: &[Segment]) -> String {
    let mut out = String::from(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXT-X-PART-INF:PART-TARGET=0.5\n#EXT-X-SERVER-CONTROL:CAN-BLOCK-RELOAD=YES,PART-HOLD-BACK=1.0\n",
    );
    for (i, s) in segs.iter().enumerate() {
        for (j, part) in s.parts.iter().enumerate() {
            out.push_str(&format!(
                "#EXT-X-PART:DURATION={:.3},URI=\"part-{i}-{j}.m4s\"\n",
                part.duration
            ));
        }
        out.push_str(&format!("#EXTINF:{:.3},\nseg-{i}.m4s\n", s.duration));
    }
    out.push_str(&format!(
        "#EXT-X-PRELOAD-HINT:TYPE=PART,URI=\"part-{}-0.m4s\"\n",
        segs.len()
    ));
    out
}

pub fn pack_av(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<u8>, f64)> {
    let vcfg = tags
        .iter()
        .find(|t| t.tag_type == 9 && t.data.len() > 5 && t.data[1] == 0)?;
    let (sps, pps) = avc_config(&vcfg.data)?;
    let acfg = tags
        .iter()
        .find(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 0)?;
    let asc = acfg.data[2..].to_vec();
    let mut vs = Vec::new();
    let mut started = false;
    for (i, tag) in tags.iter().enumerate() {
        if tag.tag_type != 9 || tag.data.len() <= 5 || tag.data[1] != 1 {
            continue;
        }
        if !started {
            if tag.data[0] >> 4 != 1 {
                continue;
            }
            started = true;
        }
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        vs.push(Sample {
            data: tag.data[5..].to_vec(),
            duration: next.saturating_sub(tag.timestamp).max(1) * 90,
            key: tag.data[0] >> 4 == 1,
        });
    }
    let mut aus = Vec::new();
    for tag in tags {
        if tag.tag_type == 8 && tag.data.len() > 2 && tag.data[1] == 1 {
            aus.push(Sample {
                data: tag.data[2..].to_vec(),
                duration: 1024,
                key: true,
            });
        }
    }
    if vs.is_empty() || aus.is_empty() {
        return None;
    }
    let init = m7s_plugin_hls::fmp4::init_segment_av(&sps, &pps, 320, 240, &asc);
    let seg = m7s_plugin_hls::fmp4::media_segment_av(1, 0, &vs, 0, &aus);
    let total: u32 = vs.iter().map(|s| s.duration).sum();
    Some((init, seg, total as f64 / 90_000.0))
}
pub type AvSegment = (Vec<u8>, f64);

/// Enhanced-RTMP HEVC decoder configuration (hvcC payload), if present.
fn hevc_config(tags: &[FlvTag]) -> Option<Vec<u8>> {
    tags.iter().find_map(|t| {
        if t.tag_type != 9 || t.data.len() < 24 || t.data[0] & 0x80 == 0 {
            return None;
        }
        if &t.data[1..5] != b"hvc1" && &t.data[1..5] != b"hev1" {
            return None;
        }
        if t.data[5] == 1 && t.data[6] == 1 {
            Some(t.data[5..].to_vec())
        } else {
            None
        }
    })
}

fn hevc_sample(tag: &FlvTag) -> Option<Sample> {
    if tag.tag_type != 9 || tag.data.len() < 13 || tag.data[0] & 0x80 == 0 {
        return None;
    }
    if &tag.data[1..5] != b"hvc1" && &tag.data[1..5] != b"hev1" {
        return None;
    }
    if tag.data[0] & 1 == 0 || (tag.data[5] == 1 && tag.data[6] == 1) {
        return None;
    }
    let len_at = |off: usize| -> Option<u32> {
        let b = tag.data.get(off..off + 4)?;
        let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
        (n > 0 && n <= tag.data.len().saturating_sub(off + 4)).then_some(n as u32)
    };
    // CodedFramesX has no composition-time field; plain CodedFrames has 3 bytes.
    let off = if len_at(5).is_some() { 5 } else { 8 };
    let nal_type = tag.data.get(off + 4).map(|b| b >> 1)?;
    Some(Sample {
        data: tag.data[off..].to_vec(),
        duration: 0,
        key: (16..=21).contains(&nal_type),
    })
}

fn pack_av_groups(
    tags: &[FlvTag],
    vs: Vec<(u32, Sample)>,
    init: Vec<u8>,
) -> Option<(Vec<u8>, Vec<AvSegment>)> {
    let aus: Vec<(u32, Sample)> = tags
        .iter()
        .filter(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 1)
        .map(|t| {
            (
                t.timestamp,
                Sample {
                    data: t.data[2..].to_vec(),
                    duration: 1024,
                    key: true,
                },
            )
        })
        .collect();
    if vs.is_empty() || aus.is_empty() {
        return None;
    }
    let mut groups: Vec<Vec<Sample>> = Vec::new();
    let mut starts: Vec<u32> = Vec::new();
    let mut cur = Vec::new();
    let mut cur_start = 0u32;
    for (ts, s) in &vs {
        if s.key && !cur.is_empty() {
            groups.push(std::mem::take(&mut cur));
            starts.push(cur_start);
            cur_start = *ts;
        } else if cur.is_empty() {
            cur_start = *ts;
        }
        cur.push(Sample {
            data: s.data.clone(),
            duration: s.duration,
            key: s.key,
        });
    }
    if !cur.is_empty() {
        groups.push(cur);
        starts.push(cur_start);
    }
    let mut segs = Vec::new();
    let mut total_v = 0u64;
    let mut total_a = 0u64;
    for (i, g) in groups.iter().enumerate() {
        let start = starts[i];
        let end = starts.get(i + 1).copied().unwrap_or(u32::MAX);
        let ag: Vec<Sample> = aus
            .iter()
            .filter(|(ts, _)| *ts >= start && *ts < end)
            .map(|(_, s)| Sample {
                data: s.data.clone(),
                duration: s.duration,
                key: true,
            })
            .collect();
        let vdur: u32 = g.iter().map(|s| s.duration).sum();
        segs.push((
            m7s_plugin_hls::fmp4::media_segment_av(i as u32 + 1, total_v, g, total_a, &ag),
            vdur as f64 / 90_000.0,
        ));
        total_v += vdur as u64;
        total_a += ag.iter().map(|s| s.duration as u64).sum::<u64>();
    }
    Some((init, segs))
}

fn pack_av_all_hevc(tags: &[FlvTag], hvcc: &[u8]) -> Option<(Vec<u8>, Vec<AvSegment>)> {
    let mut vs: Vec<(u32, Sample)> = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = hevc_sample(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        vs.push((tag.timestamp, s));
    }
    let asc = tags
        .iter()
        .find(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 0)?
        .data[2..]
        .to_vec();
    let init = init_segment_av_hevc(hvcc, 320, 240, &asc);
    pack_av_groups(tags, vs, init)
}

fn pack_av_all_vp9(tags: &[FlvTag], vpcc: &[u8]) -> Option<(Vec<u8>, Vec<AvSegment>)> {
    let mut vs: Vec<(u32, Sample)> = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = vp9_sample(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        vs.push((tag.timestamp, s));
    }
    let asc = tags
        .iter()
        .find(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 0)?
        .data[2..]
        .to_vec();
    let init = init_segment_av_vp9(vpcc, 320, 240, &asc);
    pack_av_groups(tags, vs, init)
}

fn pack_av_all_av1(tags: &[FlvTag], av1c: &[u8]) -> Option<(Vec<u8>, Vec<AvSegment>)> {
    let mut vs: Vec<(u32, Sample)> = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(mut s) = av1_sample(tag) else {
            continue;
        };
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        s.duration = next.saturating_sub(tag.timestamp).max(1) * 90;
        vs.push((tag.timestamp, s));
    }
    let asc = tags
        .iter()
        .find(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 0)?
        .data[2..]
        .to_vec();
    let init = init_segment_av_av1(av1c, 320, 240, &asc);
    pack_av_groups(tags, vs, init)
}

pub fn pack_av_all(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<AvSegment>)> {
    if let Some(vpcc) = vp9_config(tags) {
        if let Some(v) = pack_av_all_vp9(tags, &vpcc) {
            return Some(v);
        }
        let (init, segs) = pack_all_vp9(tags)?;
        let segs = segs.into_iter().map(|s| (s.data, s.duration)).collect();
        return Some((init, segs));
    }
    if let Some(av1c) = av1_config(tags) {
        if let Some(v) = pack_av_all_av1(tags, &av1c) {
            return Some(v);
        }
        let (init, segs) = pack_all_av1(tags)?;
        let segs = segs.into_iter().map(|s| (s.data, s.duration)).collect();
        return Some((init, segs));
    }
    if let Some(hvcc) = hevc_config(tags) {
        if let Some(v) = pack_av_all_hevc(tags, &hvcc) {
            return Some(v);
        }
        let (init, segs) = pack_all_hevc(tags)?;
        let segs = segs.into_iter().map(|s| (s.data, s.duration)).collect();
        return Some((init, segs));
    }
    let vcfg = tags
        .iter()
        .find(|t| t.tag_type == 9 && t.data.len() > 5 && t.data[1] == 0)?;
    let (sps, pps) = avc_config(&vcfg.data)?;
    let acfg = tags
        .iter()
        .find(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 0)?;
    let asc = acfg.data[2..].to_vec();

    let mut vs: Vec<(u32, Sample)> = Vec::new();
    let mut started = false;
    for (i, tag) in tags.iter().enumerate() {
        if tag.tag_type != 9 || tag.data.len() <= 5 || tag.data[1] != 1 {
            continue;
        }
        if !started {
            if tag.data[0] >> 4 != 1 {
                continue;
            }
            started = true;
        }
        let next = tags
            .get(i + 1)
            .filter(|t| t.tag_type == 9)
            .map(|t| t.timestamp)
            .unwrap_or(tag.timestamp + 40);
        vs.push((
            tag.timestamp,
            Sample {
                data: tag.data[5..].to_vec(),
                duration: next.saturating_sub(tag.timestamp).max(1) * 90,
                key: tag.data[0] >> 4 == 1,
            },
        ));
    }
    let aus: Vec<(u32, Sample)> = tags
        .iter()
        .filter(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 1)
        .map(|t| {
            (
                t.timestamp,
                Sample {
                    data: t.data[2..].to_vec(),
                    duration: 1024,
                    key: true,
                },
            )
        })
        .collect();
    if vs.is_empty() || aus.is_empty() {
        return None;
    }

    let init = m7s_plugin_hls::fmp4::init_segment_av(&sps, &pps, 320, 240, &asc);
    let mut groups: Vec<Vec<Sample>> = Vec::new();
    let mut starts: Vec<u32> = Vec::new();
    let mut cur = Vec::new();
    let mut cur_start = 0u32;
    for (ts, s) in &vs {
        if s.key && !cur.is_empty() {
            groups.push(std::mem::take(&mut cur));
            starts.push(cur_start);
            cur_start = *ts;
        } else if cur.is_empty() {
            cur_start = *ts;
        }
        cur.push(Sample {
            data: s.data.clone(),
            duration: s.duration,
            key: s.key,
        });
    }
    if !cur.is_empty() {
        groups.push(cur);
        starts.push(cur_start);
    }

    let mut segs = Vec::new();
    let mut total_v = 0u64;
    let mut total_a = 0u64;
    for (i, g) in groups.iter().enumerate() {
        let start = starts[i];
        let end = starts.get(i + 1).copied().unwrap_or(u32::MAX);
        let ag: Vec<Sample> = aus
            .iter()
            .filter(|(ts, _)| *ts >= start && *ts < end)
            .map(|(_, s)| Sample {
                data: s.data.clone(),
                duration: s.duration,
                key: true,
            })
            .collect();
        let vdur: u32 = g.iter().map(|s| s.duration).sum();
        segs.push((
            m7s_plugin_hls::fmp4::media_segment_av(i as u32 + 1, total_v, g, total_a, &ag),
            vdur as f64 / 90_000.0,
        ));
        total_v += vdur as u64;
        total_a += ag.iter().map(|s| s.duration as u64).sum::<u64>();
    }
    Some((init, segs))
}

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub struct Packed {
    pub init: Vec<u8>,
    pub segments: Vec<Segment>,
}

type CacheMap = HashMap<String, (u64, Arc<Packed>)>;

static CACHE: OnceLock<Mutex<CacheMap>> = OnceLock::new();

fn cache() -> &'static Mutex<CacheMap> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn stamp(tags: &[FlvTag]) -> u64 {
    let last = tags.last().map(|t| t.timestamp as u64).unwrap_or(0);
    let last_len = tags.last().map(|t| t.data.len() as u64).unwrap_or(0);
    ((tags.len() as u64) << 32) ^ (last << 8) ^ last_len
}

/// Cached `pack_all` keyed by stream and a cheap cache stamp.
pub fn pack_cached(key: &str, tags: &[FlvTag]) -> Option<Arc<Packed>> {
    let s = stamp(tags);
    if let Some((old, p)) = cache().lock().ok()?.get(key) {
        if *old == s {
            return Some(p.clone());
        }
    }
    let (init, segments) = pack_all(tags)?;
    let p = Arc::new(Packed { init, segments });
    cache().lock().ok()?.insert(key.to_string(), (s, p.clone()));
    Some(p)
}
pub fn pack_audio_all(tags: &[FlvTag]) -> Option<(Vec<u8>, Vec<AvSegment>)> {
    let acfg = tags
        .iter()
        .find(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 0)?;
    let asc = acfg.data[2..].to_vec();
    let samples: Vec<m7s_plugin_hls::fmp4::Sample> = tags
        .iter()
        .filter(|t| t.tag_type == 8 && t.data.len() > 2 && t.data[1] == 1)
        .map(|t| m7s_plugin_hls::fmp4::Sample {
            data: t.data[2..].to_vec(),
            duration: 1024,
            key: true,
        })
        .collect();
    if samples.is_empty() {
        return None;
    }
    let init = m7s_plugin_hls::fmp4::init_segment_audio(&asc, 44_100);
    let dur = samples.len() as f64 * 1024.0 / 44_100.0;
    let seg = m7s_plugin_hls::fmp4::media_segment_audio(1, 0, &samples);
    Some((init, vec![(seg, dur)]))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn tags() -> Vec<FlvTag> {
        let cfg = vec![
            0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e, 1, 0, 4,
            0x68, 1, 2, 3,
        ];
        vec![
            FlvTag::new(9, 0, cfg),
            FlvTag::new(9, 0, vec![0x17, 1, 0, 0, 0, 0, 0, 0, 0x65, 1, 2, 3]),
            FlvTag::new(9, 40, vec![0x27, 1, 0, 0, 0, 0, 0, 0, 0x41, 4, 5, 6]),
        ]
    }

    #[test]
    fn packs_synthetic_gop() {
        let (init, seg, _) = pack(&tags()).expect("pack");
        assert!(init.windows(4).any(|w| w == b"moov"));
        assert!(seg.windows(4).any(|w| w == b"moof"));
    }

    #[test]
    fn splits_gops() {
        let mut t = tags();
        t.push(FlvTag::new(
            9,
            80,
            vec![0x17, 1, 0, 0, 0, 0, 0, 0, 0x65, 7, 8],
        ));
        let (_, segs) = pack_all(&t).expect("segs");
        assert_eq!(segs.len(), 2);
        let p = playlist(&segs);
        assert!(p.contains("seg-1.m4s"));
        assert!(p.contains("#EXT-X-PART:"), "{p}");
        assert!(p.contains("#EXT-X-PART-INF"));
        assert!(p.contains("#EXT-X-PRELOAD-HINT:TYPE=PART"));
    }
    #[test]
    fn av_all_has_segments() {
        let cfg = vec![
            0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e, 1, 0, 4,
            0x68, 1, 2, 3,
        ];
        let acfg = vec![0xaf, 0, 0x12, 0x10];
        let tags = vec![
            FlvTag::new(9, 0, cfg),
            FlvTag::new(8, 0, acfg),
            FlvTag::new(9, 0, vec![0x17, 1, 0, 0, 0, 0, 0, 0, 0x65, 1, 2]),
            FlvTag::new(8, 0, vec![0xaf, 1, 0x21, 0x10, 0x20]),
        ];
        let (init, segs) = pack_av_all(&tags).expect("av");
        assert!(init.windows(4).any(|w| w == b"mp4a"));
        assert_eq!(segs.len(), 1);
    }

    #[test]
    fn hevc_mp4_box_output() {
        let hvcc = vec![
            1, 1, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 0x1e, 0, 0, 0, 0, 0, 0, 0, 0, 0x0f, 1, 0x20,
            0, 1, 0, 2, 0x40, 1,
        ];
        let mut cfg = vec![0x90, b'h', b'v', b'c', b'1'];
        cfg.extend_from_slice(&hvcc);
        let sample = vec![
            0x91, b'h', b'v', b'c', b'1', 0, 0, 0, 0, 0, 0, 2, 0x28, 0x01,
        ];
        let tags = vec![FlvTag::new(9, 0, cfg), FlvTag::new(9, 40, sample)];
        let mp4 = pack_mp4_hevc(&tags).expect("mp4");
        assert_eq!(&mp4[4..8], b"ftyp");
        assert!(mp4.windows(4).any(|w| w == b"moov"));
        assert!(mp4.windows(4).any(|w| w == b"stco"));
        assert!(mp4.windows(4).any(|w| w == b"mdat"));
    }

    #[test]
    fn vp9_pack_boxes() {
        let cfg = vec![0x90, b'v', b'p', b'0', b'9', 1, 0, 0, 0, 1, 0x0a, 0x87, 2];
        let sample = vec![0x91, b'v', b'p', b'0', b'9', 0xa2, 0x49, 0x83, 0x42];
        let tags = vec![FlvTag::new(9, 0, cfg), FlvTag::new(9, 40, sample)];
        let (init, segs) = pack_all_vp9(&tags).expect("vp9");
        assert!(init.windows(4).any(|w| w == b"vp09"));
        assert!(init.windows(4).any(|w| w == b"vpcC"));
        assert!(!segs.is_empty());
    }

    #[test]
    fn av1_pack_boxes() {
        let cfg = vec![0x90, b'a', b'v', b'0', b'1', 0x81, 0x20, 0, 0, 0x0a, 0x0d];
        let sample = vec![0x91, b'a', b'v', b'0', b'1', 0x12, 0x00, 0x0a, 0x0d, 0x20];
        let tags = vec![FlvTag::new(9, 0, cfg), FlvTag::new(9, 40, sample)];
        let (init, segs) = pack_all_av1(&tags).expect("av1");
        assert!(init.windows(4).any(|w| w == b"av01"));
        assert!(init.windows(4).any(|w| w == b"av1C"));
        assert!(!segs.is_empty());
    }

    #[test]
    fn hevc_pack_boxes() {
        let hvcc = vec![
            1, 1, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 0x1e, 0, 0, 0, 0, 0, 0, 0, 0, 0x0f, 4, 0,
        ];
        let mut cfg = vec![0x90, b'h', b'v', b'c', b'1'];
        cfg.extend_from_slice(&hvcc);
        let mut sample = vec![
            0x91, b'h', b'v', b'c', b'1', 0, 0, 0, 0, 0, 0, 2, 0x28, 0x01,
        ];
        sample.extend_from_slice(&[0; 0]);
        let tags = vec![FlvTag::new(9, 0, cfg), FlvTag::new(9, 40, sample)];
        let (init, segs) = pack_all_hevc(&tags).expect("hevc");
        assert!(init.windows(4).any(|w| w == b"hvc1"));
        assert!(init.windows(4).any(|w| w == b"hvcC"));
        assert!(!segs.is_empty());
    }
}
