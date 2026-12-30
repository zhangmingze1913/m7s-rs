use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
}

pub fn rfc3339(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

/// Write a quoted RFC3339 JSON string directly into `out` (no intermediate
/// `String` allocation). Output is identical to `rfc3339(ms)` serialized as a
/// JSON string; used by the hot `/api/streams` direct serializer.
pub fn write_rfc3339(ms: i64, out: &mut Vec<u8>) {
    use std::io::Write as _;
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    out.reserve(24);
    out.push(b'"');
    // y is a 4-digit positive year for all current timestamps; write it
    // without std::fmt. Negative years fall back to the exact `{:04}` format.
    if y >= 0 {
        let mut buf = [0u8; 20];
        let mut i = buf.len();
        let mut n = y as u64;
        loop {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        let digits = buf.len() - i;
        for _ in digits..4 {
            out.push(b'0');
        }
        out.extend_from_slice(&buf[i..]);
    } else {
        let _ = write!(out, "{y:04}");
    }
    out.push(b'-');
    push_two(out, m);
    out.push(b'-');
    push_two(out, d);
    out.push(b'T');
    push_two(out, (sod / 3600) as u32);
    out.push(b':');
    push_two(out, ((sod % 3600) / 60) as u32);
    out.push(b':');
    push_two(out, (sod % 60) as u32);
    out.extend_from_slice(b"Z\"");
}

#[inline]
fn push_two(out: &mut Vec<u8>, v: u32) {
    out.push(b'0' + (v / 10) as u8);
    out.push(b'0' + (v % 10) as u8);
}

fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    #[test]
    fn write_rfc3339_matches_string_formatter() {
        for ms in [
            0i64,
            1,
            1_700_000_000_123,
            -1,
            -86_400_000,
            253_402_300_799_000,
            -62_167_219_200_000,
            -62_167_219_200_001,
            -100_000_000_000_000,
            4_102_444_800_000, // 2100-01-01
            1_709_164_800_000, // 2024-02-29 leap day
        ] {
            let mut out = Vec::new();
            super::write_rfc3339(ms, &mut out);
            let expected = serde_json::to_string(&super::rfc3339(ms)).unwrap();
            assert_eq!(String::from_utf8(out).unwrap(), expected, "ms={ms}");
        }
        for ms in (-5_000..5_000i64).step_by(997) {
            let mut out = Vec::new();
            super::write_rfc3339(ms, &mut out);
            let expected = serde_json::to_string(&super::rfc3339(ms)).unwrap();
            assert_eq!(String::from_utf8(out).unwrap(), expected, "ms={ms}");
        }
    }
}
