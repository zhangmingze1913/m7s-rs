//! RTP forwarding (UDP↔TCP, length-prefixed RTP) with optional SSRC filter.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};

struct Task {
    id: u64,
    mode: String,
    source: String,
    target: String,
    ssrc: u32,
    target_ssrc: u32,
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

#[allow(clippy::too_many_arguments)]
fn register_task(
    mode: &str,
    source: String,
    target: String,
    ssrc: u32,
    target_ssrc: u32,
    stop: Arc<AtomicBool>,
    received: Arc<AtomicU64>,
    forwarded: Arc<AtomicU64>,
) -> u64 {
    let id = next_id();
    tasks().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        Task {
            id,
            mode: mode.to_string(),
            source,
            target,
            ssrc,
            target_ssrc,
            started: crate::time::now_ms(),
            stop,
            received,
            forwarded,
        },
    );
    id
}

fn rewrite_ssrc(buf: &mut [u8], target_ssrc: u32) {
    if target_ssrc != 0 && buf.len() >= 12 {
        buf[8..12].copy_from_slice(&target_ssrc.to_be_bytes());
    }
}

fn ssrc_ok(buf: &[u8], ssrc: u32) -> bool {
    if ssrc == 0 || buf.len() < 12 {
        return true;
    }
    u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]) == ssrc
}

fn parse_endpoint(value: &str) -> Result<(String, std::net::SocketAddr), String> {
    let (proto, addr) = value.split_once("://").unwrap_or(("udp", value));
    let addr = addr
        .parse::<std::net::SocketAddr>()
        .map_err(|_| format!("invalid endpoint: {value}"))?;
    Ok((proto.to_ascii_lowercase(), addr))
}

fn start_udp(source: &str, target: &str, ssrc: u32, target_ssrc: u32) -> Result<u64, String> {
    let (_, source_addr) = parse_endpoint(source)?;
    let (_, target_addr) = parse_endpoint(target)?;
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
                    if !ssrc_ok(&buf[..n], ssrc) {
                        continue;
                    }
                    let mut packet = buf[..n].to_vec();
                    rewrite_ssrc(&mut packet, target_ssrc);
                    if socket.send_to(&packet, target_addr).is_ok() {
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
    Ok(register_task(
        "udp->udp",
        actual_source,
        target.to_string(),
        ssrc,
        target_ssrc,
        stop,
        received,
        forwarded,
    ))
}

fn start_udp_tcp(source: &str, target: &str, ssrc: u32, target_ssrc: u32) -> Result<u64, String> {
    let (_, source_addr) = parse_endpoint(source)?;
    let (_, target_addr) = parse_endpoint(target)?;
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
        let mut out: Option<std::net::TcpStream> = None;
        while !stop_task.load(Ordering::Relaxed) {
            let Ok(n) = socket.recv(&mut buf) else {
                continue;
            };
            recv_task.fetch_add(1, Ordering::Relaxed);
            if !ssrc_ok(&buf[..n], ssrc) {
                continue;
            }
            if out.is_none() {
                out = std::net::TcpStream::connect(target_addr).ok();
            }
            if let Some(stream) = out.as_mut() {
                let mut packet = buf[..n].to_vec();
                rewrite_ssrc(&mut packet, target_ssrc);
                let len = (packet.len() as u16).to_be_bytes();
                if stream.write_all(&len).is_ok() && stream.write_all(&packet).is_ok() {
                    fwd_task.fetch_add(1, Ordering::Relaxed);
                } else {
                    out = None;
                }
            }
        }
    });
    Ok(register_task(
        "udp->tcp",
        actual_source,
        target.to_string(),
        ssrc,
        target_ssrc,
        stop,
        received,
        forwarded,
    ))
}

