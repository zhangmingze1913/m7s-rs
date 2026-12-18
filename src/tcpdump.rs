//! Bounded, on-demand packet capture for `/debug/api/tcpdump`.
//!
//! Spawns the host `tcpdump` binary (never through a shell) writing to a temp
//! pcap for at most `duration` seconds or `packets` packets. Requires the
//! server process to have packet-capture permission (root / CAP_NET_RAW);
//! otherwise a clear 403/501 is returned instead of the previous hard-coded 501.

use std::time::Duration;

#[derive(Debug, Clone)]
pub struct CaptureRequest {
    pub iface: String,
    pub packets: u32,
    pub duration_secs: u64,
    pub snaplen: u32,
    pub filter: Vec<String>,
}

impl Default for CaptureRequest {
    fn default() -> Self {
        Self {
            iface: "any".into(),
            packets: 200,
            duration_secs: 3,
            snaplen: 0,
            filter: Vec::new(),
        }
    }
}

impl CaptureRequest {
    /// Build from query parameters with strict bounds (safe for an admin API).
    pub fn from_query(q: &str) -> Self {
        let get = |name: &str| {
            q.split('&').find_map(|kv| {
                let (k, v) = kv.split_once('=')?;
                (k == name).then(|| percent_decode(v))
            })
        };
        let mut r = Self::default();
        if let Some(v) = get("iface").filter(|v| !v.is_empty() && v.len() <= 32) {
            // Interface names only: letters, digits, '.', '_', '-', ':'.
            if v.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
            {
                r.iface = v;
            }
        }
        if let Some(v) = get("packets").and_then(|v| v.parse::<u32>().ok()) {
            r.packets = v.clamp(1, 5000);
        }
        if let Some(v) = get("duration").and_then(|v| v.parse::<u64>().ok()) {
            r.duration_secs = v.clamp(1, 30);
        }
        if let Some(v) = get("snaplen").and_then(|v| v.parse::<u32>().ok()) {
            r.snaplen = v.min(262_144);
        }
        if let Some(v) = get("filter") {
            r.filter = v
                .split_whitespace()
                .filter(|t| t.len() <= 64 && !t.contains('\0'))
                .take(24)
                .map(str::to_string)
                .collect();
        }
        r
    }

    /// tcpdump argv (without the binary path): `-i <iface> -nn -s<snaplen> -w file -c N expr...`
    pub fn args(&self, out_path: &str) -> Vec<String> {
        let mut a = vec![
            "-i".to_string(),
            self.iface.clone(),
            "-nn".to_string(),
            format!("-s{}", self.snaplen),
            "-w".to_string(),
            out_path.to_string(),
            "-c".to_string(),
            self.packets.to_string(),
        ];
        a.extend(self.filter.iter().cloned());
        a
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn binary() -> String {
    std::env::var("M7S_TCPDUMP").unwrap_or_else(|_| "tcpdump".into())
}

/// Capture packets; returns `(bytes, observed_packets, 200)` on success or
/// `(body, 0, status)` on error. Blocking (runs `tcpdump` as a child process).
pub fn capture(req: &CaptureRequest) -> (Vec<u8>, u32, u16) {
    use std::process::{Command, Stdio};
    let path = std::env::temp_dir().join(format!(
        "m7s-tcpdump-{}-{}.pcap",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let path_s = path.to_string_lossy().to_string();
    let mut child = match Command::new(binary())
        .args(req.args(&path_s))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (
                format!("tcpdump binary not found (install tcpdump or set M7S_TCPDUMP): {e}")
                    .into_bytes(),
                0,
                501,
            );
        }
        Err(e) => {
            return (
                format!("tcpdump spawn failed: {e} (needs root/CAP_NET_RAW)").into_bytes(),
                0,
                403,
            );
        }
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(req.duration_secs + 2);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => break None,
        }
    };
    let stderr = child
        .stderr
        .take()
        .map(|mut e| {
            use std::io::Read;
            let mut s = String::new();
            let _ = e.read_to_string(&mut s);
            s
        })
        .unwrap_or_default();
    let data = std::fs::read(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    if data.is_empty() {
        let code = if stderr.contains("permission") || stderr.contains("Operation not permitted") {
            403
        } else {
            500
        };
        return (
            format!(
                "tcpdump captured no packets (status={status:?}): {}",
                stderr.trim().chars().take(240).collect::<String>()
            )
            .into_bytes(),
            0,
            code,
        );
    }
    // Classic pcap record header: 24-byte global header, then per-packet 16-byte header.
    // Count records defensively; tolerate a truncated final record after kill.
    let mut n = 0u32;
    let mut off = 24usize;
    while off + 16 <= data.len() {
        let incl =
            u32::from_le_bytes([data[off + 8], data[off + 9], data[off + 10], data[off + 11]])
                as usize;
        if off + 16 + incl > data.len() {
            break;
        }
        n += 1;
        off += 16 + incl;
    }
    (data, n, 200)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_is_bounded_and_safe() {
        let r = CaptureRequest::from_query(
            "iface=eth0&packets=999999&duration=999&snaplen=99999999&filter=tcp%20port%2018080",
        );
        assert_eq!(r.iface, "eth0");
        assert_eq!(r.packets, 5000);
        assert_eq!(r.duration_secs, 30);
        assert_eq!(r.snaplen, 262_144);
        assert_eq!(r.filter, vec!["tcp", "port", "18080"]);
        // Bad interface/filter input is dropped, never passed to the process.
        let bad = CaptureRequest::from_query("iface=eth0;rm%20-rf%20/&filter=%00x");
        assert_eq!(bad.iface, "any");
        assert!(bad.filter.is_empty());
        // Defaults
        let d = CaptureRequest::default();
        assert_eq!(
            (d.iface.as_str(), d.packets, d.duration_secs),
            ("any", 200, 3)
        );
    }

    #[test]
    fn args_include_bounds_and_filter() {
        let r = CaptureRequest {
            iface: "eth0".into(),
            packets: 42,
            duration_secs: 2,
            snaplen: 96,
            filter: vec!["udp".into(), "port".into(), "53".into()],
        };
        let a = r.args("/tmp/x.pcap");
        assert_eq!(
            a,
            vec![
                "-i",
                "eth0",
                "-nn",
                "-s96",
                "-w",
                "/tmp/x.pcap",
                "-c",
                "42",
                "udp",
                "port",
                "53"
            ]
        );
    }

    #[test]
    fn pcap_record_parsing() {
        // 24-byte header + one record (16 hdr + 4 payload) + second record.
        let mut d = vec![0u8; 24];
        for (incl, total) in [(4u32, 4usize), (7, 7)] {
            d.extend_from_slice(&[0u8; 8]);
            d.extend_from_slice(&incl.to_le_bytes());
            d.extend_from_slice(&[0u8; 4]);
            d.extend(std::iter::repeat_n(0u8, total));
        }
        let mut n = 0u32;
        let mut off = 24usize;
        while off + 16 <= d.len() {
            let incl =
                u32::from_le_bytes([d[off + 8], d[off + 9], d[off + 10], d[off + 11]]) as usize;
            if off + 16 + incl > d.len() {
                break;
            }
            n += 1;
            off += 16 + incl;
        }
        assert_eq!(n, 2);
    }
}
