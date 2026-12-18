//! Minimal Ogg Opus muxer + ADTS parser for browser Opus → AAC ingress.
//!
//! WHIP receivers only handle H.264/H.265 video today. For browser publishers
//! (Opus audio) we wrap RTP Opus payloads into Ogg pages, pipe them through
//! ffmpeg (AAC encoder), strip the ADTS headers and push FLV AAC tags so
//! RTMP/HTTP-FLV/HLS subscribers receive standard AAC audio automatically.

const CRC_POLY: u32 = 0x04c1_1db7;

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, slot) in t.iter_mut().enumerate() {
        let mut c = (i as u32) << 24;
        for _ in 0..8 {
            c = if c & 0x8000_0000 != 0 {
                (c << 1) ^ CRC_POLY
            } else {
                c << 1
            };
        }
        *slot = c;
    }
    t
}

/// Ogg CRC-32 (poly 0x04c11db7, init 0, no reflection, no final xor).
pub fn ogg_crc(data: &[u8]) -> u32 {
    let t = crc_table();
    let mut crc = 0u32;
    for &b in data {
        crc = (crc << 8) ^ t[(((crc >> 24) as u8) ^ b) as usize];
    }
    crc
}

fn lacing(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len / 255 + 2);
    let mut rem = len;
    while rem >= 255 {
        out.push(255);
        rem -= 255;
    }
    out.push(rem as u8);
    out
}

fn page(flags: u8, granule: u64, serial: u32, seq: u32, payload: &[u8]) -> Vec<u8> {
    let segs = lacing(payload.len());
    let mut out = Vec::with_capacity(27 + segs.len() + payload.len());
    out.extend_from_slice(b"OggS");
    out.push(0); // version
    out.push(flags);
    out.extend_from_slice(&granule.to_le_bytes());
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]); // CRC placeholder
    out.push(segs.len() as u8);
    out.extend_from_slice(&segs);
    out.extend_from_slice(payload);
    let crc = ogg_crc(&out);
    out[22..26].copy_from_slice(&crc.to_le_bytes());
    out
}

/// Ogg Opus stream writer: two header pages (OpusHead/OpusTags) then one page
/// per Opus packet. `samples_per_packet` is the Opus frame duration in 48 kHz
/// samples (960 for the common 20 ms browser packet).
pub struct OggOpusWriter {
    serial: u32,
    seq: u32,
    granule: u64,
    samples_per_packet: u64,
    channels: u8,
}

impl OggOpusWriter {
    pub fn new(channels: u8) -> Self {
        Self {
            serial: 0x6d37_7300 ^ (std::process::id() & 0xff),
            seq: 0,
            granule: 0,
            samples_per_packet: 960,
            channels: channels.clamp(1, 2),
        }
    }

    pub fn set_samples_per_packet(&mut self, samples: u64) {
        self.samples_per_packet = samples.max(120);
    }

    pub fn header_pages(&mut self) -> Vec<u8> {
        let mut head = Vec::with_capacity(19);
        head.extend_from_slice(b"OpusHead");
        head.push(1); // version
        head.push(self.channels);
        head.extend_from_slice(&312u16.to_le_bytes()); // pre-skip
        head.extend_from_slice(&48_000u32.to_le_bytes()); // input sample rate
        head.extend_from_slice(&0i16.to_le_bytes()); // output gain
        head.push(0); // mapping family
        let mut tags = Vec::new();
        tags.extend_from_slice(b"OpusTags");
        let vendor = b"m7s-rs";
        tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        tags.extend_from_slice(vendor);
        tags.extend_from_slice(&0u32.to_le_bytes()); // no comments
        let mut out = page(0x02, 0, self.serial, self.seq, &head);
        self.seq += 1;
        out.extend(page(0x00, 0, self.serial, self.seq, &tags));
        self.seq += 1;
        out
    }

    pub fn push_packet(&mut self, payload: &[u8]) -> Vec<u8> {
        self.granule += self.samples_per_packet;
        let p = page(0x00, self.granule, self.serial, self.seq, payload);
        self.seq += 1;
        p
    }

    /// Estimate samples (at 48 kHz) of an Opus packet from its TOC byte.
    /// config 0..11 = SILK (10/20/40/60 ms), 12..15 = hybrid, 16..31 = CELT.
    /// Uses the standard frame-size table (2.5/5/10/20/40/60 ms) and frame count.
    pub fn packet_samples(payload: &[u8]) -> u64 {
        let Some(&toc) = payload.first() else {
            return 0;
        };
        let cfg = toc >> 3;
        let frame_ms_x10: u64 = match cfg {
            0..=3 => 100,   // SILK NB 10ms
            4..=7 => 200,   // SILK MB 20ms
            8..=11 => 400,  // SILK WB 40ms
            12..=13 => 100, // hybrid SWB 10ms
            14..=15 => 200, // hybrid FB 20ms
            16..=19 => 25,  // CELT NB 2.5ms
            20..=23 => 50,  // CELT WB 5ms
            24..=27 => 100, // CELT SWB 10ms
            _ => 200,       // CELT FB 20ms
        };
        let code = toc & 3;
        let frames: u64 = match code {
            0 => 1,
            1 | 2 => 2,
            _ => {
                // code 3: VBR/padding count in next byte (bits 0..5)
                payload
                    .get(1)
                    .map(|b| (b & 0x3f) as u64)
                    .unwrap_or(1)
                    .max(1)
            }
        };
        // frame_ms_x10 is in units of 0.1 ms -> samples = ms * 48
        frame_ms_x10 * frames * 48 / 10
    }
}

