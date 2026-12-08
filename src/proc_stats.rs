//! Lightweight process stats. Linux reads /proc; other OSes return None.

#[cfg(target_os = "linux")]
fn status_field(name: &str) -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix(name))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|v| v.parse().ok())
}

/// Resident set size in MiB.
pub fn rss_mb() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        status_field("VmRSS:").map(|kb| kb as f64 / 1024.0)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

pub fn threads() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        status_field("Threads:")
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}
