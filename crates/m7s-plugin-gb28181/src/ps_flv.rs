//! Convert a downloaded MPEG-PS recording to FLV for convenient playback.

use std::io::Write;
use std::path::Path;

use anyhow::{Result, anyhow};

use crate::{PsDemuxer, adts_frame, annexb_nalus};

fn tag(out: &mut Vec<u8>, kind: u8, timestamp: u32, data: &[u8]) {
    out.push(kind);
    let len = data.len() as u32;
    out.extend_from_slice(&len.to_be_bytes()[1..]);
    out.extend_from_slice(&timestamp.to_be_bytes()[1..]);
    out.push((timestamp >> 24) as u8);
    out.extend_from_slice(&[0, 0, 0]);
    out.extend_from_slice(data);
    out.extend_from_slice(&(data.len() as u32 + 11).to_be_bytes());
}

fn avc_config(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let mut out = vec![
        0x17,
        0x00,
        0x00,
        0x00,
        0x00,
        1,
        sps.get(1).copied().unwrap_or(0x42),
        sps.get(2).copied().unwrap_or(0),
        sps.get(3).copied().unwrap_or(0x1f),
        0xff,
        0xe1,
    ];
    out.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    out.extend_from_slice(sps);
    out.push(1);
    out.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    out.extend_from_slice(pps);
    out
}

/// Parse Annex-B PES payload into AVCC with 4-byte NAL length prefixes.
fn avcc_payload(nalus: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for nalu in nalus {
        if nalu.is_empty() {
            continue;
        }
        let kind = nalu[0] & 0x1f;
        if kind == 7 || kind == 8 || kind == 9 {
            continue;
        }
        out.extend_from_slice(&(nalu.len() as u32).to_be_bytes());
        out.extend_from_slice(nalu);
    }
    out
}

pub type FlvTagParts = (u8, u32, Vec<u8>);

/// Demux PS into FLV-shaped tags `(kind, timestamp_ms, payload)`.
pub fn ps_tags(data: &[u8]) -> Result<(Vec<FlvTagParts>, u32, u32)> {
    let mut demux = PsDemuxer::default();
    demux.push(data);
    let mut tags = Vec::new();
    let mut sps: Option<Vec<u8>> = None;
    let mut pps: Option<Vec<u8>> = None;
    let mut audio_asc: Option<Vec<u8>> = None;
    let mut video_config = false;
    let mut videos = 0u32;
    let mut audios = 0u32;
    while let Some((code, pes, pts, dts)) = demux.next_pes() {
        let ts = dts.or(pts).unwrap_or(0) / 90;
        if (0xc0..=0xcf).contains(&code) {
            let Some((raw, asc)) = adts_frame(&pes) else {
                continue;
            };
            if audio_asc.as_deref() != Some(asc.as_slice()) {
                let mut cfg = vec![0xaf, 0x00];
                cfg.extend_from_slice(&asc);
                tags.push((8, ts, cfg));
                audio_asc = Some(asc);
            }
            let mut payload = vec![0xaf, 0x01];
            payload.extend_from_slice(&raw);
            tags.push((8, ts, payload));
            audios += 1;
            continue;
        }
        if !(0xe0..=0xef).contains(&code) {
            continue;
        }
        let nalus = annexb_nalus(&pes);
        for nalu in &nalus {
            if nalu.is_empty() {
                continue;
            }
            match nalu[0] & 0x1f {
                7 => sps = Some(nalu.to_vec()),
                8 => pps = Some(nalu.to_vec()),
                _ => {}
            }
        }
        let (Some(sps), Some(pps)) = (sps.as_ref(), pps.as_ref()) else {
            continue;
        };
        if !video_config {
            tags.push((9, ts, avc_config(sps, pps)));
            video_config = true;
        }
        let avcc = avcc_payload(&nalus);
        if avcc.is_empty() {
            continue;
        }
        let key = nalus.iter().any(|n| !n.is_empty() && n[0] & 0x1f == 5);
        let mut payload = vec![if key { 0x17 } else { 0x27 }, 0x01, 0, 0, 0];
        payload.extend_from_slice(&avcc);
        tags.push((9, ts, payload));
        videos += 1;
    }
    if videos == 0 {
        return Err(anyhow!("no video PES found"));
    }
    Ok((tags, videos, audios))
}

