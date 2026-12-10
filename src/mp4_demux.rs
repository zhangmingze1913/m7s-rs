//! Minimal fragmented-MP4 demux (video track) for native recordings.
//!
//! Converts the fMP4 produced by `fmp4::pack_av_all` back into FLV tags so the
//! MP4 admin APIs can remux recordings without FFmpeg. Audio is currently
//! skipped.

use std::path::PathBuf;

#[derive(Clone, Debug)]
struct Track {
    id: u32,
    timescale: u32,
    avcc: Vec<u8>,
}

#[derive(Clone, Debug)]
struct AudioTrack {
    id: u32,
    timescale: u32,
    asc: Vec<u8>,
}

struct Sample {
    ts_ms: u64,
    key: bool,
    data: Vec<u8>,
}

fn boxes(mut data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    while data.len() >= 8 {
        let size = u32::from_be_bytes(data[0..4].try_into().unwrap()) as usize;
        let typ: [u8; 4] = data[4..8].try_into().unwrap();
        if size < 8 || size > data.len() {
            break;
        }
        out.push((typ, &data[8..size]));
        data = &data[size..];
    }
    out
}

fn find<'a>(data: &'a [u8], typ: &[u8; 4]) -> Option<&'a [u8]> {
    for (t, body) in boxes(data) {
        if &t == typ {
            return Some(body);
        }
        // Recurse only into containers.
        if matches!(
            &t,
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"moof" | b"traf" | b"mvex"
        ) && let Some(found) = find(body, typ)
        {
            return Some(found);
        }
    }
    None
}

fn find_avcc(data: &[u8]) -> Option<Vec<u8>> {
    let mut i = 4usize;
    while i + 4 <= data.len() {
        if &data[i..i + 4] == b"avcC" {
            let size = u32::from_be_bytes(data[i - 4..i].try_into().ok()?) as usize;
            if size >= 8 && i - 4 + size <= data.len() {
                return Some(data[i + 4..i - 4 + size].to_vec());
            }
        }
        i += 1;
    }
    None
}

fn find_raw_box<'a>(data: &'a [u8], typ: &[u8; 4]) -> Option<&'a [u8]> {
    let mut i = 4usize;
    while i + 4 <= data.len() {
        if &data[i..i + 4] == typ {
            let size = u32::from_be_bytes(data[i - 4..i].try_into().ok()?) as usize;
            if size >= 8 && i - 4 + size <= data.len() {
                return Some(&data[i + 4..i - 4 + size]);
            }
        }
        i += 1;
    }
    None
}

fn parse_asc(esds: &[u8]) -> Option<Vec<u8>> {
    let mut i = 4usize;
    while i < esds.len() {
        let tag = esds[i];
        i += 1;
        let mut len = 0usize;
        for _ in 0..4 {
            let b = *esds.get(i)?;
            i += 1;
            len = (len << 7) | (b & 0x7f) as usize;
            if b & 0x80 == 0 {
                break;
            }
        }
        if tag == 0x05 {
            return Some(esds.get(i..i + len)?.to_vec());
        }
        i += len;
    }
    None
}

fn parse_audio(moov: &[u8]) -> Option<AudioTrack> {
    let mut audio_trak: Option<&[u8]> = None;
    for (typ, body) in boxes(moov) {
        if &typ == b"trak"
            && let Some(hdlr) = find(body, b"hdlr")
            && hdlr.len() >= 12
            && &hdlr[8..12] == b"soun"
        {
            audio_trak = Some(body);
            break;
        }
    }
    let trak = audio_trak?;
    let tkhd = find(trak, b"tkhd")?;
    let id = if *tkhd.first()? == 1 {
        u32::from_be_bytes(tkhd.get(20..24)?.try_into().ok()?)
    } else {
        u32::from_be_bytes(tkhd.get(12..16)?.try_into().ok()?)
    };
    let mdhd = find(trak, b"mdhd")?;
    let timescale = if *mdhd.first()? == 1 {
        u32::from_be_bytes(mdhd.get(20..24)?.try_into().ok()?)
    } else {
        u32::from_be_bytes(mdhd.get(12..16)?.try_into().ok()?)
    };
    let stsd = find(trak, b"stsd")?;
    let esds = find_raw_box(stsd, b"esds")?;
    Some(AudioTrack {
        id,
        timescale,
        asc: parse_asc(esds)?,
    })
}

