//! RTP/PS send and receive API (`/rtp/send/ps`, `/rtp/receive/ps`).
//!
//! - send: subscribe to a stream, mux FLV tags into MPEG-PS, packetize RTP/PS
//!   and send UDP datagrams to `target` (e.g. `udp://127.0.0.1:5000`).
//! - receive: bind a UDP port, reorder RTP/PS packets and publish the demuxed
//!   H.264/AAC as a live stream.
//!
//! These endpoints are intentionally small wrappers around the existing
//! GB28181 PS muxer/demuxer so PS and GB28181 share the same media path.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::net::UdpSocket;

use crate::stream::StreamManager;

struct Task {
    id: u64,
    mode: &'static str,
    stream: String,
    endpoint: String,
    stop: Arc<AtomicBool>,
    packets: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
}

fn tasks() -> &'static Mutex<HashMap<u64, Task>> {
    static TASKS: OnceLock<Mutex<HashMap<u64, Task>>> = OnceLock::new();
    TASKS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn register(
    mode: &'static str,
    stream: &str,
    endpoint: &str,
    stop: Arc<AtomicBool>,
    packets: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
) -> u64 {
    let id = next_id();
    tasks().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        Task {
            id,
            mode,
            stream: stream.to_string(),
            endpoint: endpoint.to_string(),
            stop,
            packets,
            bytes,
        },
    );
    id
}

fn remove(id: u64) {
    tasks()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
}

fn parse_endpoint(value: &str) -> Result<SocketAddr, String> {
    let addr = value.split_once("://").map(|(_, a)| a).unwrap_or(value);
    addr.parse::<SocketAddr>()
        .map_err(|_| format!("invalid endpoint (expected host:port): {value}"))
}

fn split_stream(path: &str) -> Result<(&str, &str), String> {
    path.split_once('/')
        .filter(|(a, n)| !a.is_empty() && !n.is_empty())
        .ok_or_else(|| "stream must be app/name".to_string())
}

fn task_json(t: &Task) -> Value {
    json!({
        "id": t.id,
        "mode": t.mode,
        "stream": t.stream,
        "endpoint": t.endpoint,
        "packets": t.packets.load(Ordering::Relaxed),
        "bytes": t.bytes.load(Ordering::Relaxed),
    })
}

/// List active RTP-PS tasks.
pub fn list() -> Value {
    let tasks = tasks().lock().unwrap_or_else(|e| e.into_inner());
    let data: Vec<Value> = tasks.values().map(task_json).collect();
    json!({"code":0,"data":data})
}

/// Stop one RTP-PS task by id.
pub fn stop(id: u64) -> bool {
    let tasks = tasks().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = tasks.get(&id) {
        t.stop.store(true, Ordering::Relaxed);
        return true;
    }
    false
}

/// Stop every RTP-PS task (called on server shutdown).
pub fn stop_all() {
    let tasks = tasks().lock().unwrap_or_else(|e| e.into_inner());
    for t in tasks.values() {
        t.stop.store(true, Ordering::Relaxed);
    }
}

