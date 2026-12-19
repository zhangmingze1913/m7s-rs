//! ITU-T G.711 μ-law / A-law decode (RTP payload -> 16-bit PCM) for WHIP audio.
//!
//! WHIP audio normally uses Opus; some clients negotiate PCMU/PCMA instead.
//! We decode G.711 in-process and feed raw 8 kHz mono PCM to the same ffmpeg
//! AAC encoder pipeline used by Opus -> AAC, so RTMP/FLV/HLS subscribers still
//! receive standard AAC.

/// Decode one μ-law byte to signed 16-bit PCM (linear).
pub fn decode_ulaw(mu: u8) -> i16 {
    let mu = !mu;
    let sign = mu & 0x80;
    let exp = (mu >> 4) & 0x07;
    let mant = mu & 0x0f;
    let mut t = (((mant as i32) << 3) + 0x84) << exp;
    t -= 0x84;
    if sign != 0 { -(t as i16) } else { t as i16 }
}

/// Decode one A-law byte to signed 16-bit PCM (linear).
pub fn decode_alaw(a: u8) -> i16 {
    let a = a ^ 0x55;
    let sign = a & 0x80;
    let exp = (a >> 4) & 0x07;
    let mant = a & 0x0f;
    let mut t = (mant as i32) << 4;
    if exp == 0 {
        t += 8;
    } else {
        t += 0x108;
        t <<= exp - 1;
    }
    if sign != 0 { t as i16 } else { -(t as i16) }
}

/// Decode an RTP payload (G.711 samples) into little-endian s16le PCM bytes.
pub fn decode_payload(payload: &[u8], alaw: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() * 2);
    for &b in payload {
        let s = if alaw { decode_alaw(b) } else { decode_ulaw(b) };
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ulaw_known_values_and_symmetry() {
        // 0xFF = silence, 0x7F = silence; 0x80/0x00 = positive/negative full scale.
        assert_eq!(decode_ulaw(0xFF), 0);
        assert_eq!(decode_ulaw(0x7F), 0);
        assert_eq!(decode_ulaw(0x80), 32124);
        assert_eq!(decode_ulaw(0x00), -32124);
        // Sign symmetry: flipping the sign bit negates the sample.
        for b in 0u16..=255 {
            let b = b as u8;
            assert_eq!(
                decode_ulaw(b ^ 0x80),
                -decode_ulaw(b),
                "ulaw symmetry byte {b:#04x}"
            );
        }
    }

    #[test]
    fn alaw_known_values_and_symmetry() {
        assert_eq!(decode_alaw(0xD5), 8);
        assert_eq!(decode_alaw(0x55), -8);
        assert_eq!(decode_alaw(0xAA), 32256);
        assert_eq!(decode_alaw(0x2A), -32256);
        for b in 0u16..=255 {
            let b = b as u8;
            assert_eq!(
                decode_alaw(b ^ 0x80),
                -decode_alaw(b),
                "alaw symmetry byte {b:#04x}"
            );
        }
    }

    #[test]
    fn payload_decodes_to_little_endian_pcm() {
        // 20 ms @ 8 kHz = 160 bytes -> 160 i16 samples = 320 bytes.
        let silence = vec![0xFFu8; 160];
        let pcm = decode_payload(&silence, false);
        assert_eq!(pcm.len(), 320);
        assert!(pcm.iter().all(|b| *b == 0));
        let mixed = decode_payload(&[0x80, 0x00], false);
        assert_eq!(&mixed[0..2], &32124i16.to_le_bytes());
        assert_eq!(&mixed[2..4], &(-32124i16).to_le_bytes());
        let alaw = decode_payload(&[0xD5, 0x55], true);
        assert_eq!(&alaw[0..2], &8i16.to_le_bytes());
        assert_eq!(&alaw[2..4], &(-8i16).to_le_bytes());
    }
}
