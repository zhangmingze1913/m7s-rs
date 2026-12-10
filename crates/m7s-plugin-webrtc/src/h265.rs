//! H.265/HEVC RTP packetization (RFC 7798) for WHEP.
//!
//! webrtc-rs 0.11 has no H265 payloader, so frames are packetized here and
//! written through `TrackLocalStaticRTP`.

use rtp::packet::Packet;

pub const H265_PAYLOAD_TYPE: u8 = 110;
const MAX_PAYLOAD: usize = 1200;

fn packet(payload: Vec<u8>, seq: &mut u16, timestamp: u32, marker: bool, last: bool) -> Packet {
    let mut p = Packet::default();
    p.header.version = 2;
    p.header.payload_type = H265_PAYLOAD_TYPE;
    p.header.sequence_number = *seq;
    p.header.timestamp = timestamp;
    p.header.marker = marker && last;
    p.payload = bytes::Bytes::from(payload);
    *seq = seq.wrapping_add(1);
    p
}

/// Split AVCC-style (4-byte length prefixed) NAL units.
pub fn split_avcc(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 4 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if len == 0 || pos + len > data.len() {
            break;
        }
        out.push(&data[pos..pos + len]);
        pos += len;
    }
    out
}

/// Packetize one HEVC NAL unit as a single NAL or fragmentation unit.
pub fn packetize_nal(nal: &[u8], seq: &mut u16, timestamp: u32, marker: bool) -> Vec<Packet> {
    if nal.len() < 2 {
        return Vec::new();
    }
    if nal.len() <= MAX_PAYLOAD {
        return vec![packet(nal.to_vec(), seq, timestamp, marker, true)];
    }
    let mut out = Vec::new();
    let frag = MAX_PAYLOAD - 3;
    let mut offset = 2;
    let mut first = true;
    while offset < nal.len() {
        let end = (offset + frag).min(nal.len());
        let last = end == nal.len();
        let fu0 = (nal[0] & 0x80) | (49 << 1) | (nal[0] & 0x01);
        let fu1 = nal[1];
        let mut fu2 = (nal[0] >> 1) & 0x3f;
        if first {
            fu2 |= 0x80;
        }
        if last {
            fu2 |= 0x40;
        }
        let mut payload = Vec::with_capacity(3 + end - offset);
        payload.extend_from_slice(&[fu0, fu1, fu2]);
        payload.extend_from_slice(&nal[offset..end]);
        out.push(packet(payload, seq, timestamp, marker, last));
        first = false;
        offset = end;
    }
    out
}

/// Packetize a whole HEVC frame (AVCC length-prefixed NAL units).
pub fn packetize_frame(data: &[u8], seq: &mut u16, timestamp_ms: u32) -> Vec<Packet> {
    let nals = split_avcc(data);
    let timestamp = timestamp_ms.wrapping_mul(90);
    let mut out = Vec::new();
    for (i, nal) in nals.iter().enumerate() {
        let marker = i + 1 == nals.len();
        out.extend(packetize_nal(nal, seq, timestamp, marker));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_avcc_nalus() {
        let mut data = Vec::new();
        for b in [[0x40u8, 1, 2], [0x42, 3, 4]] {
            data.extend_from_slice(&(b.len() as u32).to_be_bytes());
            data.extend_from_slice(&b);
        }
        let nals = split_avcc(&data);
        assert_eq!(nals.len(), 2);
        assert_eq!(nals[0], &[0x40, 1, 2]);
    }

    #[test]
    fn small_nal_single_packet() {
        let mut seq = 0;
        let packets = packetize_nal(&[0x26, 0x01, 2, 3], &mut seq, 0, true);
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].payload.as_ref(), &[0x26, 0x01, 2, 3]);
        assert!(packets[0].header.marker);
        assert_eq!(packets[0].header.timestamp, 0);
    }

    #[test]
    fn large_nal_fragments() {
        let mut seq = 0;
        let nal = vec![0x26u8; 3000];
        let packets = packetize_nal(&nal, &mut seq, 0, true);
        assert!(packets.len() >= 3);
        assert_eq!(packets[0].payload[0] & 0x7e, 49 << 1);
        assert!(packets[0].payload[2] & 0x80 != 0);
        assert!(packets.last().unwrap().header.marker);
        assert!(packets.last().unwrap().payload[2] & 0x40 != 0);
    }
}
