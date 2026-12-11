//! RTP forwarding (UDP→UDP) with optional SSRC filter.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};

struct Task {
    id: u64,
    source: String,
    target: String,
    ssrc: u32,
    started: i64,
    stop: Arc<AtomicBool>,
    received: Arc<AtomicU64>,
    forwarded: Arc<AtomicU64>,
}

fn tasks() -> &'static Mutex<HashMap<u64, Task>> {
    static TASKS: OnceLock<Mutex<HashMap<u64, Task>>> = OnceLock::new();
    TASKS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Start a UDP RTP forward task; returns its id.
pub fn start_udp(source: &str, target: &str, ssrc: u32) -> Result<u64, String> {
    let source_addr: std::net::SocketAddr = source
        .parse()
        .map_err(|_| "source must be ip:port".to_string())?;
    let target_addr: std::net::SocketAddr = target
        .parse()
        .map_err(|_| "target must be ip:port".to_string())?;
    let socket = std::net::UdpSocket::bind(source_addr).map_err(|e| e.to_string())?;
    let actual_source = socket
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| source.to_string());
    socket
        .set_read_timeout(Some(std::time::Duration::from_millis(500)))
        .map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let received = Arc::new(AtomicU64::new(0));
    let forwarded = Arc::new(AtomicU64::new(0));
    let stop_task = stop.clone();
    let recv_task = received.clone();
    let fwd_task = forwarded.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 65536];
        while !stop_task.load(Ordering::Relaxed) {
            match socket.recv(&mut buf) {
                Ok(n) => {
                    recv_task.fetch_add(1, Ordering::Relaxed);
                    if ssrc != 0 && n >= 12 {
                        let got = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
                        if got != ssrc {
                            continue;
                        }
                    }
                    if socket.send_to(&buf[..n], target_addr).is_ok() {
                        fwd_task.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(_) => break,
            }
        }
    });
    let id = next_id();
    tasks().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        Task {
            id,
            source: actual_source,
            target: target.to_string(),
            ssrc,
            started: crate::time::now_ms(),
            stop,
            received,
            forwarded,
        },
    );
    Ok(id)
}

pub fn stop(id: u64) -> bool {
    let mut map = tasks().lock().unwrap_or_else(|e| e.into_inner());
    let Some(task) = map.remove(&id) else {
        return false;
    };
    task.stop.store(true, Ordering::Relaxed);
    true
}

pub fn list() -> Value {
    let map = tasks().lock().unwrap_or_else(|e| e.into_inner());
    let mut list: Vec<Value> = map
        .values()
        .map(|t| {
            json!({
                "id": t.id,
                "source": t.source,
                "target": t.target,
                "ssrc": t.ssrc,
                "started": t.started,
                "received": t.received.load(Ordering::Relaxed),
                "forwarded": t.forwarded.load(Ordering::Relaxed),
                "running": !t.stop.load(Ordering::Relaxed),
            })
        })
        .collect();
    list.sort_by_key(|v| v["id"].as_u64().unwrap_or(0));
    json!({"code":0,"data":{"list":list,"count":list.len()}})
}

pub fn cleanup() {
    let mut map = tasks().lock().unwrap_or_else(|e| e.into_inner());
    for task in map.values() {
        task.stop.store(true, Ordering::Relaxed);
    }
    map.clear();
}