/// One AAC frame extracted from an ADTS stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdtsFrame {
    pub asc: [u8; 2],
    pub payload: Vec<u8>,
}

/// Parse ADTS frames out of a byte stream (ffmpeg `-f adts` output).
/// Keeps incomplete trailing data; returns parsed frames.
pub fn parse_adts(buf: &mut Vec<u8>) -> Vec<AdtsFrame> {
    let mut out = Vec::new();
    loop {
        // Sync to 0xFFFx (layer 00).
        let Some(sync) = buf.iter().position(|b| *b == 0xFF) else {
            buf.clear();
            break;
        };
        if sync > 0 {
            buf.drain(..sync);
        }
        if buf.len() < 7 {
            break;
        }
        if (buf[1] & 0xF6) != 0xF0 {
            buf.drain(..1);
            continue;
        }
        let protection_absent = buf[1] & 1;
        let header_len = if protection_absent == 1 { 7 } else { 9 };
        let profile = (buf[2] >> 6) & 0x3; // 1 = AAC-LC (object type 2)
        let sf_index = (buf[2] >> 2) & 0xF;
        let chan_cfg = ((buf[2] & 1) << 2) | (buf[3] >> 6);
        let frame_len =
            (((buf[3] & 3) as usize) << 11) | ((buf[4] as usize) << 3) | ((buf[5] as usize) >> 5);
        if frame_len < header_len || frame_len > 8192 {
            buf.drain(..1);
            continue;
        }
        if buf.len() < frame_len {
            break;
        }
        // FLV AudioSpecificConfig (ISO 14496-3): 5-bit audioObjectType
        // (ADTS profile field + 1: AAC-LC = 2), 4-bit samplingFrequencyIndex,
        // 4-bit channelConfiguration.
        let object_type = profile + 1;
        let mut asc = [0u8; 2];
        asc[0] = (object_type << 3) | (sf_index >> 1);
        asc[1] = ((sf_index & 1) << 7) | (chan_cfg << 3);
        let payload = buf[header_len..frame_len].to_vec();
        out.push(AdtsFrame { asc, payload });
        buf.drain(..frame_len);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ogg_pages_have_sync_crc_and_lacing() {
        let mut w = OggOpusWriter::new(2);
        let h = w.header_pages();
        assert_eq!(&h[..4], b"OggS");
        assert_eq!(h[5], 0x02);
        // Verify CRC field by recomputing with zeroed checksum.
        // First page: 27-byte header + 1 lacing byte + 19-byte OpusHead = 47 bytes.
        let mut copy = h[..47].to_vec();
        let orig = u32::from_le_bytes([copy[22], copy[23], copy[24], copy[25]]);
        copy[22..26].fill(0);
        assert_eq!(ogg_crc(&copy), orig);
        let p = w.push_packet(&[0xF8, 0xFF, 0xFE]);
        assert_eq!(p[4], 0);
        assert_eq!(p[5], 0);
        assert_eq!(p[26], 1);
        assert_eq!(p[27], 3);
        assert_eq!(&p[28..], &[0xF8, 0xFF, 0xFE]);
    }

    #[test]
    fn opus_packet_duration_from_toc() {
        assert_eq!(OggOpusWriter::packet_samples(&[0x78]), 960); // CELT FB 20ms, 1 frame
        assert_eq!(OggOpusWriter::packet_samples(&[0x68]), 480); // CELT FB 10ms?
        assert_eq!(OggOpusWriter::packet_samples(&[0xF9]), 1920); // 20ms, 2 frames (code 1)
        assert_eq!(OggOpusWriter::packet_samples(&[0xF8]), 960);
        assert_eq!(OggOpusWriter::packet_samples(&[]), 0);
    }

    #[test]
    fn adts_parser_extracts_frames_and_config() {
        // AAC-LC, 48 kHz (sf_index 3), stereo (chan_cfg 2), payload [1,2,3,4], frame_len 11.
        let mut f = vec![0xFF, 0xF1, 0x4C, 0x80, 0x01, 0x60, 0xFC, 1, 2, 3, 4];
        let frames = parse_adts(&mut f);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].payload, vec![1, 2, 3, 4]);
        assert_eq!(frames[0].asc[0] >> 3, 2); // AAC-LC object type 2
        assert_eq!(
            (((frames[0].asc[0] & 0x7) << 1) | (frames[0].asc[1] >> 7)),
            3
        ); // 48 kHz
        assert_eq!((frames[0].asc[1] >> 3) & 0xF, 2); // stereo
        assert!(f.is_empty());
        // Partial frame is kept for the next read.
        let mut tail = vec![0xFF, 0xF1, 0x4C, 0x80, 0x00];
        assert!(parse_adts(&mut tail).is_empty());
        assert_eq!(tail.len(), 5);
    }
}