fn start_tcp_udp(source: &str, target: &str, ssrc: u32, target_ssrc: u32) -> Result<u64, String> {
    let (_, source_addr) = parse_endpoint(source)?;
    let (_, target_addr) = parse_endpoint(target)?;
    let listener = std::net::TcpListener::bind(source_addr).map_err(|e| e.to_string())?;
    let actual_source = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| source.to_string());
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let received = Arc::new(AtomicU64::new(0));
    let forwarded = Arc::new(AtomicU64::new(0));
    let stop_task = stop.clone();
    let recv_task = received.clone();
    let fwd_task = forwarded.clone();
    std::thread::spawn(move || {
        let out = std::net::UdpSocket::bind("0.0.0.0:0").ok();
        while !stop_task.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
                    let out: Option<std::net::UdpSocket> =
                        out.as_ref().and_then(|s| s.try_clone().ok());
                    let recv_task = recv_task.clone();
                    let fwd_task = fwd_task.clone();
                    std::thread::spawn(move || {
                        let mut len_buf = [0u8; 2];
                        loop {
                            if stream.read_exact(&mut len_buf).is_err() {
                                break;
                            }
                            let len = u16::from_be_bytes(len_buf) as usize;
                            if len == 0 || len > 65535 {
                                break;
                            }
                            let mut packet = vec![0u8; len];
                            if stream.read_exact(&mut packet).is_err() {
                                break;
                            }
                            recv_task.fetch_add(1, Ordering::Relaxed);
                            if !ssrc_ok(&packet, ssrc) {
                                continue;
                            }
                            rewrite_ssrc(&mut packet, target_ssrc);
                            if let Some(out) = &out
                                && out.send_to(&packet, target_addr).is_ok()
                            {
                                fwd_task.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });
    Ok(register_task(
        "tcp->udp",
        actual_source,
        target.to_string(),
        ssrc,
        target_ssrc,
        stop,
        received,
        forwarded,
    ))
}

fn start_tcp_tcp(source: &str, target: &str, ssrc: u32, target_ssrc: u32) -> Result<u64, String> {
    let (_, source_addr) = parse_endpoint(source)?;
    let (_, target_addr) = parse_endpoint(target)?;
    let listener = std::net::TcpListener::bind(source_addr).map_err(|e| e.to_string())?;
    let actual_source = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| source.to_string());
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let received = Arc::new(AtomicU64::new(0));
    let forwarded = Arc::new(AtomicU64::new(0));
    let stop_task = stop.clone();
    let recv_task = received.clone();
    let fwd_task = forwarded.clone();
    std::thread::spawn(move || {
        while !stop_task.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut input, _)) => {
                    let _ = input.set_nonblocking(false);
                    let recv_task = recv_task.clone();
                    let fwd_task = fwd_task.clone();
                    std::thread::spawn(move || {
                        let Ok(mut output) = std::net::TcpStream::connect(target_addr) else {
                            return;
                        };
                        let _ = output.set_nonblocking(false);
                        let mut len_buf = [0u8; 2];
                        loop {
                            if input.read_exact(&mut len_buf).is_err() {
                                break;
                            }
                            let len = u16::from_be_bytes(len_buf) as usize;
                            if len == 0 || len > 65535 {
                                break;
                            }
                            let mut packet = vec![0u8; len];
                            if input.read_exact(&mut packet).is_err() {
                                break;
                            }
                            recv_task.fetch_add(1, Ordering::Relaxed);
                            if !ssrc_ok(&packet, ssrc) {
                                continue;
                            }
                            rewrite_ssrc(&mut packet, target_ssrc);
                            if output.write_all(&len_buf).is_ok()
                                && output.write_all(&packet).is_ok()
                            {
                                fwd_task.fetch_add(1, Ordering::Relaxed);
                            } else {
                                break;
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });
    Ok(register_task(
        "tcp->tcp",
        actual_source,
        target.to_string(),
        ssrc,
        target_ssrc,
        stop,
        received,
        forwarded,
    ))
}
/// Start forwarding; endpoints accept `udp://ip:port` or `tcp://ip:port`.
pub fn start(source: &str, target: &str, ssrc: u32, target_ssrc: u32) -> Result<u64, String> {
    let (sm, _) = parse_endpoint(source)?;
    let (tm, _) = parse_endpoint(target)?;
    match (sm.as_str(), tm.as_str()) {
        ("udp", "udp") => start_udp(source, target, ssrc, target_ssrc),
        ("udp", "tcp") => start_udp_tcp(source, target, ssrc, target_ssrc),
        ("tcp", "udp") => start_tcp_udp(source, target, ssrc, target_ssrc),
        ("tcp", "tcp") => start_tcp_tcp(source, target, ssrc, target_ssrc),
        _ => Err("supported modes: udp->udp, udp->tcp, tcp->udp, tcp->tcp".to_string()),
    }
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
                "mode": t.mode,
                "source": t.source,
                "target": t.target,
                "ssrc": t.ssrc,
                "target_ssrc": t.target_ssrc,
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
