//! Optional webhook forwarder for stream lifecycle events.
//!
//! Set `M7S_WEBHOOK_URL=http://host:port/path`; every event is POSTed as JSON.
//! Failures are logged and dropped (no unbounded queue).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn post(url: &str, body: &str, signature: Option<&str>) -> Result<u16, String> {
    let rest = url.strip_prefix("http://").ok_or("only http://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = if host.contains(':') {
        host.to_string()
    } else {
        format!("{host}:80")
    };
    let mut stream = TcpStream::connect(&host).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let sig_header = signature
        .map(|s| format!("X-M7S-Signature: {s}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "POST /{path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{sig_header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let head = String::from_utf8_lossy(&buf);
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Ok(status)
}

pub fn start() {
    let Ok(url) = std::env::var("M7S_WEBHOOK_URL") else {
        return;
    };
    if url.is_empty() {
        return;
    }
    let secret = std::env::var("M7S_WEBHOOK_SECRET")
        .ok()
        .filter(|s| !s.is_empty());
    tokio::spawn(async move {
        let mut rx = crate::events::subscribe();
        loop {
            match rx.recv().await {
                Ok(event) => {
                    let body = serde_json::json!({
                        "event": event,
                        "time": crate::time::now_ms(),
                    })
                    .to_string();
                    let url = url.clone();
                    let secret = secret.clone();
                    tokio::task::spawn_blocking(move || {
                        let sig = secret.as_deref().map(|s| sign(s, &body));
                        for attempt in 0..3 {
                            match post(&url, &body, sig.as_deref()) {
                                Ok(status) if (200..300).contains(&status) => return,
                                Ok(status) => {
                                    log::warn!("webhook status {status} attempt {}", attempt + 1)
                                }
                                Err(e) => log::warn!("webhook failed attempt {}: {e}", attempt + 1),
                            }
                            std::thread::sleep(Duration::from_secs(1));
                        }
                    });
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
}

fn sign(secret: &str, body: &str) -> String {
    use ring::hmac;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, body.as_bytes());
    let mut out = String::with_capacity(7 + tag.as_ref().len() * 2);
    out.push_str("sha256=");
    for b in tag.as_ref() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}