pub fn convert_ps_to_flv(input: &Path, output: &Path) -> Result<(u64, u32, u32)> {
    let data = std::fs::read(input)?;
    let (tags, videos, audios) = ps_tags(&data)?;
    let mut flv = Vec::new();
    flv.extend_from_slice(b"FLV\x01\x05\x00\x00\x00\x09");
    for (kind, timestamp, payload) in tags {
        tag(&mut flv, kind, timestamp, &payload);
    }
    let mut file = std::fs::File::create(output)?;
    file.write_all(&flv)?;
    file.flush()?;
    Ok((flv.len() as u64, videos, audios))
}

/// Convert PS to a single TS file using the HLS segmenter's TS muxer.
pub fn convert_ps_to_ts(input: &Path, output: &Path) -> Result<(u64, u32, u32)> {
    let data = std::fs::read(input)?;
    let (tags, videos, audios) = ps_tags(&data)?;
    let mut segmenter = m7s_plugin_hls::Segmenter::new(1);
    let mut out = Vec::new();
    for (kind, timestamp, payload) in tags {
        segmenter.push(
            &m7s_sdk::Tag {
                tag_type: kind,
                timestamp,
                data: payload,
            },
            &mut out,
        );
    }
    segmenter.flush(&mut out);
    let mut ts = Vec::new();
    for segment in out {
        ts.extend_from_slice(&segment.data);
    }
    if ts.is_empty() {
        return Err(anyhow!("no TS output"));
    }
    let mut file = std::fs::File::create(output)?;
    file.write_all(&ts)?;
    file.flush()?;
    Ok((ts.len() as u64, videos, audios))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_synthetic_ps_with_h264() {
        let sps = [0x67, 0x42, 0x00, 0x1e, 0xaa, 0xbb];
        let pps = [0x68, 0xce, 0x3c, 0x80];
        let idr = [0x65, 1, 2, 3, 4];
        let mut video = vec![0, 0, 1];
        video.extend_from_slice(&sps);
        video.extend_from_slice(&[0, 0, 1]);
        video.extend_from_slice(&pps);
        video.extend_from_slice(&[0, 0, 1]);
        video.extend_from_slice(&idr);
        let muxer = crate::ps::PsMuxer::default();
        let ps = muxer.pack(9000, &video, None, None);
        let dir = std::env::temp_dir();
        let input = dir.join(format!("gb_ps_{}.ps", std::process::id()));
        let output = dir.join(format!("gb_flv_{}.flv", std::process::id()));
        std::fs::write(&input, &ps).unwrap();
        let (bytes, videos, _) = convert_ps_to_flv(&input, &output).unwrap();
        assert!(bytes > 9);
        assert_eq!(videos, 1);
        let flv = std::fs::read(&output).unwrap();
        assert_eq!(&flv[..3], b"FLV");
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }

    #[test]
    fn converts_synthetic_ps_to_ts() {
        let sps = [0x67, 0x42, 0x00, 0x1e, 0xaa, 0xbb];
        let pps = [0x68, 0xce, 0x3c, 0x80];
        let idr = [0x65, 1, 2, 3, 4];
        let mut video = vec![0, 0, 1];
        video.extend_from_slice(&sps);
        video.extend_from_slice(&[0, 0, 1]);
        video.extend_from_slice(&pps);
        video.extend_from_slice(&[0, 0, 1]);
        video.extend_from_slice(&idr);
        let ps = crate::ps::PsMuxer::default().pack(9000, &video, None, None);
        let dir = std::env::temp_dir();
        let input = dir.join(format!("gb_ts_{}.ps", std::process::id()));
        let output = dir.join(format!("gb_ts_{}.ts", std::process::id()));
        std::fs::write(&input, &ps).unwrap();
        let (bytes, videos, _) = convert_ps_to_ts(&input, &output).unwrap();
        assert!(bytes > 188);
        assert_eq!(videos, 1);
        let ts = std::fs::read(&output).unwrap();
        assert_eq!(ts[0], 0x47);
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
    }
}
