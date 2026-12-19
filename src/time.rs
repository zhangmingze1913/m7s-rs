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
    let _ = write!(
        out,
        "\"{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z\"",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    );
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
        ] {
            let mut out = Vec::new();
            super::write_rfc3339(ms, &mut out);
            let expected = serde_json::to_string(&super::rfc3339(ms)).unwrap();
            assert_eq!(String::from_utf8(out).unwrap(), expected, "ms={ms}");
        }
    }
}
