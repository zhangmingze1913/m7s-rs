//! HTTP-FLV concurrent pull load generator (connection scale).
//!
//! Usage: flv_pull_load <url-with-%d-or-%v> <count> <seconds> [hold]
//! `%d` = stream index for the viewer, `%v` = viewer index.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn parse_url(template: &str, viewer: usize) -> (String, String) {
    let rest = template.strip_prefix("http://").unwrap_or(template);
    let (hostport, path) = rest.split_once('/').unwrap_or((rest, ""));
    let stream = viewer % 100;
    let path = path
        .replace("%d", &stream.to_string())
        .replace("%v", &viewer.to_string());
    (hostport.to_string(), format!("/{path}"))
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let template = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "http://127.0.0.1:18080/flv/live/load%d.flv".to_string());
    let count: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(1000);
    let secs: u64 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(20);
    let hold: u64 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(secs);
    // Extreme tests (80K–100K viewers) need a longer connect timeout under host
    // saturation and a smaller per-task read buffer to fit in RAM.
    let connect_ms: u64 = std::env::var("M7S_CONNECT_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5000);
    let buf_kb: usize = std::env::var("M7S_FLV_LOAD_BUF_KB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(32)
        .clamp(1, 256);

    let connected = Arc::new(AtomicU64::new(0));
    let failed = Arc::new(AtomicU64::new(0));
    let headers = Arc::new(AtomicU64::new(0));
    let bytes = Arc::new(AtomicU64::new(0));
    let errors = Arc::new(AtomicU64::new(0));
    let max_connect_ms = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(tokio::sync::Notify::new());

    let mut tasks = Vec::with_capacity(count);
    for viewer in 0..count {
        let (hostport, path) = parse_url(&template, viewer);
        let connected = connected.clone();
        let failed = failed.clone();
        let headers = headers.clone();
        let bytes = bytes.clone();
        let errors = errors.clone();
        let max_connect_ms = max_connect_ms.clone();
        let stop = stop.clone();
        tasks.push(tokio::spawn(async move {
            let start = Instant::now();
            let Ok(Ok(stream)) =
                tokio::time::timeout(
                    Duration::from_millis(connect_ms),
                    TcpStream::connect(&hostport),
                )
                .await
            else {
                failed.fetch_add(1, Ordering::Relaxed);
                return;
            };
            let _ = stream.set_nodelay(true);
            let mut stream = stream;
            let req = format!("GET {path} HTTP/1.1\r\nHost: {hostport}\r\nConnection: keep-alive\r\n\r\n");
            if stream.write_all(req.as_bytes()).await.is_err() {
                failed.fetch_add(1, Ordering::Relaxed);
                return;
            }
            connected.fetch_add(1, Ordering::Relaxed);
            let ms = start.elapsed().as_millis() as u64;
            max_connect_ms.fetch_max(ms, Ordering::Relaxed);
            let mut buf = vec![0u8; buf_kb * 1024];
            let mut got_headers = false;
            loop {
                tokio::select! {
                    _ = stop.notified() => break,
                    result = stream.read(&mut buf) => {
                        match result {
                            Ok(0) => break,
                            Ok(n) => {
                                bytes.fetch_add(n as u64, Ordering::Relaxed);
                                if !got_headers && buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                                    got_headers = true;
                                    headers.fetch_add(1, Ordering::Relaxed);
                                    // Connected and receiving: keep the socket open for the
                                    // duration of the test without processing media further.
                                    tokio::time::sleep(Duration::from_secs(hold.saturating_sub(secs))).await;
                                }
                            }
                            Err(_) => {
                                errors.fetch_add(1, Ordering::Relaxed);
                                break;
                            }
                        }
                    }
                }
            }
        }));
    }

    tokio::time::sleep(Duration::from_secs(secs)).await;
    stop.notify_waiters();
    tokio::time::sleep(Duration::from_millis(500)).await;
    for task in &tasks {
        task.abort();
    }
    println!(
        "viewers={count} connected={} failed={} headers={} bytes={} read_errors={} max_connect_ms={}",
        connected.load(Ordering::Relaxed),
        failed.load(Ordering::Relaxed),
        headers.load(Ordering::Relaxed),
        bytes.load(Ordering::Relaxed),
        errors.load(Ordering::Relaxed),
        max_connect_ms.load(Ordering::Relaxed)
    );
}