/// Start sending `stream_path` as RTP/PS to `target`.
pub fn start_send(
    streams: Arc<StreamManager>,
    stream_path: &str,
    target: &str,
    ssrc: u32,
) -> Result<u64, String> {
    let (app, name) = split_stream(stream_path)?;
    let target_addr = parse_endpoint(target)?;
    let stream = streams
        .get(app, name)
        .ok_or_else(|| format!("stream not found: {stream_path}"))?;
    let mut reader = stream.dispatch_reader();
    let stop = Arc::new(AtomicBool::new(false));
    let packets = Arc::new(AtomicU64::new(0));
    let bytes = Arc::new(AtomicU64::new(0));
    let endpoint = format!("udp://{target_addr}");
    let stream_name = stream_path.to_string();
    let id = register(
        "send",
        &stream_name,
        &endpoint,
        stop.clone(),
        packets.clone(),
        bytes.clone(),
    );
    let stop_task = stop;
    let packets_task = packets;
    let bytes_task = bytes;
    let stream_task = stream.clone();
    tokio::spawn(async move {
        let socket = match UdpSocket::bind("0.0.0.0:0").await {
            Ok(s) => s,
            Err(e) => {
                log::warn!("rtp send {stream_name}: bind failed: {e}");
                stream_task.leave();
                remove(id);
                return;
            }
        };
        let mut mux = m7s_plugin_gb28181::ps::PsMuxer::new(ssrc);
        let mut sps: Vec<u8> = Vec::new();
        let mut pps: Vec<u8> = Vec::new();
        let mut asc: Vec<u8> = Vec::new();
        loop {
            if stop_task.load(Ordering::Relaxed) {
                break;
            }
            let tag = tokio::select! {
                tag = reader.recv() => match tag {
                    Some(t) => t,
                    None => break,
                },
                _ = tokio::time::sleep(Duration::from_millis(200)) => continue,
            };
            if tag.tag_type == 9 && tag.data.len() > 5 {
                if tag.data[1] == 0 {
                    if let Some((s, p)) = m7s_plugin_gb28181::parse_avc_config(&tag.data[5..]) {
                        sps = s;
                        pps = p;
                    }
                    continue;
                }
                if tag.data[1] != 1 {
                    continue;
                }
                let keyframe = tag.data[0] >> 4 == 1;
                let video =
                    m7s_plugin_gb28181::avcc_to_annexb(&tag.data[5..], keyframe, &sps, &pps);
                if video.is_empty() {
                    continue;
                }
                let pts = tag.timestamp.wrapping_mul(90);
                let ps = mux.pack(pts, &video, None, None);
                for p in mux.rtp(pts, &ps) {
                    match socket.send_to(&p, target_addr).await {
                        Ok(n) => {
                            packets_task.fetch_add(1, Ordering::Relaxed);
                            bytes_task.fetch_add(n as u64, Ordering::Relaxed);
                        }
                        Err(e) => {
                            log::warn!("rtp send {stream_name}: {e}");
                            stop_task.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
            } else if tag.tag_type == 8 && tag.data.len() > 2 {
                if tag.data[1] == 0 {
                    asc = tag.data[2..].to_vec();
                    continue;
                }
                if tag.data[1] != 1 || asc.is_empty() {
                    continue;
                }
                let adts = m7s_plugin_gb28181::adts_pack(&asc, &tag.data[2..]);
                let pts = tag.timestamp.wrapping_mul(90);
                let ps = mux.pack(pts, &[], Some(pts), Some(&adts));
                for p in mux.rtp(pts, &ps) {
                    match socket.send_to(&p, target_addr).await {
                        Ok(n) => {
                            packets_task.fetch_add(1, Ordering::Relaxed);
                            bytes_task.fetch_add(n as u64, Ordering::Relaxed);
                        }
                        Err(e) => {
                            log::warn!("rtp send {stream_name}: {e}");
                            stop_task.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
            }
        }
        stream_task.leave();
        remove(id);
    });
    Ok(id)
}

/// Start receiving RTP/PS on `listen` and publish into `stream_path`.
///
/// Returns the task id and the actual bound address (useful with port 0).
pub async fn start_receive(
    streams: Arc<StreamManager>,
    stream_path: &str,
    listen: &str,
    ssrc: u32,
) -> Result<(u64, SocketAddr), String> {
    let (app, name) = split_stream(stream_path)?;
    let addr = parse_endpoint(listen)?;
    let socket = UdpSocket::bind(addr)
        .await
        .map_err(|e| format!("bind {addr}: {e}"))?;
    let actual = socket.local_addr().map_err(|e| e.to_string())?;
    let stream = streams.get_or_create(app, name);
    let dyn_stream: Arc<dyn m7s_sdk::TagStream> = stream;
    let stop = Arc::new(AtomicBool::new(false));
    let packets = Arc::new(AtomicU64::new(0));
    let bytes = Arc::new(AtomicU64::new(0));
    let endpoint = format!("udp://{actual}");
    let id = register(
        "receive",
        stream_path,
        &endpoint,
        stop.clone(),
        packets.clone(),
        bytes.clone(),
    );
    let stop_task = stop;
    let packets_task = packets;
    let bytes_task = bytes;
    tokio::spawn(async move {
        let mut receiver = m7s_plugin_gb28181::PsReceiver::new();
        let mut buf = vec![0u8; 65536];
        loop {
            if stop_task.load(Ordering::Relaxed) {
                break;
            }
            let recv = tokio::select! {
                recv = socket.recv_from(&mut buf) => recv,
                _ = tokio::time::sleep(Duration::from_millis(200)) => continue,
            };
            let Ok((n, _peer)) = recv else { break };
            if n < 12 {
                continue;
            }
            if ssrc != 0 {
                let got = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
                if got != ssrc {
                    continue;
                }
            }
            receiver.push_rtp_packet(&dyn_stream, &buf[..n]);
            packets_task.fetch_add(1, Ordering::Relaxed);
            bytes_task.fetch_add(n as u64, Ordering::Relaxed);
        }
        remove(id);
    });
    Ok((id, actual))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_endpoints() {
        assert_eq!(
            parse_endpoint("udp://127.0.0.1:5000").unwrap(),
            "127.0.0.1:5000".parse::<SocketAddr>().unwrap()
        );
        assert_eq!(
            parse_endpoint("127.0.0.1:6000").unwrap(),
            "127.0.0.1:6000".parse::<SocketAddr>().unwrap()
        );
        assert!(parse_endpoint("bad").is_err());
        assert!(split_stream("live/test").is_ok());
        assert!(split_stream("live").is_err());
    }
}