fn parse_moov(moov: &[u8]) -> Option<Track> {
    let mut video_trak: Option<&[u8]> = None;
    for (typ, body) in boxes(moov) {
        if &typ == b"trak"
            && let Some(hdlr) = find(body, b"hdlr")
            && hdlr.len() >= 12
            && &hdlr[8..12] == b"vide"
        {
            video_trak = Some(body);
            break;
        }
    }
    if video_trak.is_none() {
        #[cfg(test)]
        eprintln!(
            "moov children: {:?}",
            boxes(moov)
                .iter()
                .map(|(t, _)| String::from_utf8_lossy(t).to_string())
                .collect::<Vec<_>>()
        );
    }
    let trak = video_trak?;
    let tkhd = match find(trak, b"tkhd") {
        Some(v) => v,
        None => {
            eprintln!("no tkhd");
            return None;
        }
    };
    let version = *tkhd.first()?;
    let id = if version == 1 {
        u32::from_be_bytes(tkhd.get(20..24)?.try_into().ok()?)
    } else {
        u32::from_be_bytes(tkhd.get(12..16)?.try_into().ok()?)
    };
    let mdhd = match find(trak, b"mdhd") {
        Some(v) => v,
        None => {
            eprintln!("no mdhd");
            return None;
        }
    };
    let md_version = *mdhd.first()?;
    let timescale = if md_version == 1 {
        u32::from_be_bytes(mdhd.get(20..24)?.try_into().ok()?)
    } else {
        u32::from_be_bytes(mdhd.get(12..16)?.try_into().ok()?)
    };
    let stsd = match find(trak, b"stsd") {
        Some(v) => v,
        None => {
            eprintln!("no stsd");
            return None;
        }
    };
    let avcc = match find_avcc(stsd) {
        Some(v) => v,
        None => {
            eprintln!("no avcC");
            return None;
        }
    };
    Some(Track {
        id,
        timescale,
        avcc,
    })
}

fn trun_samples(
    data: &[u8],
    moof: &[u8],
    moof_start: usize,
    wanted_track: u32,
    timescale: u32,
    base_ts: u64,
) -> Vec<Sample> {
    let mut out = Vec::new();
    let mut traf_ts = base_ts;
    for (typ, traf) in boxes(moof) {
        if &typ != b"traf" {
            continue;
        }
        let Some(tfhd) = find(traf, b"tfhd") else {
            continue;
        };
        let flags = u32::from_be_bytes(tfhd[0..4].try_into().unwrap()) & 0x00ff_ffff;
        let track_id = u32::from_be_bytes(tfhd[4..8].try_into().unwrap());
        if track_id != wanted_track {
            continue;
        }
        let mut pos = 8;
        if flags & 0x01 != 0 {
            pos += 8;
        }
        if flags & 0x02 != 0 {
            pos += 4;
        }
        let default_size = if flags & 0x10 != 0 {
            let v = u32::from_be_bytes(tfhd[pos..pos + 4].try_into().unwrap());
            pos += 4;
            v
        } else {
            0
        };
        let default_flags = if flags & 0x20 != 0 {
            u32::from_be_bytes(tfhd[pos..pos + 4].try_into().unwrap())
        } else {
            0
        };
        if let Some(tfdt) = find(traf, b"tfdt") {
            let v = *tfdt.first().unwrap_or(&0);
            traf_ts = if v == 1 {
                u64::from_be_bytes(
                    tfdt.get(4..12)
                        .and_then(|b| b.try_into().ok())
                        .unwrap_or_default(),
                )
            } else {
                u32::from_be_bytes(
                    tfdt.get(4..8)
                        .and_then(|b| b.try_into().ok())
                        .unwrap_or_default(),
                ) as u64
            };
        }
        let Some(trun) = find(traf, b"trun") else {
            continue;
        };
        let tr_flags = u32::from_be_bytes(trun[0..4].try_into().unwrap()) & 0x00ff_ffff;
        let count = u32::from_be_bytes(trun[4..8].try_into().unwrap()) as usize;
        let mut p = 8;
        let data_offset = if tr_flags & 0x01 != 0 {
            let v = i32::from_be_bytes(trun[p..p + 4].try_into().unwrap());
            p += 4;
            v
        } else {
            0
        };
        let first_flags = if tr_flags & 0x04 != 0 {
            let v = u32::from_be_bytes(trun[p..p + 4].try_into().unwrap());
            p += 4;
            Some(v)
        } else {
            None
        };
        let mut data_pos = (moof_start as i64 + data_offset as i64) as usize;
        let mut ts = traf_ts;
        for i in 0..count {
            let dur = if tr_flags & 0x100 != 0 {
                let v = u32::from_be_bytes(trun[p..p + 4].try_into().unwrap());
                p += 4;
                v
            } else {
                0
            };
            let size = if tr_flags & 0x200 != 0 {
                let v = u32::from_be_bytes(trun[p..p + 4].try_into().unwrap());
                p += 4;
                v
            } else {
                default_size
            };
            let sflags = if tr_flags & 0x400 != 0 {
                let v = u32::from_be_bytes(trun[p..p + 4].try_into().unwrap());
                p += 4;
                v
            } else if i == 0 {
                first_flags.unwrap_or(default_flags)
            } else {
                default_flags
            };
            if size == 0 || data_pos + size as usize > data.len() {
                break;
            }
            out.push(Sample {
                ts_ms: ts * 1000 / timescale as u64,
                key: sflags & 0x0001_0000 == 0,
                data: data[data_pos..data_pos + size as usize].to_vec(),
            });
            data_pos += size as usize;
            ts += dur as u64;
        }
    }
    out
}

/// Remux a fragmented MP4 file into FLV.
pub fn demux_to_flv(input: &std::path::Path) -> Result<PathBuf, String> {
    let data = std::fs::read(input).map_err(|e| e.to_string())?;
    let moov = find(&data, b"moov").ok_or_else(|| "moov not found".to_string())?;
    let video = parse_moov(moov);
    let audio = parse_audio(moov);
    if video.is_none() && audio.is_none() {
        return Err("no audio/video track".to_string());
    }
    let mut tags: Vec<u8> = crate::flv::flv_header(audio.is_some(), video.is_some()).to_vec();
    if let Some(video) = &video {
        let mut cfg = vec![0x17, 0, 0, 0, 0];
        cfg.extend_from_slice(&video.avcc);
        tags.extend_from_slice(&crate::flv::FlvTag::new(9, 0, cfg).to_bytes());
    }
    if let Some(audio) = &audio {
        let mut cfg = vec![0xAF, 0];
        cfg.extend_from_slice(&audio.asc);
        tags.extend_from_slice(&crate::flv::FlvTag::new(8, 0, cfg).to_bytes());
    }
    let mut rows: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut offset = 0usize;
    while offset + 8 <= data.len() {
        let size = u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        if size < 8 || offset + size > data.len() {
            break;
        }
        if &data[offset + 4..offset + 8] == b"moof" {
            let moof = &data[offset + 8..offset + size];
            if let Some(video) = &video {
                for sample in trun_samples(&data, moof, offset, video.id, video.timescale, 0) {
                    let mut body = vec![if sample.key { 0x17 } else { 0x27 }, 1, 0, 0, 0];
                    body.extend_from_slice(&sample.data);
                    rows.push((sample.ts_ms, body));
                }
            }
            if let Some(audio) = &audio {
                for sample in trun_samples(&data, moof, offset, audio.id, audio.timescale, 0) {
                    let mut body = vec![0xAF, 1];
                    body.extend_from_slice(&sample.data);
                    rows.push((sample.ts_ms, body));
                }
            }
        }
        offset += size;
    }
    if rows.is_empty() {
        return Err("no samples".to_string());
    }
    rows.sort_by_key(|(ts, _)| *ts);
    for (ts, body) in rows {
        let typ = if body[0] == 0xAF { 8 } else { 9 };
        tags.extend_from_slice(&crate::flv::FlvTag::new(typ, ts as u32, body).to_bytes());
    }
    let path = PathBuf::from(format!("data/mp4/demux_{}.flv", crate::time::now_ms()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, tags).map_err(|e| e.to_string())?;
    Ok(path)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demuxes_packed_fmp4() {
        let mut cfg = vec![
            0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e,
        ];
        cfg.extend_from_slice(&[1, 0, 4, 0x68, 1, 2, 3]);
        let tags = vec![
            m7s_codec::FlvTag::new(9, 0, cfg),
            m7s_codec::FlvTag::new(8, 0, vec![0xAF, 0, 0x12, 0x10]),
            m7s_codec::FlvTag::new(8, 0, vec![0xAF, 1, 0x21, 0x10, 0x05]),
            m7s_codec::FlvTag::new(9, 0, vec![0x17, 1, 0, 0, 0, 0, 0, 0, 3, 0x65, 1, 2]),
            m7s_codec::FlvTag::new(9, 40, vec![0x27, 1, 0, 0, 0, 0, 0, 0, 2, 0x41, 3]),
        ];
        let (init, segs) = crate::fmp4::pack_av_all(&tags).expect("pack");
        let mut bytes = init;
        for (seg, _) in segs {
            bytes.extend_from_slice(&seg);
        }
        let input = std::env::temp_dir().join(format!("m7s_demux_{}.mp4", std::process::id()));
        std::fs::write(&input, &bytes).unwrap();
        let out = demux_to_flv(&input).unwrap();
        let flv = std::fs::read(&out).unwrap();
        assert_eq!(&flv[0..3], b"FLV");
        assert!(flv.windows(2).any(|w| w == [0x17, 0]));
        assert!(flv.windows(2).any(|w| w == [0xAF, 0]));
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(out);
    }
}
