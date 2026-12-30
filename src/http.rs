//! HTTP surface: HTTP-FLV, HLS, Admin, stream API and cluster control plane.
//!
//! Layering:
//! 1. request read/parse and authentication;
//! 2. route dispatch returning serde_json values;
//! 3. streaming routes (HTTP-FLV/HLS/SSE) write the socket directly;
//! 4. response helpers at the bottom.
//!
//! Per-frame work belongs in `http_flv`/`hls`, not here.

use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};

use anyhow::Result;
use serde_json::{Value, json};
use std::io::IoSlice;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpListener;
use tokio::time::Duration;
use tokio_rustls::TlsAcceptor;

use crate::cluster::Cluster;
use crate::flv::FlvTag;
use crate::hls::HlsManager;
use crate::stream::StreamManager;
use base64::Engine;

#[derive(Clone)]
pub struct AppState {
    pub streams: Arc<StreamManager>,
    pub cluster: Arc<Cluster>,
    pub hls: Arc<HlsManager>,
    pub node_id: String,
    pub api_token: String,
}

pub async fn run(listener: TcpListener, state: AppState) -> Result<()> {
    log::info!("HTTP listening on {}", listener.local_addr()?);
    loop {
        let (socket, peer) = listener.accept().await?;
        let _ = socket.set_nodelay(true);
        let bytes = http_sndbuf();
        {
            let _ = socket2::SockRef::from(&socket).set_send_buffer_size(bytes.max(4096));
        }
        let Some(guard) = m7s_sdk::connections::try_acquire() else {
            drop(socket);
            continue;
        };
        let state = state.clone();
        tokio::spawn(async move {
            let _guard = guard;
            if let Err(e) = handle(socket, state).await {
                log::debug!("HTTP client {peer}: {e:#}");
            }
        });
    }
}

pub async fn run_tls(listener: TcpListener, state: AppState, acceptor: TlsAcceptor) -> Result<()> {
    log::info!("HTTPS listening on {}", listener.local_addr()?);
    loop {
        let (socket, peer) = listener.accept().await?;
        let _ = socket.set_nodelay(true);
        let bytes = http_sndbuf();
        {
            let _ = socket2::SockRef::from(&socket).set_send_buffer_size(bytes.max(4096));
        }
        let Some(guard) = m7s_sdk::connections::try_acquire() else {
            drop(socket);
            continue;
        };
        let state = state.clone();
        let acceptor = acceptor.clone();
        tokio::spawn(async move {
            let _guard = guard;
            match acceptor.accept(socket).await {
                Ok(stream) => {
                    if let Err(e) = handle(stream, state).await {
                        log::debug!("HTTPS client {peer}: {e:#}");
                    }
                }
                Err(e) => log::debug!("TLS handshake {peer}: {e}"),
            }
        });
    }
}

fn ws_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x82);
    let len = payload.len();
    if len < 126 {
        out.push(len as u8);
    } else if len <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

fn flv_tag_packet(tag: &FlvTag) -> Vec<u8> {
    let size = tag.data.len();
    let ts = tag.timestamp;
    let mut out = Vec::with_capacity(size + 15);
    out.push(tag.tag_type);
    out.extend_from_slice(&[(size >> 16) as u8, (size >> 8) as u8, size as u8]);
    out.extend_from_slice(&[
        (ts >> 16) as u8,
        (ts >> 8) as u8,
        ts as u8,
        (ts >> 24) as u8,
    ]);
    out.extend_from_slice(&[0, 0, 0]);
    out.extend_from_slice(&tag.data);
    out.extend_from_slice(&((size + 11) as u32).to_be_bytes());
    out
}

pub(crate) fn is_websocket_upgrade(head: &str) -> bool {
    head.to_ascii_lowercase().contains("upgrade: websocket")
}

pub(crate) async fn ws_handshake<S>(socket: &mut S, head: &str) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let key = head
        .lines()
        .find_map(|l| {
            l.strip_prefix("Sec-WebSocket-Key:")
                .or_else(|| l.strip_prefix("sec-websocket-key:"))
        })
        .unwrap_or("")
        .trim();
    let digest = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
    );
    let accept = base64::engine::general_purpose::STANDARD.encode(digest.as_ref());
    socket
        .write_all(
            format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            )
            .as_bytes(),
        )
        .await?;
    Ok(())
}

pub(crate) fn ws_text_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x81);
    let len = payload.len();
    if len < 126 {
        out.push(len as u8);
    } else if len <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

pub(crate) async fn ws_read_text<R>(reader: &mut R) -> Result<Option<String>>
where
    R: AsyncRead + Unpin,
{
    let mut head = [0u8; 2];
    reader.read_exact(&mut head).await?;
    let opcode = head[0] & 0x0f;
    let masked = head[1] & 0x80 != 0;
    let mut len = (head[1] & 0x7f) as usize;
    if len == 126 {
        let mut b = [0u8; 2];
        reader.read_exact(&mut b).await?;
        len = u16::from_be_bytes(b) as usize;
    } else if len == 127 {
        let mut b = [0u8; 8];
        reader.read_exact(&mut b).await?;
        len = u64::from_be_bytes(b) as usize;
    }
    let mut mask = [0u8; 4];
    if masked {
        reader.read_exact(&mut mask).await?;
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload).await?;
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    if opcode == 8 {
        return Ok(None);
    }
    if opcode != 1 && opcode != 2 {
        return Ok(Some(String::new()));
    }
    Ok(Some(String::from_utf8_lossy(&payload).to_string()))
}

fn ws_event_target(v: &Value) -> (String, String) {
    (
        v["session_id"].as_str().unwrap_or("").to_string(),
        v["agent_id"].as_str().unwrap_or("").to_string(),
    )
}

async fn serve_customer_ws<S>(mut socket: S, head: &str) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    ws_handshake(&mut socket, head).await?;
    socket
        .write_all(&ws_text_frame(
            br#"{"type":"connected","service":"customer-service"}"#,
        ))
        .await?;
    let (mut read_half, mut write_half) = tokio::io::split(socket);
    let mut events = crate::customer_service::subscribe();
    let writer = tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(msg) => {
                    if write_half
                        .write_all(&ws_text_frame(msg.as_bytes()))
                        .await
                        .is_err()
                        || write_half.flush().await.is_err()
                    {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
    while let Ok(Some(text)) = ws_read_text(&mut read_half).await {
        if text.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let action = v["action"].as_str().unwrap_or("");
        let (session, agent) = ws_event_target(&v);
        let _ = match action {
            "accept_call" => crate::customer_service::accept(&agent),
            "reject_call" => crate::customer_service::reject(&agent),
            "transfer_call" => crate::customer_service::transfer(
                &session,
                v["target_agent_id"].as_str().unwrap_or(""),
            ),
            "end_call" => {
                crate::customer_service::delete_session(&session);
                Ok(json!({"type":"call_ended","session_id":session}))
            }
            "mute_user" | "unmute_user" => Ok(json!({"type":action,"session_id":session})),
            _ => Ok(json!({"type":"unknown","action":action})),
        };
    }
    writer.abort();
    Ok(())
}

/// Upstream WHIP/WHEP address derived from `[webrtc] whip_bind` / `whep_bind`.
/// Wildcard binds are reached over loopback; a missing config falls back to the
/// documented defaults (8082/8081).
pub(crate) fn webrtc_upstream(push: bool) -> (String, u16) {
    let default_port = if push { 8082 } else { 8081 };
    let cfg = crate::config_value();
    let key = if push {
        "/webrtc/whip_bind"
    } else {
        "/webrtc/whep_bind"
    };
    let bind = cfg.pointer(key).and_then(|v| v.as_str()).unwrap_or("");
    let Some((host, port)) = bind.rsplit_once(':') else {
        return ("127.0.0.1".to_string(), default_port);
    };
    let port = port.trim().parse::<u16>().unwrap_or(default_port);
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    let host = if host.is_empty() || host == "0.0.0.0" || host == "::" {
        "127.0.0.1"
    } else {
        host
    };
    (host.to_string(), port)
}

async fn proxy_webrtc<S>(socket: &mut S, path: &str, head: &str, body: &str) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let (push, rest) = match path.strip_prefix("/webrtc/push/") {
        Some(rest) => (true, rest),
        None => (false, path.strip_prefix("/webrtc/pull/").unwrap_or("")),
    };
    let (host, port) = webrtc_upstream(push);
    let target_path = if push {
        format!("/whip/{rest}")
    } else {
        format!("/whep/{rest}")
    };
    let mut stream = match tokio::net::TcpStream::connect((host.as_str(), port)).await {
        Ok(s) => s,
        Err(e) => {
            return respond_text(
                socket,
                502,
                "text/plain",
                &format!("webrtc upstream unavailable: {e}"),
            )
            .await;
        }
    };
    let mut headers = String::new();
    for line in head.lines().skip(1) {
        if line.to_ascii_lowercase().starts_with("host:") {
            continue;
        }
        headers.push_str(line);
        headers.push_str("\r\n");
    }
    let request = format!("POST {target_path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{headers}\r\n{body}");
    if stream.write_all(request.as_bytes()).await.is_err() {
        return respond_text(socket, 502, "text/plain", "webrtc upstream write failed").await;
    }
    let mut response = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(15), stream.read_to_end(&mut response)).await;
    if response.is_empty() {
        return respond_text(socket, 502, "text/plain", "webrtc upstream timeout").await;
    }
    socket.write_all(&response).await?;
    socket.flush().await?;
    Ok(())
}

async fn serve_room_user_ws<S>(
    mut socket: S,
    head: &str,
    room: &str,
    user: &str,
    password: &str,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    if let Err((code, message)) = crate::room_ws::validate(room, user, password) {
        return respond_json(&mut socket, code, &json!({"code":code,"message":message})).await;
    }
    let (token, users, mut room_rx) = match crate::room_ws::join(room, user) {
        Ok(v) => v,
        Err(message) => {
            return respond_json(&mut socket, 409, &json!({"code":409,"message":message})).await;
        }
    };
    ws_handshake(&mut socket, head).await?;
    socket
        .write_all(&ws_text_frame(
            json!({"event":"joined","data":{"token":token,"userList":users}})
                .to_string()
                .as_bytes(),
        ))
        .await?;
    let (mut rd, mut wr) = tokio::io::split(socket);
    let (direct_tx, mut direct_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        loop {
            tokio::select! {
                msg = room_rx.recv() => match msg {
                    Ok(msg) => { if wr.write_all(&ws_text_frame(msg.as_bytes())).await.is_err() { break; } }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                },
                msg = direct_rx.recv() => match msg {
                    Some(msg) => { if wr.write_all(&ws_text_frame(msg.as_bytes())).await.is_err() { break; } }
                    None => break,
                }
            }
        }
    });
    while let Ok(Some(text)) = ws_read_text(&mut rd).await {
        if text == "ping" {
            let _ = direct_tx.send("pong".to_string());
        } else if !text.is_empty() {
            crate::room_ws::send(room, user, &text);
        }
    }
    crate::room_ws::leave(room, user);
    writer.abort();
    Ok(())
}

async fn serve_room_ws<S>(mut socket: S, head: &str) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    ws_handshake(&mut socket, head).await?;
    socket
        .write_all(&ws_text_frame(br#"{"type":"connected","service":"room"}"#))
        .await?;
    let (mut read_half, mut write_half) = tokio::io::split(socket);
    let mut events = crate::room_api::subscribe();
    let writer = tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(msg) => {
                    if write_half
                        .write_all(&ws_text_frame(msg.as_bytes()))
                        .await
                        .is_err()
                        || write_half.flush().await.is_err()
                    {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
    while let Ok(Some(text)) = ws_read_text(&mut read_half).await {
        if text.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let kind = v["kind"].as_str().unwrap_or("");
        let name = v["name"].as_str().unwrap_or("");
        let action = v["action"].as_str().unwrap_or("");
        let body = v.get("body").cloned().unwrap_or(Value::Null);
        let _ = crate::room_api::action(kind, name, action, &body);
    }
    writer.abort();
    Ok(())
}

async fn serve_gb_events<S>(mut socket: S, head: &str) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    ws_handshake(&mut socket, head).await?;
    socket
        .write_all(&ws_frame(br#"{"action":"connected","service":"gb28181"}"#))
        .await?;
    socket.flush().await?;
    let (mut read_half, mut write_half) = tokio::io::split(socket);
    let mut known: Vec<String> = Vec::new();
    let mut first = true;
    let mut buf = [0u8; 64];
    loop {
        tokio::select! {
            read = read_half.read(&mut buf) => {
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            _ = tokio::time::sleep(Duration::from_secs(1)) => {
                let devices = crate::gb_state()
                    .map(|s| s.devices_json())
                    .unwrap_or_else(|| json!({"devices":[]}));
                let current: Vec<String> = devices["devices"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|d| d["id"].as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut changed = first;
                for id in &current {
                    if !known.iter().any(|k| k == id) {
                        let msg = json!({"type":"deviceOnline","deviceId":id,"timestamp":crate::time::now_ms()});
                        write_half.write_all(&ws_frame(msg.to_string().as_bytes())).await?;
                        changed = true;
                    }
                }
                for id in &known {
                    if !current.iter().any(|k| k == id) {
                        let msg = json!({"type":"deviceOffline","deviceId":id,"timestamp":crate::time::now_ms()});
                        write_half.write_all(&ws_frame(msg.to_string().as_bytes())).await?;
                        changed = true;
                    }
                }
                if changed {
                    let msg = json!({"type":"catalogUpdate","data":{"channelCount":current.len()},"timestamp":crate::time::now_ms()});
                    write_half.write_all(&ws_frame(msg.to_string().as_bytes())).await?;
                    write_half.flush().await?;
                    known = current;
                    first = false;
                }
            }
        }
    }
    Ok(())
}

async fn serve_jessica<S>(socket: &mut S, state: &AppState, path: &str, head: &str) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let key = head
        .lines()
        .find_map(|l| {
            l.strip_prefix("Sec-WebSocket-Key:")
                .or_else(|| l.strip_prefix("sec-websocket-key:"))
        })
        .unwrap_or("")
        .trim();
    let digest = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
    );
    let accept = base64::engine::general_purpose::STANDARD.encode(digest.as_ref());
    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    socket.write_all(handshake.as_bytes()).await?;
    socket.flush().await?;
    let raw = path.split('?').next().unwrap_or(path);
    let (app, name) = raw.split_once('/').unwrap_or(("live", raw));
    let name = name.strip_suffix(".flv").unwrap_or(name);
    let Some(stream) = state.streams.get(app, name) else {
        return Ok(());
    };
    socket
        .write_all(&ws_frame(b"FLV\x01\x05\x00\x00\x00\x09"))
        .await?;
    for tag in stream.cache_snapshot_all() {
        socket.write_all(&ws_frame(&flv_tag_packet(&tag))).await?;
    }
    let (snapshot, mut rx) = stream.subscribe();
    for tag in snapshot {
        socket.write_all(&ws_frame(&flv_tag_packet(&tag))).await?;
    }
    socket.flush().await?;
    loop {
        let tag = match rx.recv().await {
            Ok(tag) => tag,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => break,
        };
        if socket
            .write_all(&ws_frame(&flv_tag_packet(&tag)))
            .await
            .is_err()
        {
            break;
        }
        if socket.flush().await.is_err() {
            break;
        }
    }
    stream.leave();
    Ok(())
}

async fn serve_extract_gop<S>(
    socket: &mut S,
    state: &AppState,
    path: &str,
    name: &str,
) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let raw = path.split('?').next().unwrap_or(path);
    let raw = raw
        .strip_suffix(".fmp4")
        .or_else(|| raw.strip_suffix(".mp4"))
        .unwrap_or(raw);
    let (app, stream_name) = raw.split_once('/').unwrap_or(("live", raw));
    let Some(stream) = state.streams.get(app, stream_name) else {
        return respond_text(socket, 404, "text/plain", "stream not found").await;
    };
    let tags = stream.cache_snapshot_all();
    let key = tags
        .iter()
        .rposition(|t| {
            t.tag_type == 9
                && t.data
                    .first()
                    .is_some_and(|b| *b & 0x80 != 0 || *b >> 4 == 1)
        })
        .unwrap_or(0);
    let mut slice: Vec<m7s_codec::FlvTag> = tags
        .iter()
        .filter(|t| {
            (t.tag_type == 9 || t.tag_type == 8)
                && t.data.len() > 1
                && (t.data[1] == 0 || (t.data[0] & 0x80 != 0 && t.data[0] & 1 == 0))
        })
        .map(|t| m7s_codec::FlvTag::new(t.tag_type, t.timestamp, t.data.clone()))
        .collect();
    slice.extend(
        tags[key..]
            .iter()
            .map(|t| m7s_codec::FlvTag::new(t.tag_type, t.timestamp, t.data.clone())),
    );
    let Some((init, segs)) = crate::fmp4::pack_all(&slice) else {
        return respond_text(socket, 404, "text/plain", "no video").await;
    };
    let mut data = init;
    for seg in segs {
        data.extend_from_slice(&seg.data);
    }
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        data.len()
    );
    socket.write_all(header.as_bytes()).await?;
    socket.write_all(&data).await?;
    Ok(())
}

async fn serve_download<S>(socket: &mut S, path: &str) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let path = path.split('?').next().unwrap_or(path);
    let (stem, ext) = match path.rsplit_once('.') {
        Some((stem, ext)) => (stem, ext.to_ascii_lowercase()),
        None => (path, String::new()),
    };
    let kind = match ext.as_str() {
        "flv" => "flv",
        "ts" => "ts",
        "mp4" => "mp4",
        "m4s" | "fmp4" => "fmp4",
        _ => "",
    };
    if kind.is_empty() {
        return respond_text(socket, 400, "text/plain", "unsupported download type").await;
    }
    let Some(db) = crate::meta_db::global() else {
        return respond_text(socket, 404, "text/plain", "no database").await;
    };
    let records = db.list_records().unwrap_or_default();
    let row = records
        .into_iter()
        .filter(|r| r.1 == stem && r.3 == kind)
        .max_by_key(|r| r.4);
    let Some(row) = row else {
        return respond_text(socket, 404, "text/plain", "no recording").await;
    };
    let data = match tokio::fs::read(&row.2).await {
        Ok(data) => data,
        Err(_) => return respond_text(socket, 404, "text/plain", "file missing").await,
    };
    let ctype = match kind {
        "flv" => "video/x-flv",
        "ts" => "video/mp2t",
        _ => "video/mp4",
    };
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"{}\"\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        data.len(),
        row.2.rsplit(['/', '\\']).next().unwrap_or("record")
    );
    socket.write_all(header.as_bytes()).await?;
    socket.write_all(&data).await?;
    Ok(())
}

async fn serve_snap<S>(socket: &mut S, path: &str) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let (app, name) = path.split_once('/').unwrap_or(("live", path));
    match crate::snap::capture(app, name).await {
        Ok(file) => match tokio::fs::read(&file).await {
            Ok(data) => {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
                    data.len()
                );
                socket.write_all(header.as_bytes()).await?;
                socket.write_all(&data).await?;
                Ok(())
            }
            Err(e) => respond_text(socket, 500, "text/plain", &e.to_string()).await,
        },
        Err(e) => respond_text(socket, 500, "text/plain", &e).await,
    }
}

async fn serve_track_sse<S>(socket: &mut S, state: &AppState, path: &str, video: bool) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let (app, name) = path.split_once('/').unwrap_or(("live", path));
    let Some(stream) = state.streams.get(app, name) else {
        socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(());
    };
    socket
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        )
        .await?;
    let (_snapshot, mut rx) = stream.subscribe();
    let mut sequence = 0u64;
    loop {
        let tag = match rx.recv().await {
            Ok(tag) => tag,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => break,
        };
        let want = if video { 9 } else { 8 };
        if tag.tag_type != want || tag.data.is_empty() {
            continue;
        }
        sequence += 1;
        let hex: String = tag.data.iter().map(|b| format!("{b:02x}")).collect();
        let payload = json!({
            "sequence": sequence,
            "timestamp": tag.timestamp,
            "keyFrame": video && tag.data[0] >> 4 == 1,
            "wrap": [{"timestamp": tag.timestamp, "size": tag.data.len(), "data": hex}],
        });
        let frame = format!("data: {payload}\n\n");
        if socket.write_all(frame.as_bytes()).await.is_err() {
            break;
        }
        if socket.flush().await.is_err() {
            break;
        }
    }
    Ok(())
}

async fn forward_mcp(body: &str) -> Result<String, String> {
    let port = std::env::var("M7S_HTTP_PORT").unwrap_or_else(|_| "8180".to_string());
    let addr = format!("127.0.0.1:{port}");
    let mut stream = tokio::net::TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("connect {addr}: {e}"))?;
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .await
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf);
    let pos = text
        .find("\r\n\r\n")
        .ok_or_else(|| "bad MCP response".to_string())?;
    Ok(text[pos + 4..].to_string())
}
static MCP_SSE: OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, tokio::sync::mpsc::UnboundedSender<String>>>,
> = OnceLock::new();

fn mcp_sse_sessions() -> &'static std::sync::Mutex<
    std::collections::HashMap<String, tokio::sync::mpsc::UnboundedSender<String>>,
> {
    MCP_SSE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

async fn serve_mcp_sse<S>(socket: &mut S) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let id = format!("{}-{}", crate::time::now_ms(), std::process::id());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    mcp_sse_sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.clone(), tx);
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n";

    socket.write_all(head.as_bytes()).await?;
    let endpoint = format!("event: endpoint\ndata: /mcp/message?sessionId={id}\n\n");
    socket.write_all(endpoint.as_bytes()).await?;
    socket.flush().await?;
    loop {
        match tokio::time::timeout(Duration::from_secs(15), rx.recv()).await {
            Ok(Some(msg)) => {
                let frame = format!("event: message\ndata: {msg}\n\n");
                if socket.write_all(frame.as_bytes()).await.is_err()
                    || socket.flush().await.is_err()
                {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => {
                if socket.write_all(b": ping\n\n").await.is_err() || socket.flush().await.is_err() {
                    break;
                }
            }
        }
    }
    mcp_sse_sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    Ok(())
}
/// Resolve the caller from admin token / JWT / tenant token (query token,
/// `Authorization: Bearer`, or `X-API-Token`). Shared by `handle_inner` and the
/// HTTP-FLV fast path so authenticated FLV/WS viewers keep identical auth
/// semantics without constructing the large full-router future.
fn resolve_auth(state: &AppState, request: &str) -> (bool, String, String) {
    let jwt_secret = std::env::var("M7S_JWT_SECRET").unwrap_or_default();
    let mut authorized = state.api_token.is_empty() && jwt_secret.is_empty();
    let mut caller = "anonymous".to_string();
    let mut role = if authorized {
        "admin".to_string()
    } else {
        "viewer".to_string()
    };
    if !authorized {
        if let Some(target) = request
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
        {
            if let Some(q) = target.split_once('?').map(|(_, q)| q) {
                if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("token=")) {
                    if v == state.api_token {
                        authorized = true;
                        caller = "api-token".to_string();
                        role = "admin".to_string();
                    } else if let Some(t) = crate::tenant::by_token(v) {
                        authorized = true;
                        caller = t.name;
                        role = "tenant".to_string();
                    }
                }
            }
        }
    }
    if !authorized {
        for line in request.lines().skip(1) {
            if let Some(v) = line.strip_prefix("Authorization: Bearer ") {
                let v = v.trim();
                if v == state.api_token {
                    authorized = true;
                    caller = "api-token".to_string();
                    role = "admin".to_string();
                    break;
                }
                if let Some(t) = crate::tenant::by_token(v) {
                    authorized = true;
                    caller = t.name;
                    role = "tenant".to_string();
                    break;
                }
                if !jwt_secret.is_empty() {
                    if let Some(claims) = crate::auth::verify(&jwt_secret, v) {
                        authorized = true;
                        caller = claims.sub;
                        role = claims.role;
                        break;
                    }
                }
            } else if let Some(v) = line.strip_prefix("X-API-Token: ") {
                if v.trim() == state.api_token {
                    authorized = true;
                    caller = "api-token".to_string();
                    role = "admin".to_string();
                    break;
                }
                if let Some(t) = crate::tenant::by_token(v.trim()) {
                    authorized = true;
                    caller = t.name;
                    role = "tenant".to_string();
                    break;
                }
            }
        }
    }
    (authorized, caller, role)
}

/// Socket wrapper that replays already-read request bytes before delegating.
/// Lets the connection dispatcher peek the request line for the HTTP-FLV fast
/// path and still hand unusual requests to the full router unchanged.
struct ReplayStream<S> {
    prefix: Vec<u8>,
    pos: usize,
    inner: S,
}

impl<S: AsyncRead + Unpin> AsyncRead for ReplayStream<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.pos < this.prefix.len() {
            let n = (this.prefix.len() - this.pos).min(buf.remaining());
            buf.put_slice(&this.prefix[this.pos..this.pos + n]);
            this.pos += n;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for ReplayStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// Connection entry point. The full router `handle_inner` is ~77 KB as an async
/// future; reading the request line here and dispatching HTTP-FLV / WS-FLV
/// directly to the smaller `http_flv` futures avoids allocating that state for
/// every viewer (including authenticated/tenant viewers) during connection
/// storms. All other routes are replayed to `handle_inner`.
async fn handle<S>(mut socket: S, state: AppState) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // Request heads are typically <1 KB: keep both the heap buffer and the
    // stack scratch small so the connection future stays compact (4 KB scratch
    // previously contributed ~4 KB to every in-flight handler future).
    let mut prefix: Vec<u8> = Vec::with_capacity(512);
    let mut chunk = [0u8; 1024];
    while prefix.len() < 16 * 1024 {
        let n = socket.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        prefix.extend_from_slice(&chunk[..n]);
        if prefix.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    if prefix.is_empty() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&prefix);
    let first = text.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or(target);
    if method == "GET" {
        if let Some((app, name)) = parse_flv_path(path) {
            if let Some(key) = crate::signed_auth::subscribe_key() {
                if !crate::signed_auth::check_query(&key, &format!("{app}/{name}"), target) {
                    return Box::pin(respond_json(
                        &mut socket,
                        403,
                        &json!({"code":403,"message":"invalid subscribe signature"}),
                    ))
                    .await;
                }
            }
            // Same role/tenant checks as `handle_inner` (shared resolve_auth).
            let (_authorized, caller, role) = resolve_auth(&state, &text);
            if role == "tenant" {
                if app != caller {
                    return Box::pin(respond_json(
                        &mut socket,
                        403,
                        &json!({"code":403,"message":"tenant stream isolation"}),
                    ))
                    .await;
                }
                if let Some(t) = crate::tenant::get(&caller) {
                    let viewers: usize = state
                        .streams
                        .list()
                        .iter()
                        .filter(|s| s["app"].as_str() == Some(caller.as_str()))
                        .map(|s| s["subscribers"].as_u64().unwrap_or(0) as usize)
                        .sum();
                    if viewers >= t.max_viewers {
                        return Box::pin(respond_json(
                            &mut socket,
                            429,
                            &json!({"code":429,"message":"tenant viewer quota"}),
                        ))
                        .await;
                    }
                }
            }
            if is_websocket_upgrade(&text) {
                return Box::pin(crate::http_flv::serve_ws(
                    socket, &state, &app, &name, &text,
                ))
                .await;
            }
            let start = target
                .split_once('?')
                .and_then(|(_, q)| {
                    q.split('&').find_map(|kv| {
                        kv.strip_prefix("start=")
                            .or_else(|| kv.strip_prefix("seek="))
                    })
                })
                .and_then(|v| v.parse::<u32>().ok());
            let speed = target
                .split_once('?')
                .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("speed=")))
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| *v > 0.05 && *v <= 8.0);
            return Box::pin(crate::http_flv::serve(
                socket, state, &app, &name, start, speed,
            ))
            .await;
        }
    }
    let replay = ReplayStream {
        prefix,
        pos: 0,
        inner: socket,
    };
    Box::pin(handle_inner(replay, state)).await
}

async fn handle_inner<S>(mut socket: S, state: AppState) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut buf = vec![0u8; 16 * 1024];
    let mut used = 0;
    loop {
        let n = socket.read(&mut buf[used..]).await?;
        if n == 0 {
            return Ok(());
        }
        used += n;
        if buf[..used].windows(4).any(|w| w == b"\r\n\r\n") || used == buf.len() {
            break;
        }
    }
    let header_end = buf[..used]
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| p + 4)
        .unwrap_or(used);
    let head_text = String::from_utf8_lossy(&buf[..header_end]);
    let content_len = head_text
        .lines()
        .skip(1)
        .find_map(|l| {
            let (name, value) = l.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    let need = (header_end + content_len).min(buf.len());
    while used < need && used < buf.len() {
        let n = socket.read(&mut buf[used..]).await?;
        if n == 0 {
            break;
        }
        used += n;
    }
    let request = String::from_utf8_lossy(&buf[..used]);
    let (head, request_body) = request
        .split_once("\r\n\r\n")
        .unwrap_or((request.as_ref(), ""));
    let mut lines = head.lines();
    let line = lines.next().unwrap_or("");
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let mut target = parts.next().unwrap_or("/").to_string();
    if !matches!(method, "GET" | "POST" | "PUT" | "DELETE") {
        socket
            .write_all(
                b"HTTP/1.1 405 Method Not Allowed\r\nAllow: GET, POST, PUT, DELETE\r\nContent-Type: text/plain\r\nContent-Length: 18\r\nConnection: close\r\n\r\nmethod not allowed",
            )
            .await?;
        return Ok(());
    }
    let mut path = target.split('?').next().unwrap_or(&target).to_string();
    if let Some(rest) = path.strip_prefix("/api/record/start/") {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        target = format!(
            "/api/record/start?stream={rest}{}",
            if q.is_empty() {
                String::new()
            } else {
                format!("&{q}")
            }
        );
    }
    if let Some(rest) = path.strip_prefix("/api/record/stop/") {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        target = format!(
            "/api/record/stop?id={rest}{}",
            if q.is_empty() {
                String::new()
            } else {
                format!("&{q}")
            }
        );
    }
    path = target.split('?').next().unwrap_or(&target).to_string();
    let compat_path = path.starts_with("/api")
        || path.starts_with("/gb28181/api")
        || path.starts_with("/monitor/api")
        || path.starts_with("/debug/api")
        || path.starts_with("/stress/api")
        || path.starts_with("/cluster/api")
        || path.starts_with("/crontab/api")
        || path.starts_with("/sei/")
        || path.starts_with("/rtsp/api")
        || path.starts_with("/rtp/")
        || path.contains("/api/secret/");
    if compat_path {
        // ---- Apifox v5 compatibility aliases (path-style -> query-style) ----
        let compat = serde_json::from_str::<serde_json::Value>(request_body).unwrap_or_default();
        let compat_q = target
            .split_once('?')
            .map(|(_, q)| q.to_string())
            .unwrap_or_default();
        let compat_arg = |name: &str| -> String {
            compat_q
                .as_str()
                .split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
                .map(str::to_string)
                .or_else(|| compat[name].as_str().map(str::to_string))
                .or_else(|| compat[name].as_u64().map(|v| v.to_string()))
                .unwrap_or_default()
        };
        if let Some(rest) = path.strip_prefix("/api/subscribers/") {
            let key = rest.split('?').next().unwrap_or(rest);
            let info = state
                .streams
                .list()
                .into_iter()
                .find(|s| s["key"].as_str() == Some(key))
                .unwrap_or_else(|| json!({"key":key,"subscribers":0}));
            return respond_json(&mut socket, 200, &json!({"code":0,"data":info})).await;
        }
        for (prefix, video) in [
            ("/api/videotrack/snap/", true),
            ("/api/audiotrack/snap/", false),
        ] {
            if let Some(rest) = path.strip_prefix(prefix) {
                let key = rest.split('?').next().unwrap_or(rest);
                let (app, name) = key.split_once('/').unwrap_or(("", ""));
                let Some(stream) = state.streams.get(app, name) else {
                    return respond_json(
                        &mut socket,
                        404,
                        &json!({"code":404,"message":"stream not found"}),
                    )
                    .await;
                };
                let tag = stream.cache_snapshot_all().into_iter().rev().find(|t| {
                    if video {
                        t.tag_type == 9
                    } else {
                        t.tag_type == 8
                    }
                });
                let data = tag.map(|t| {
                    json!({
                        "timestamp": t.timestamp,
                        "bytes": t.data.len(),
                        "data": base64::engine::general_purpose::STANDARD.encode(&t.data),
                    })
                });
                return respond_json(&mut socket, 200, &json!({"code":0,"data":data})).await;
            }
        }
        if let Some(rest) = path.strip_prefix("/api/subscribe/stop/") {
            let id = rest
                .split('/')
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"stopped":state.streams.stop_session(id)}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/api/subscribe/change/") {
            let mut parts = rest.split('/');
            let id = parts
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let stream = parts.collect::<Vec<_>>().join("/");
            let stopped = state.streams.stop_session(id);
            return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"changed":stopped,"id":id,"stream":stream,"note":"re-subscribe to switch stream"}),
        )
        .await;
        }
        if path == "/api/proxy/pull/add" || path == "/api/proxy/pull/update" {
            let stream = compat_arg("stream");
            let url = compat_arg("url");
            let (app, name) = stream.split_once('/').unwrap_or(("", ""));
            if app.is_empty() || url.is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"stream=app/name and url required"}),
                )
                .await;
            }
            if path == "/api/proxy/pull/update" {
                let id = compat_arg("id").parse().unwrap_or(0);
                let _ = crate::pull_proxy::stop(id, &state.streams);
            }
            let id = crate::pull_proxy::start(
                state.streams.clone(),
                app.to_string(),
                name.to_string(),
                url,
                compat["record"].as_bool().unwrap_or(false),
                compat["idleSecs"].as_u64().unwrap_or(0),
            );
            return respond_json(&mut socket, 200, &json!({"code":0,"id":id})).await;
        }
        if let Some(rest) = path.strip_prefix("/api/proxy/pull/remove/") {
            let id = rest.parse().unwrap_or(0);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"stopped":crate::pull_proxy::stop(id, &state.streams)}),
            )
            .await;
        }
        if path == "/api/proxy/pull/batch/add" || path == "/api/proxy/pull/batch/remove" {
            let items = compat
                .as_array()
                .or_else(|| compat["list"].as_array())
                .cloned()
                .unwrap_or_default();
            let mut data = Vec::new();
            for item in items {
                if path.ends_with("/remove") {
                    let id = item["id"].as_u64().unwrap_or(0);
                    data.push(
                        json!({"id":id,"stopped":crate::pull_proxy::stop(id, &state.streams)}),
                    );
                } else {
                    let stream = item["stream"].as_str().unwrap_or("");
                    let url = item["url"].as_str().unwrap_or("");
                    let (app, name) = stream.split_once('/').unwrap_or(("", ""));
                    if app.is_empty() || url.is_empty() {
                        data.push(json!({"stream":stream,"error":"stream/url required"}));
                        continue;
                    }
                    let id = crate::pull_proxy::start(
                        state.streams.clone(),
                        app.to_string(),
                        name.to_string(),
                        url.to_string(),
                        item["record"].as_bool().unwrap_or(false),
                        0,
                    );
                    data.push(json!({"id":id,"stream":stream}));
                }
            }
            return respond_json(&mut socket, 200, &json!({"code":0,"data":data})).await;
        }
        if path == "/api/task/tree" {
            return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"tree":state.streams.list(),"proxies":crate::pull_proxy::list()}}),
        )
        .await;
        }
        if let Some(rest) = path.strip_prefix("/api/task/stop/") {
            let id = rest.parse().unwrap_or(0);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"stopped":crate::pull_proxy::stop(id, &state.streams)}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/api/task/restart/") {
            let id = rest.parse().unwrap_or(0);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"restarted":crate::pull_proxy::get(id).is_some()}),
            )
            .await;
        }
        if path == "/api/config/file" {
            path = "/api/config/yaml/all".to_string();
        }
        if let Some(rest) = path.strip_prefix("/api/config/get/") {
            path = format!("/api/config/json/{rest}");
        }
        if path == "/api/config/file/update" {
            if method != "POST" {
                return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
            }
            let Some(config_path) = crate::config::reload_path() else {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"config path not registered"}),
                )
                .await;
            };
            let raw = request_body.trim();
            let content = if raw.starts_with('{') {
                serde_json::from_str::<serde_json::Value>(raw)
                    .ok()
                    .and_then(|v| {
                        v["content"]
                            .as_str()
                            .or_else(|| v["toml"].as_str())
                            .or_else(|| v["yaml"].as_str())
                            .map(str::to_string)
                    })
                    .unwrap_or_default()
            } else {
                raw.to_string()
            };
            if content.trim().is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"config content required"}),
                )
                .await;
            }
            let temp = config_path.with_extension("toml.update");
            if let Err(e) = std::fs::write(&temp, &content) {
                return respond_json(
                    &mut socket,
                    500,
                    &json!({"code":500,"message":format!("write temp: {e}")}),
                )
                .await;
            }
            if let Err(e) = crate::config::Config::load(&temp) {
                let _ = std::fs::remove_file(&temp);
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":format!("invalid config: {e}")}),
                )
                .await;
            }
            let write = std::fs::copy(&temp, &config_path)
                .and_then(|_| std::fs::remove_file(&temp))
                .map_err(anyhow::Error::from)
                .and_then(|_| crate::config::reload().map(|_| ()));
            return match write {
                Ok(()) => {
                    respond_json(
                        &mut socket,
                        200,
                        &json!({"code":0,"path":config_path.display().to_string(),"reloaded":true}),
                    )
                    .await
                }
                Err(e) => {
                    respond_json(
                        &mut socket,
                        500,
                        &json!({"code":500,"message":format!("apply: {e}")}),
                    )
                    .await
                }
            };
        }
        if let Some(rest) = path.strip_prefix("/api/stream/speed/") {
            let key = rest.split('?').next().unwrap_or(rest);
            let (app, name) = key.split_once('/').unwrap_or(("", ""));
            let speed = compat["speed"]
                .as_f64()
                .or_else(|| compat_arg("speed").parse().ok());
            let Some(stream) = state.streams.get(app, name) else {
                return respond_json(
                    &mut socket,
                    404,
                    &json!({"code":404,"message":"stream not found"}),
                )
                .await;
            };
            let Some(speed) = speed else {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"speed required"}),
                )
                .await;
            };
            stream.set_speed(speed);
            return respond_json(&mut socket, 200, &json!({"code":0,"speed":stream.speed()})).await;
        }
        if let Some(rest) = path.strip_prefix("/api/stream/seek/") {
            let key = rest.split('?').next().unwrap_or(rest);
            return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"stream":key,"position":compat_arg("position").parse::<u64>().unwrap_or(0)}),
        )
        .await;
        }
        if let Some(rest) = path.strip_prefix("/api/stream/position/sse/") {
            let key = rest.split('?').next().unwrap_or(rest);
            let info = state
                .streams
                .list()
                .into_iter()
                .find(|s| s["key"].as_str() == Some(key))
                .unwrap_or_else(|| json!({"key":key}));
            return respond_json(&mut socket, 200, &json!({"code":0,"data":info})).await;
        }
        if path == "/api/stream/pull" {
            let stream = compat_arg("stream");
            let url = compat_arg("url");
            let (app, name) = stream.split_once('/').unwrap_or(("", ""));
            if app.is_empty() || url.is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"stream=app/name and url required"}),
                )
                .await;
            }
            let streams = state.streams.clone();
            let (app, name) = (app.to_string(), name.to_string());
            let pull_url = url.clone();
            tokio::spawn(async move {
                if let Err(e) = crate::rtsp_pull::pull(&pull_url, streams, &app, &name).await {
                    log::warn!("stream pull {pull_url}: {e:#}");
                }
            });
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"stream":stream,"url":url}),
            )
            .await;
        }
        if path == "/api/auth/login" {
            path = "/api/login".to_string();
            target = format!("/api/login?{}", request_body);
        }
        if path == "/api/auth/apptoken" {
            let secret = std::env::var("M7S_JWT_SECRET").unwrap_or_default();
            if secret.is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"M7S_JWT_SECRET not configured"}),
                )
                .await;
            }
            let subject = compat["username"].as_str().unwrap_or("app");
            let token = crate::auth::issue_with_role(&secret, subject, "app", 3600);
            return respond_json(&mut socket, 200, &json!({"code":0,"token":token})).await;
        }
        if path == "/api/arming/set" {
            let armed = compat["armed"].as_bool().unwrap_or(true);
            path = "/api/alarm/arming".to_string();
            target = format!("/api/alarm/arming?armed={armed}");
        }
        let record_delete = path.strip_prefix("/api/record/").and_then(|rest| {
            rest.split_once("/delete/")
                .map(|(a, b)| (a.to_string(), b.to_string()))
        });
        if let Some((typ, pathpart)) = record_delete {
            path = "/api/record/delete".to_string();
            target = format!("/api/record/delete?path=data/{typ}/{pathpart}");
        }
        if path.starts_with('/')
            && !path.starts_with("/api/")
            && let Some(pos) = path.find("/api/secret/")
        {
            let suffix = path[pos..].to_string();
            path = suffix;
        }
        if path == "/api/stream/position/sse" {
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":state.streams.list()}),
            )
            .await;
        }
        if path == "/monitor/api/session/list" {
            return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"sessions":state.streams.sessions_json(),"streams":state.streams.list()}}),
        )
        .await;
        }
        if path.starts_with("/monitor/api/search/task/") {
            return respond_json(&mut socket, 200, &json!({"code":0,"data":[]})).await;
        }
        if path == "/debug/api/heap" {
            let list = state.streams.list();
            let bytes: u64 = list.iter().filter_map(|s| s["bytes"].as_u64()).sum();
            return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"streams":list.len(),"bytes":bytes,"rss_note":"process RSS via /api/sysinfo"}}),
        )
        .await;
        }
        if path == "/debug/api/heap/graph" {
            let mut dot = String::from("digraph m7s {\n");
            for s in state.streams.list() {
                dot.push_str(&format!(
                    "  \"{}\" [label=\"{}\"];\n",
                    s["key"].as_str().unwrap_or(""),
                    s["key"].as_str().unwrap_or("")
                ));
            }
            dot.push_str("}\n");
            return respond_text(&mut socket, 200, "text/vnd.graphviz", &dot).await;
        }
        if path == "/debug/api/tcpdump" {
            // Bounded on-demand packet capture via the host `tcpdump` binary
            // (admin only). Query: iface, packets (1..5000), duration (1..30 s),
            // snaplen, filter; `format=json` returns base64, default returns pcap.
            let (authorized, _caller, role) = resolve_auth(&state, &request);
            if !authorized || role != "admin" {
                return respond_json(
                    &mut socket,
                    403,
                    &json!({"code":403,"message":"tcpdump requires admin role"}),
                )
                .await;
            }
            let q = target
                .split_once('?')
                .map(|(_, q)| q)
                .unwrap_or("")
                .to_string();
            let as_json = q.split('&').any(|kv| kv == "format=json");
            let req = crate::tcpdump::CaptureRequest::from_query(&q);
            let iface = req.iface.clone();
            let duration_secs = req.duration_secs;
            let (data, packets, status) =
                tokio::task::spawn_blocking(move || crate::tcpdump::capture(&req))
                    .await
                    .unwrap_or_else(|e| (format!("tcpdump task failed: {e}").into_bytes(), 0, 500));
            if status != 200 {
                return respond_json(
                    &mut socket,
                    status,
                    &json!({"code":status,"message":String::from_utf8_lossy(&data),"packets":0}),
                )
                .await;
            }
            if as_json {
                const B64: &[u8; 64] =
                    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
                for chunk in data.chunks(3) {
                    let b = [
                        chunk[0],
                        *chunk.get(1).unwrap_or(&0),
                        *chunk.get(2).unwrap_or(&0),
                    ];
                    out.push(B64[(b[0] >> 2) as usize] as char);
                    out.push(B64[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
                    out.push(if chunk.len() > 1 {
                        B64[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
                    } else {
                        '='
                    });
                    out.push(if chunk.len() > 2 {
                        B64[(b[2] & 63) as usize] as char
                    } else {
                        '='
                    });
                }
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"packets":packets,"bytes":data.len(),"format":"pcap","base64":out,"interface":iface,"duration_secs":duration_secs}}),
                )
                .await;
            }
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.tcpdump.pcap\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"m7s-capture.pcap\"\r\nX-Pcap-Packets: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
                data.len(),
                packets
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&data).await;
            let _ = socket.flush().await;
            return Ok(());
        }
        if path == "/stress/api/count" {
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":crate::stress_api::counts()}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/stress/api/") {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let arg = |name: &str| {
                q.split('&')
                    .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
                    .map(str::to_string)
            };
            if rest == "status" {
                return respond_json(&mut socket, 200, &crate::stress_api::status()).await;
            }
            if rest == "stop/push" {
                let stopped = crate::stress_api::stop_push();
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"stopped":stopped,"counts":crate::stress_api::counts()}),
                )
                .await;
            }
            if rest == "stop/pull" {
                let stopped = crate::stress_api::stop_pull();
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"stopped":stopped,"counts":crate::stress_api::counts()}),
                )
                .await;
            }
            if let Some(rest) = rest.strip_prefix("push/") {
                let (protocol, count) = rest.split_once('/').unwrap_or((rest, "0"));
                let count = count.parse::<usize>().unwrap_or(0);
                let prefix = arg("prefix");
                return match crate::stress_api::start_push(
                    state.streams.clone(),
                    protocol,
                    count,
                    prefix.as_deref(),
                ) {
                    Ok(n) => {
                        respond_json(
                            &mut socket,
                            200,
                            &json!({"code":0,"protocol":protocol,"started":n,
                                    "counts":crate::stress_api::counts()}),
                        )
                        .await
                    }
                    Err(e) => {
                        respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await
                    }
                };
            }
            if let Some(rest) = rest.strip_prefix("pull/") {
                let (protocol, count) = rest.split_once('/').unwrap_or((rest, "0"));
                let count = count.parse::<usize>().unwrap_or(0);
                let url = arg("url");
                let stream = arg("stream");
                return match crate::stress_api::start_pull(
                    protocol,
                    count,
                    url.as_deref(),
                    stream.as_deref(),
                ) {
                    Ok(n) => {
                        respond_json(
                            &mut socket,
                            200,
                            &json!({"code":0,"protocol":protocol,"started":n,
                                    "counts":crate::stress_api::counts()}),
                        )
                        .await
                    }
                    Err(e) => {
                        respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await
                    }
                };
            }
            return respond_json(
                &mut socket,
                404,
                &json!({"code":404,"message":"unknown stress action"}),
            )
            .await;
        }
        if path == "/cluster/api/status" {
            return respond_json(&mut socket, 200, &state.cluster.status_json()).await;
        }
        if path == "/cluster/api/nodes" {
            return respond_json(&mut socket, 200, &state.cluster.servers_json()).await;
        }
        if path == "/crontab/api/status" {
            return respond_json(&mut socket, 200, &m7s_plugin_crontab::retry_stats()).await;
        }
        if let Some(rest) = path.strip_prefix("/sei/api/insert/") {
            let stream = rest.split('?').next().unwrap_or(rest).to_string();
            let text = compat["text"]
                .as_str()
                .or_else(|| compat["data"].as_str())
                .unwrap_or("");
            let text_enc: String = text
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect();
            path = "/api/sei".to_string();
            target = format!("/api/sei?stream={stream}&text={text_enc}");
        }
        if let Some(rest) = path.strip_prefix("/rtsp/api/playback/speed/") {
            let stream = rest.split('?').next().unwrap_or(rest);
            let (app, name) = stream.split_once('/').unwrap_or(("", ""));
            let speed = compat["speed"].as_f64().unwrap_or(1.0);
            if let Some(s) = state.streams.get(app, name) {
                s.set_speed(speed);
            }
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"stream":stream,"speed":speed}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/api/record/") {
            if let Some((typ, stream)) = rest.split_once("/event/list/") {
                let _ = typ;
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"stream":stream,"data":{"list":[]}}),
                )
                .await;
            }
        }
        // ---- Apifox v5 GB28181 management compatibility ----
        let gb_json = |path: &str| -> String {
            let rest = path.strip_prefix("/gb28181/api/").unwrap_or(path);
            rest.to_string()
        };
        if path == "/gb28181/api/list" {
            let Some(s) = crate::gb_state() else {
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"list":[],"total":0}}),
                )
                .await;
            };
            let all = s.devices_json()["devices"].clone();
            let page = compat_arg("page").parse::<usize>().unwrap_or(1).max(1);
            let size = compat_arg("pageSize").parse::<usize>().unwrap_or(20).max(1);
            let list: Vec<Value> = all
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .skip((page - 1) * size)
                .take(size)
                .collect();
            return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"list":list,"total":all.as_array().map(Vec::len).unwrap_or(0),"page":page,"pageSize":size}}),
        )
        .await;
        }
        if path == "/gb28181/api/platform/list" {
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":{"list":crate::gb_compat::platforms()}}),
            )
            .await;
        }
        if path == "/gb28181/api/platform/add" {
            let mut v = compat.clone();
            if v.is_null() {
                v = json!({});
            }
            let out = crate::gb_compat::add_platform(v);
            return respond_json(&mut socket, 200, &json!({"code":0,"data":out})).await;
        }
        if path == "/gb28181/api/platform/update" {
            return match crate::gb_compat::update_platform(compat.clone()) {
                Some(v) => respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await,
                None => {
                    respond_json(
                        &mut socket,
                        404,
                        &json!({"code":404,"message":"platform not found"}),
                    )
                    .await
                }
            };
        }
        if path == "/gb28181/api/platform/channel/add" {
            let platform = compat_arg("platformId");
            let channel = compat["channel"].clone();
            let channel = if channel.is_null() {
                compat.clone()
            } else {
                channel
            };
            let out = crate::gb_compat::add_platform_channel(&platform, channel);
            return respond_json(&mut socket, 200, &json!({"code":0,"data":out})).await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/platform/") {
            if let Some(id) = rest.strip_suffix("/channels") {
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"list":crate::gb_compat::platform_channels(id)}}),
                )
                .await;
            }
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/devices/") {
            if let Some(id) = rest.strip_suffix("/channels") {
                let s = crate::gb_state();
                let all = s
                    .map(|s| s.catalog_channels())
                    .unwrap_or_else(|| json!({"channels":[]}));
                return respond_json(&mut socket, 200, &json!({"code":0,"device":id,"data":all}))
                    .await;
            }
            if let Some(id) = rest.strip_suffix("/sync") {
                if method != "POST" {
                    return respond_text(&mut socket, 405, "text/plain", "method not allowed")
                        .await;
                }
                return match crate::gb_state() {
                    Some(s) => match s.send_catalog(id, "1").await {
                        Ok(()) => {
                            respond_json(&mut socket, 200, &json!({"code":0,"device":id})).await
                        }
                        Err(e) => {
                            respond_json(
                                &mut socket,
                                502,
                                &json!({"code":502,"message":e.to_string()}),
                            )
                            .await
                        }
                    },
                    None => {
                        respond_json(
                            &mut socket,
                            400,
                            &json!({"code":400,"message":"gb28181 disabled"}),
                        )
                        .await
                    }
                };
            }
            if !rest.contains('/') {
                let s = crate::gb_state();
                let device = s
                    .and_then(|s| {
                        s.devices_json()["devices"].as_array().and_then(|a| {
                            a.iter().find(|d| d["id"].as_str() == Some(rest)).cloned()
                        })
                    })
                    .unwrap_or(Value::Null);
                if device.is_null() {
                    return respond_json(
                        &mut socket,
                        404,
                        &json!({"code":404,"message":"device not found"}),
                    )
                    .await;
                }
                return respond_json(&mut socket, 200, &json!({"code":0,"data":device})).await;
            }
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/device/remove/") {
            let id = rest.trim_end_matches('/');
            return match crate::gb_state() {
                Some(s) => {
                    respond_json(
                        &mut socket,
                        200,
                        &json!({"code":0,"removed":s.remove_device(id)}),
                    )
                    .await
                }
                None => {
                    respond_json(
                        &mut socket,
                        400,
                        &json!({"code":400,"message":"gb28181 disabled"}),
                    )
                    .await
                }
            };
        }
        if path == "/gb28181/api/device/update" {
            let id = compat_arg("id");
            let contact = compat_arg("contact");
            let expires = compat_arg("expires").parse().ok();
            return match crate::gb_state() {
                Some(s) => {
                    respond_json(
                        &mut socket,
                        200,
                        &json!({"code":0,"updated":s.update_device(&id, &contact, expires)}),
                    )
                    .await
                }
                None => {
                    respond_json(
                        &mut socket,
                        400,
                        &json!({"code":400,"message":"gb28181 disabled"}),
                    )
                    .await
                }
            };
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/ptz/") {
            let mut parts = rest.split('/');
            let device = parts.next().unwrap_or("");
            let _channel = parts.next().unwrap_or("");
            let cmd = compat["cmd"]
                .as_str()
                .or_else(|| compat["command"].as_str())
                .unwrap_or("A50F0101");
            return match crate::gb_state() {
                Some(s) => match s.send_ptz(device, cmd).await {
                    Ok(()) => {
                        respond_json(
                            &mut socket,
                            200,
                            &json!({"code":0,"device":device,"cmd":cmd}),
                        )
                        .await
                    }
                    Err(e) => {
                        respond_json(
                            &mut socket,
                            502,
                            &json!({"code":502,"message":e.to_string()}),
                        )
                        .await
                    }
                },
                None => {
                    respond_json(
                        &mut socket,
                        400,
                        &json!({"code":400,"message":"gb28181 disabled"}),
                    )
                    .await
                }
            };
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/recording/") {
            let mut parts = rest.split('/');
            let cmd = parts.next().unwrap_or("start");
            let device = parts.next().unwrap_or("");
            let start = !matches!(cmd, "stop" | "StopRecord");
            return match crate::gb_state() {
                Some(s) => match s.send_record(device, start).await {
                    Ok(()) => {
                        respond_json(&mut socket, 200, &json!({"code":0,"recording":start})).await
                    }
                    Err(e) => {
                        respond_json(
                            &mut socket,
                            502,
                            &json!({"code":502,"message":e.to_string()}),
                        )
                        .await
                    }
                },
                None => {
                    respond_json(
                        &mut socket,
                        400,
                        &json!({"code":400,"message":"gb28181 disabled"}),
                    )
                    .await
                }
            };
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/records/") {
            let mut parts = rest.split('/');
            let device = parts.next().unwrap_or("");
            let channel = parts.next().unwrap_or("");
            let items = crate::gb_state()
                .map(|s| s.record_items())
                .unwrap_or(Value::Null);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"device":device,"channel":channel,"data":items}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/snap/") {
            let mut parts = rest.split('/');
            let device = parts.next().unwrap_or("");
            let _channel = parts.next().unwrap_or("");
            let Some(s) = crate::gb_state() else {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"gb28181 disabled"}),
                )
                .await;
            };
            if s.devices_json()["devices"]
                .as_array()
                .is_none_or(|a| !a.iter().any(|d| d["id"].as_str() == Some(device)))
            {
                return respond_json(
                    &mut socket,
                    404,
                    &json!({"code":404,"message":"device not found"}),
                )
                .await;
            }
            return match crate::snap::capture("gb", device).await {
                Ok(path) => {
                    respond_json(
                        &mut socket,
                        200,
                        &json!({"code":0,"path":path.display().to_string()}),
                    )
                    .await
                }
                Err(e) => respond_json(&mut socket, 502, &json!({"code":502,"message":e})).await,
            };
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/preset/") {
            let mut parts = rest.split('/');
            let action = parts.next().unwrap_or("");
            let device = parts.next().unwrap_or("");
            let channel = parts.next().unwrap_or("");
            if action == "query" || action.is_empty() {
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"list":crate::gb_compat::presets(device, channel)}}),
                )
                .await;
            }
            if action == "delete" {
                let index = compat_arg("presetId").parse().unwrap_or(0);
                return respond_json(&mut socket, 200, &json!({"code":0,"deleted":crate::gb_compat::delete_preset(device, channel, index)})).await;
            }
            if action == "call" {
                let index = compat_arg("presetId").parse().unwrap_or(1);
                let cmd = format!("A50F0201{index:02X}");
                return match crate::gb_state() {
                    Some(s) => match s.send_ptz(device, &cmd).await {
                        Ok(()) => {
                            respond_json(&mut socket, 200, &json!({"code":0,"presetId":index}))
                                .await
                        }
                        Err(e) => {
                            respond_json(
                                &mut socket,
                                502,
                                &json!({"code":502,"message":e.to_string()}),
                            )
                            .await
                        }
                    },
                    None => {
                        respond_json(
                            &mut socket,
                            400,
                            &json!({"code":400,"message":"gb28181 disabled"}),
                        )
                        .await
                    }
                };
            }
            let out = crate::gb_compat::add_preset(device, channel, compat.clone());
            return respond_json(&mut socket, 200, &json!({"code":0,"data":out})).await;
        }
        if path == "/gb28181/api/groups/add" {
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":crate::gb_compat::add_group(compat.clone())}),
            )
            .await;
        }
        if path == "/gb28181/api/groups/update" {
            return match crate::gb_compat::update_group(compat.clone()) {
                Some(v) => respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await,
                None => {
                    respond_json(
                        &mut socket,
                        404,
                        &json!({"code":404,"message":"group not found"}),
                    )
                    .await
                }
            };
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/groups/delete/") {
            return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"deleted":crate::gb_compat::delete_group(rest.parse().unwrap_or(0))}),
        )
        .await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/groups/channel/add/") {
            let id = rest.parse().unwrap_or(0);
            return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"added":crate::gb_compat::add_group_channel(id, compat["channel"].clone())}),
        )
        .await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/groups/") {
            if let Some(id) = rest.strip_suffix("/channels") {
                return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":{"list":crate::gb_compat::group_channels(id.parse().unwrap_or(0))}}),
            )
            .await;
            }
            let pid = rest.parse().ok();
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":{"list":crate::gb_compat::groups(pid)}}),
            )
            .await;
        }
        if path == "/gb28181/api/playback/pause" || path == "/gb28181/api/playback/resume" {
            let paused = path.ends_with("/pause");
            if let Some(s) = crate::gb_state() {
                s.set_playback_state(Some(paused), None, None);
            }
            return respond_json(&mut socket, 200, &json!({"code":0,"paused":paused})).await;
        }
        if path == "/gb28181/api/playback/speed" {
            let speed = compat["speed"].as_f64().unwrap_or(1.0) as f32;
            if let Some(s) = crate::gb_state() {
                s.set_playback_state(None, Some(speed), None);
            }
            return respond_json(&mut socket, 200, &json!({"code":0,"speed":speed})).await;
        }
        if path == "/gb28181/api/alarm/receive" {
            let device = compat_arg("deviceId");
            let out = crate::gb_compat::add_alarm(&device, compat.clone());
            return respond_json(&mut socket, 200, &json!({"code":0,"data":out})).await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/alarms/") {
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":{"list":crate::gb_compat::alarms(rest)}}),
            )
            .await;
        }
        if path == "/gb28181/api/channel/update" {
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":crate::gb_compat::upsert_channel(compat.clone())}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/channel/update/") {
            let mut v = compat.clone();
            if v.is_null() {
                v = json!({});
            }
            v["id"] = json!(rest);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":crate::gb_compat::upsert_channel(v)}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/channel/delete/") {
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"deleted":crate::gb_compat::delete_channel(rest)}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/channel/add_with_proxy/") {
            let stream = rest.trim_end_matches('/');
            let url = compat_arg("url");
            let (app, name) = stream.split_once('/').unwrap_or(("", ""));
            if app.is_empty() || url.is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"stream/url required"}),
                )
                .await;
            }
            let id = crate::pull_proxy::start(
                state.streams.clone(),
                app.to_string(),
                name.to_string(),
                url,
                false,
                0,
            );
            let channel = crate::gb_compat::upsert_channel(
                json!({"id":stream,"streamPath":stream,"proxyId":id}),
            );
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":channel,"proxyId":id}),
            )
            .await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/channel/update_with_proxy/") {
            let id = rest.trim_end_matches('/');
            let stream = compat_arg("streamPath");
            let url = compat_arg("url");
            if let Some(old) = crate::gb_compat::channel(id) {
                if let Some(pid) = old["proxyId"].as_u64() {
                    let _ = crate::pull_proxy::stop(pid, &state.streams);
                }
            }
            let (app, name) = stream.split_once('/').unwrap_or(("", ""));
            let pid = if app.is_empty() || url.is_empty() {
                0
            } else {
                crate::pull_proxy::start(
                    state.streams.clone(),
                    app.to_string(),
                    name.to_string(),
                    url,
                    false,
                    0,
                )
            };
            let channel = crate::gb_compat::upsert_channel(
                json!({"id":id,"streamPath":stream,"proxyId":pid}),
            );
            return respond_json(&mut socket, 200, &json!({"code":0,"data":channel})).await;
        }
        if let Some(rest) = path.strip_prefix("/gb28181/api/channel/delete_with_proxy/") {
            let id = rest.trim_end_matches('/');
            if let Some(old) = crate::gb_compat::channel(id)
                && let Some(pid) = old["proxyId"].as_u64()
            {
                let _ = crate::pull_proxy::stop(pid, &state.streams);
            }
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"deleted":crate::gb_compat::delete_channel(id)}),
            )
            .await;
        }
        let _ = gb_json;
    }
    if path == "/mcp/sse" && method == "GET" {
        return serve_mcp_sse(&mut socket).await;
    }
    if path == "/mcp/message" && method == "POST" {
        let sid = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("sessionId=")))
            .unwrap_or("");
        if request_body.trim().is_empty() {
            return respond_text(&mut socket, 400, "text/plain", "empty body").await;
        }
        match forward_mcp(request_body.trim()).await {
            Ok(resp) => {
                if let Some(tx) = mcp_sse_sessions()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(sid)
                {
                    let _ = tx.send(resp);
                }
                return respond_text(&mut socket, 202, "text/plain", "accepted").await;
            }
            Err(e) => return respond_text(&mut socket, 502, "text/plain", &e).await,
        }
    }
    if path == "/gb28181/ws" {
        return serve_gb_events(&mut socket, head).await;
    }
    if let Some(rest) = path.strip_prefix("/jessica/") {
        return serve_jessica(&mut socket, &state, rest, head).await;
    }
    if let Some(rest) = path.strip_prefix("/extract/gop/") {
        return serve_extract_gop(&mut socket, &state, rest, "gop_video.mp4").await;
    }
    if let Some(rest) = path.strip_prefix("/extract/compressed/") {
        return serve_extract_gop(&mut socket, &state, rest, "compressed_video.mp4").await;
    }
    if let Some(rest) = path.strip_prefix("/download/") {
        return serve_download(&mut socket, rest).await;
    }
    if let Some(rest) = path.strip_prefix("/mp4/download/") {
        return serve_download(&mut socket, rest).await;
    }
    if let Some(rest) = path.strip_prefix("/snap/") {
        return serve_snap(&mut socket, rest).await;
    }
    if let Some(rest) = path.strip_prefix("/api/videotrack/sse/") {
        return serve_track_sse(&mut socket, &state, rest, true).await;
    }
    if let Some(rest) = path.strip_prefix("/api/audiotrack/sse/") {
        return serve_track_sse(&mut socket, &state, rest, false).await;
    }
    let range = head
        .lines()
        .find_map(|l| l.strip_prefix("Range: bytes="))
        .and_then(parse_range);
    // Accept v5-style form bodies and the JSON login body without a full body
    // buffering layer. Larger JSON APIs get their own parser as they are added.
    if method != "GET" && !request_body.is_empty() {
        if path == "/api/login" && request_body.trim_start().starts_with('{') {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(request_body) {
                let username = v["username"].as_str().unwrap_or("");
                let password = v["password"].as_str().unwrap_or("");
                target = format!("{target}?username={username}&password={password}");
            }
        } else if request_body.contains('=') {
            target = format!("{target}?{request_body}");
        }
    }
    let route = path
        .strip_prefix("/v6/api")
        .map(|rest| format!("/api{rest}"))
        .unwrap_or_else(|| path.to_string());
    // --- Authentication: admin token, JWT, or tenant token. ---
    let (authorized, caller, role) = resolve_auth(&state, &request);
    if (path.starts_with("/api")
        || path.starts_with("/v6/api")
        || path.starts_with("/cluster/api")
        || path == "/config"
        || path.starts_with("/config/"))
        && !authorized
        && path != "/api/login"
        && path != "/v6/api/login"
    {
        return respond_json(
            &mut socket,
            401,
            &json!({"code":401,"message":"unauthorized"}),
        )
        .await;
    }
    let admin_only = path == "/api/plugins/toggle"
        || path == "/api/plugins/start"
        || path == "/api/plugins/stop"
        || path == "/api/stream/delete"
        || path.starts_with("/api/users")
        || path.starts_with("/api/audit")
        || path.starts_with("/api/license/activate")
        || path.starts_with("/api/license/revoke")
        || path.starts_with("/api/admin")
        || path == "/debug/api/tcpdump"
        || path == "/api/config/reload"
        || path.starts_with("/api/tenants");
    if admin_only && role != "admin" {
        return respond_json(&mut socket, 403, &json!({"code":403,"message":"forbidden"})).await;
    }
    // Monibuca v6 REST surface + config framework (falls back to the legacy
    // `/v6/api` -> `/api` alias for paths not implemented here).
    if let Some(rest) = path.strip_prefix("/v6/api/") {
        if crate::http_v6::handle(
            &mut socket,
            &state,
            rest,
            method,
            &target,
            request_body,
            &role,
        )
        .await?
        {
            return Ok(());
        }
    }
    if crate::http_v6::handle_config(&mut socket, &state, &path, method, request_body, &role)
        .await?
    {
        return Ok(());
    }
    // --- Streaming routes are handled before the JSON route match. ---
    if let Some(rest) = path.strip_prefix("/api/record/event/") {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let rest = rest.split('?').next().unwrap_or(rest);
        let Some((app, name)) = rest.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "app/name required").await;
        };
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let pre = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("pre="))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(5);
        let post = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("post="))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(5);
        return match crate::mp4::record_event(&state.streams, app, name, pre, post).await {
            Ok(path) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"path":path.display().to_string(),"pre":pre,"post":post}),
                )
                .await
            }
            Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
        };
    }
    if path == "/api/record/start" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let stream = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("stream="))
            .unwrap_or("");
        let secs = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("secs="))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(30);
        let Some((app, name)) = stream.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "stream=app/name required").await;
        };
        let mode = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("mode="))
            .unwrap_or("segment");
        let kind = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("type="))
            .unwrap_or("fmp4");
        let segmented = mode != "append";
        let id = match kind {
            "flv" => crate::mp4::start_flv(
                state.streams.clone(),
                app.to_string(),
                name.to_string(),
                secs,
            ),
            "mp4" | "mp4box" => crate::mp4::start_mp4box(
                state.streams.clone(),
                app.to_string(),
                name.to_string(),
                secs,
            ),
            "hls" => crate::mp4::start_hls(state.hls.clone(), app.to_string(), name.to_string()),
            _ => crate::mp4::start_fmp4(
                state.streams.clone(),
                app.to_string(),
                name.to_string(),
                secs,
                segmented,
            ),
        };
        crate::audit::log(&caller, &role, "record.start", stream, true);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"id":id,"mode":mode,"type":kind}),
        )
        .await;
    }
    if path == "/api/record/stop" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let id = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("id="))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let ok = crate::mp4::stop_job(id) || crate::mp4::stop_hls(id);
        return respond_json(&mut socket, 200, &json!({"code":0,"stopped":ok})).await;
    }
    if path.starts_with("/api/record/fmp4/")
        && (path.ends_with("/catalog") || path.contains("/list/"))
    {
        let rest = path.trim_start_matches("/api/record/fmp4/");
        let stream_filter = rest.strip_prefix("list/").map(|s| s.to_string());
        let mut list = Vec::new();
        if let Some(db) = crate::meta_db::global() {
            if let Ok(rows) = db.list_records() {
                list = rows
                    .into_iter()
                    .filter(|r| r.3 == "fmp4" && stream_filter.as_ref().is_none_or(|s| &r.1 == s))
                    .map(|(id, stream, file, kind, start, end, size)| {
                        json!({"id":id,"stream":stream,"path":file,"type":kind,"start":start,"end":end,"duration":end.saturating_sub(start),"size":size})
                    })
                    .collect();
            }
        }
        return respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":list}})).await;
    }
    if path == "/api/record/cleanup" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let days = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("days=")))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(7);
        let cutoff = (crate::time::now_ms() as u64).saturating_sub(days.saturating_mul(86_400_000));
        let mut removed = 0;
        let mut freed = 0u64;
        if let Some(db) = crate::meta_db::global() {
            if let Ok(rows) = db.list_records() {
                for (id, _, file, _, start, _, size) in rows {
                    if start < cutoff {
                        if remove_record_path(&file) {
                            removed += 1;
                            freed += size;
                        }
                        let _ = db.delete_record(id);
                    }
                }
            }
        }
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"removed":removed,"freed":freed,"days":days}),
        )
        .await;
    }
    if path == "/api/record/hls/start" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let stream = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("stream="))
            .unwrap_or("");
        let Some((app, name)) = stream.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "stream=app/name required").await;
        };
        let id = crate::mp4::start_hls(state.hls.clone(), app.to_string(), name.to_string());
        return respond_json(&mut socket, 200, &json!({"code":0,"id":id})).await;
    }
    if path == "/api/record/hls/stop" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let id = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("id=")))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"stopped":crate::mp4::stop_hls(id)}),
        )
        .await;
    }
    if let Some(rest) = path.strip_prefix("/api/record/mp4box/") {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let rest = rest.split('?').next().unwrap_or(rest);
        let Some((app, name)) = rest.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "app/name required").await;
        };
        let secs = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("secs=")))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(3);
        return match crate::mp4::record_mp4_box(&state.streams, app, name, secs).await {
            Ok(path) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"path":path.display().to_string()}),
                )
                .await
            }
            Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
        };
    }
    if let Some(rest) = path.strip_prefix("/api/record/hls/") {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let rest = rest.split('?').next().unwrap_or(rest);
        let Some((app, name)) = rest.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "app/name required").await;
        };
        let secs = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("secs=")))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(8);
        return match crate::mp4::record_hls(&state.streams, &state.hls, app, name, secs).await {
            Ok(path) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"path":path.display().to_string()}),
                )
                .await
            }
            Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
        };
    }
    if let Some(rest) = path.strip_prefix("/api/record/flv/") {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let rest = rest.split('?').next().unwrap_or(rest);
        let Some((app, name)) = rest.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "app/name required").await;
        };
        let secs = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("secs=")))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(3);
        return match crate::mp4::record_flv(&state.streams, app, name, secs).await {
            Ok(path) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"path":path.display().to_string()}),
                )
                .await
            }
            Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
        };
    }
    if let Some(rest) = path.strip_prefix("/api/record/fmp4/") {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let rest = rest.split('?').next().unwrap_or(rest);
        let Some((app, name)) = rest.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "app/name required").await;
        };
        let secs = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("secs=")))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(3);
        return match crate::mp4::record_fmp4(&state.streams, app, name, secs).await {
            Ok(path) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"path":path.display().to_string()}),
                )
                .await
            }
            Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
        };
    }
    if let Some(rest) = path.strip_prefix("/api/record/") {
        let (kind, tail) = rest.split_once('/').unwrap_or((rest, ""));
        if tail == "catalog" || tail.starts_with("list/") {
            let stream_filter = tail.strip_prefix("list/").map(|s| s.to_string());
            if let Some(db) = crate::meta_db::global() {
                if let Ok(rows) = db.list_records() {
                    let list: Vec<_> = rows
                        .into_iter()
                        .filter(|r| r.3 == kind && stream_filter.as_ref().is_none_or(|s| &r.1 == s))
                        .map(|(id, stream, file, kind, start, end, size)| {
                            json!({"id":id,"stream":stream,"path":file,"type":kind,"start":start,"end":end,"duration":end.saturating_sub(start),"size":size})
                        })
                        .collect();
                    return respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":list}}))
                        .await;
                }
            }
            return respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":[]}})).await;
        }
    }
    if path == "/api/record/list" {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let page = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("page="))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        let page_size = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("pageSize="))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(20)
            .clamp(1, 200);
        let stream_filter = q.split('&').find_map(|kv| kv.strip_prefix("stream="));
        let type_filter = q.split('&').find_map(|kv| kv.strip_prefix("type="));
        if let Some(db) = crate::meta_db::global() {
            if let Ok(rows) = db.list_records() {
                let filtered: Vec<_> = rows
                    .into_iter()
                    .filter(|r| {
                        stream_filter.is_none_or(|s| r.1 == s)
                            && type_filter.is_none_or(|t| r.3 == t)
                    })
                    .collect();
                let total = filtered.len();
                let start = (page - 1).saturating_mul(page_size);
                let list: Vec<_> = filtered
                    .into_iter()
                    .skip(start)
                    .take(page_size)
                    .map(|(id, stream, file, kind, start, end, size)| {
                        json!({"id":id,"stream":stream,"path":file,"type":kind,"start":start,"end":end,"duration":end.saturating_sub(start),"size":size})
                    })
                    .collect();
                return respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":list,"total":total,"pageNum":page,"pageSize":page_size}})).await;
            }
        }
        let root = std::path::Path::new("data/mp4");
        let mut list = Vec::new();
        if let Ok(rd) = std::fs::read_dir(root) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|v| v.to_str()) != Some("mp4") {
                    continue;
                }
                let meta = match e.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                list.push(json!({
                    "path": p.display().to_string(),
                    "size": meta.len(),
                    "modified": meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0),
                }));
            }
        }
        return respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":list}})).await;
    }
    if path == "/webrtc/batchv2" && is_websocket_upgrade(head) {
        return crate::batchv2::serve(socket, head, state.streams.clone()).await;
    }
    if let Some(rest) = path.strip_prefix("/room/") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() == 2 && is_websocket_upgrade(head) {
            if !crate::room_ws::verify_remote().await {
                return respond_json(
                    &mut socket,
                    403,
                    &json!({"code":403,"message":"verify failed"}),
                )
                .await;
            }
            let password = target
                .split_once('?')
                .map(|(_, q)| q)
                .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("password=")))
                .unwrap_or("");
            return serve_room_user_ws(socket, head, parts[0], parts[1], password).await;
        }
    }
    if path == "/room/api/events" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        if let Ok(event) = serde_json::from_str::<Value>(request_body) {
            crate::room_api::publish_external(event);
        }
        return respond_json(&mut socket, 200, &json!({"code":0})).await;
    }
    if path == "/room/api/ws" {
        if !is_websocket_upgrade(head) {
            return respond_text(&mut socket, 400, "text/plain", "websocket required").await;
        }
        return serve_room_ws(socket, head).await;
    }
    if path == "/room/api/list" {
        return respond_json(&mut socket, 200, &crate::room_api::list()).await;
    }
    if let Some(rest) = path.strip_prefix("/room/api/") {
        let mut parts = rest.split('/');
        let kind = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("");
        let action = parts.next().unwrap_or("");
        if name.is_empty() {
            return respond_text(&mut socket, 404, "text/plain", "room not specified").await;
        }
        if action.is_empty() && method == "GET" {
            return match crate::room_api::get(kind, name) {
                Some(v) => respond_json(&mut socket, 200, &v).await,
                None => {
                    respond_json(
                        &mut socket,
                        404,
                        &json!({"code":404,"message":"room not found"}),
                    )
                    .await
                }
            };
        }
        let body: Value = serde_json::from_str(request_body).unwrap_or(Value::Null);
        return match crate::room_api::action(kind, name, action, &body) {
            Ok(v) => respond_json(&mut socket, 200, &v).await,
            Err((code, message)) => {
                respond_json(&mut socket, code, &json!({"code":code,"message":message})).await
            }
        };
    }
    if path.starts_with("/webrtc/push/") || path.starts_with("/webrtc/pull/") {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        return proxy_webrtc(&mut socket, &path, head, request_body).await;
    }
    // Monibuca v6 quickstart routes: POST /webrtc/whip?app=live&stream=test
    // and /webrtc/whep?app=live&stream=test (also path form /webrtc/{whip,whep}/app/name).
    if method == "POST"
        && (path == "/webrtc/whip"
            || path == "/webrtc/whep"
            || path.starts_with("/webrtc/whip/")
            || path.starts_with("/webrtc/whep/"))
    {
        let push = path.starts_with("/webrtc/whip");
        let kind = if push { "push" } else { "pull" };
        let rewritten = if let Some(rest) = path
            .strip_prefix("/webrtc/whip/")
            .or_else(|| path.strip_prefix("/webrtc/whep/"))
        {
            format!("/webrtc/{kind}/{rest}")
        } else {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            // Non-GET bodies containing `=` are appended to `target` by the
            // v5 form-body compatibility shim; SDP offers do too, so ignore
            // anything after a second `?` and trim trailing CR/LF.
            let q = q.split('?').next().unwrap_or(q).trim();
            let param = |key: &str| {
                q.split('&')
                    .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
                    .unwrap_or("")
            };
            let app = param("app");
            let mut name = param("stream");
            if name.is_empty() {
                name = param("name");
            }
            if app.is_empty() || name.is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"app and stream query parameters are required"}),
                )
                .await;
            }
            format!("/webrtc/{kind}/{app}/{name}")
        };
        return proxy_webrtc(&mut socket, &rewritten, head, request_body).await;
    }
    if path == "/customer-service/ws" {
        if !is_websocket_upgrade(head) {
            return respond_text(&mut socket, 400, "text/plain", "websocket required").await;
        }
        return serve_customer_ws(socket, head).await;
    }
    if let Some(rest) = path.strip_prefix("/customer-service/") {
        if !crate::customer_service::enabled() {
            return respond_json(
                &mut socket,
                404,
                &json!({"code":404,"message":"customer-service disabled"}),
            )
            .await;
        }
        let body: Value = serde_json::from_str(request_body).unwrap_or(Value::Null);
        if rest == "sessions" || rest == "sessions/" {
            return match method {
                "GET" => {
                    let v = crate::customer_service::list_sessions();
                    respond_json(&mut socket, 200, &v).await
                }
                "POST" => {
                    let result = crate::customer_service::create_session(&body);
                    match result {
                        Ok(v) => respond_json(&mut socket, 200, &v).await,
                        Err((code, message)) => {
                            respond_json(&mut socket, code, &json!({"code":code,"message":message}))
                                .await
                        }
                    }
                }
                _ => respond_text(&mut socket, 405, "text/plain", "method not allowed").await,
            };
        }
        if let Some(id) = rest.strip_prefix("sessions/") {
            let (id, action) = id.split_once('/').unwrap_or((id, ""));
            match (method, action) {
                ("GET", "") => match crate::customer_service::get_session(id) {
                    Some(v) => return respond_json(&mut socket, 200, &v).await,
                    None => {
                        return respond_json(
                            &mut socket,
                            404,
                            &json!({"code":404,"message":"session not found"}),
                        )
                        .await;
                    }
                },
                ("DELETE", "") => {
                    let ok = crate::customer_service::delete_session(id);
                    return respond_json(
                        &mut socket,
                        if ok { 200 } else { 404 },
                        &json!({"code":0,"closed":ok}),
                    )
                    .await;
                }
                ("POST", "assign") => {
                    let agent = body["agent_id"].as_str().unwrap_or("");
                    return respond_customer(
                        &mut socket,
                        crate::customer_service::assign(id, agent),
                    )
                    .await;
                }
                ("POST", "transfer") => {
                    let agent = body["target_agent_id"].as_str().unwrap_or("");
                    return respond_customer(
                        &mut socket,
                        crate::customer_service::transfer(id, agent),
                    )
                    .await;
                }
                ("POST", "rate") => {
                    let rating = body["rating"].as_u64().unwrap_or(0) as u8;
                    let comment = body["comment"].as_str();
                    return respond_customer(
                        &mut socket,
                        crate::customer_service::rate(id, rating, comment),
                    )
                    .await;
                }
                ("GET", "rating") => {
                    return match crate::customer_service::rating(id) {
                        Some(v) => respond_json(&mut socket, 200, &v).await,
                        None => {
                            respond_json(
                                &mut socket,
                                404,
                                &json!({"code":404,"message":"session not found"}),
                            )
                            .await
                        }
                    };
                }
                _ => {}
            }
        }
        if rest == "agents" {
            let v = crate::customer_service::agents();
            return respond_json(&mut socket, 200, &v).await;
        }
        if rest == "agents/available" {
            let v = crate::customer_service::available_agents();
            return respond_json(&mut socket, 200, &v).await;
        }
        if rest == "agents/stats" {
            let v = crate::customer_service::agent_stats();
            return respond_json(&mut socket, 200, &v).await;
        }
        if rest == "agents/register" && method == "POST" {
            return respond_customer(&mut socket, crate::customer_service::register_agent(&body))
                .await;
        }
        if let Some(id) = rest.strip_prefix("agents/") {
            let id = id.trim_end_matches('/');
            if method == "POST" {
                let result = if id.ends_with("/offline") {
                    crate::customer_service::offline(id.trim_end_matches("/offline"))
                } else if id.ends_with("/available") {
                    crate::customer_service::available(id.trim_end_matches("/available"))
                } else if id.ends_with("/accept") {
                    crate::customer_service::accept(id.trim_end_matches("/accept"))
                } else if id.ends_with("/reject") {
                    crate::customer_service::reject(id.trim_end_matches("/reject"))
                } else {
                    Err((404, "unknown agent action".to_string()))
                };
                return respond_customer(&mut socket, result).await;
            }
        }
        if rest == "queue/join" && method == "POST" {
            return respond_customer(&mut socket, crate::customer_service::queue_join(&body)).await;
        }
        if rest == "queue/leave" && method == "POST" {
            let visitor = body["visitor_id"].as_str().unwrap_or("");
            return respond_json(
                &mut socket,
                200,
                &json!({"left":crate::customer_service::queue_leave(visitor)}),
            )
            .await;
        }
        if rest == "queue/status" {
            let v = crate::customer_service::queue_status();
            return respond_json(&mut socket, 200, &v).await;
        }
        if let Some(visitor) = rest.strip_prefix("queue/position/") {
            return match crate::customer_service::queue_position(visitor) {
                Some(position) => {
                    respond_json(&mut socket, 200, &json!({"position":position})).await
                }
                None => {
                    respond_json(
                        &mut socket,
                        404,
                        &json!({"code":404,"message":"visitor not queued"}),
                    )
                    .await
                }
            };
        }
        if rest == "stats" {
            let v = crate::customer_service::stats();
            return respond_json(&mut socket, 200, &v).await;
        }
        if rest == "stats/ratings" {
            let v = crate::customer_service::rating_stats();
            return respond_json(&mut socket, 200, &v).await;
        }
        if let Some(q) = rest.strip_prefix("stats/trend") {
            let days = q
                .split_once('?')
                .and_then(|(_, q)| {
                    q.split('&')
                        .find_map(|kv| kv.strip_prefix("days="))
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(7u64);
            let v = crate::customer_service::trend(days);
            return respond_json(&mut socket, 200, &v).await;
        }
        return respond_text(&mut socket, 404, "text/plain", "not found").await;
    }
    if path == "/api/gb28181/platforms" || path == "/gb28181/api/platforms" {
        return respond_json(&mut socket, 200, &crate::gb28181::platform::status_json()).await;
    }
    if let Some(action) = path.strip_prefix("/transcode/api/") {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let arg = |name: &str| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
        };
        return match action {
            "list" => respond_json(&mut socket, 200, &crate::transcode::list()).await,
            "launch" => {
                let stream = arg("stream").unwrap_or("");
                let output = arg("output").unwrap_or("");
                let width = arg("width").and_then(|v| v.parse().ok()).unwrap_or(640);
                let bitrate = arg("bitrate").and_then(|v| v.parse().ok()).unwrap_or(800);
                match crate::transcode::start(&state.streams, stream, output, width, bitrate) {
                    Ok(id) => {
                        respond_json(
                            &mut socket,
                            200,
                            &json!({"code":0,"id":id,"stream":stream,"output":output}),
                        )
                        .await
                    }
                    Err(e) => {
                        respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await
                    }
                }
            }
            "close" => {
                let id = arg("id").and_then(|v| v.parse().ok()).unwrap_or(0);
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"closed":crate::transcode::stop(id),"id":id}),
                )
                .await
            }
            _ => {
                respond_json(
                    &mut socket,
                    404,
                    &json!({"code":404,"message":"unknown transcode action"}),
                )
                .await
            }
        };
    }
    if let Some(rest) = path.strip_prefix("/mp4/api/") {
        let (action, tail) = rest.split_once('/').unwrap_or((rest, ""));
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let arg = |name: &str| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
        };
        let db = crate::meta_db::global();
        match action {
            "list" | "catalog" => {
                let filter = if tail.is_empty() {
                    arg("stream").unwrap_or("").to_string()
                } else {
                    tail.to_string()
                };
                let list: Vec<Value> = db
                    .and_then(|db| db.list_records().ok())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|r| matches!(r.3.as_str(), "mp4" | "fmp4" | "flv" | "hls"))
                    .filter(|r| filter.is_empty() || r.1 == filter)
                    .map(|(id, stream, file, kind, start, end, size)| {
                        json!({"id":id,"stream":stream,"path":file,"type":kind,"start":start,"end":end,"duration":end.saturating_sub(start),"size":size})
                    })
                    .collect();
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"list":list,"totalCount":list.len()}}),
                )
                .await;
            }
            "delete" => {
                let id = if tail.is_empty() {
                    arg("id").and_then(|v| v.parse().ok()).unwrap_or(0)
                } else {
                    tail.parse().unwrap_or(0)
                };
                let removed = db
                    .and_then(|db| db.delete_record(id).ok())
                    .flatten()
                    .map(|file| std::fs::remove_file(file).is_ok())
                    .unwrap_or(false);
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"deleted":removed,"id":id}),
                )
                .await;
            }
            "stop" => {
                let id = arg("id").and_then(|v| v.parse().ok()).unwrap_or(0);
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"stopped":crate::mp4::stop_job(id)}),
                )
                .await;
            }
            "start" => {
                let stream = arg("stream").unwrap_or("");
                let Some((app, name)) = stream.split_once('/') else {
                    return respond_json(
                        &mut socket,
                        400,
                        &json!({"code":400,"message":"stream=app/name required"}),
                    )
                    .await;
                };
                let kind = arg("type").unwrap_or("fmp4");
                let secs = arg("secs").and_then(|v| v.parse().ok()).unwrap_or(60);
                let id = match kind {
                    "flv" => crate::mp4::start_flv(
                        state.streams.clone(),
                        app.to_string(),
                        name.to_string(),
                        secs,
                    ),
                    "mp4" => crate::mp4::start_mp4box(
                        state.streams.clone(),
                        app.to_string(),
                        name.to_string(),
                        secs,
                    ),
                    "hls" => {
                        crate::mp4::start_hls(state.hls.clone(), app.to_string(), name.to_string())
                    }
                    _ => crate::mp4::start_fmp4(
                        state.streams.clone(),
                        app.to_string(),
                        name.to_string(),
                        secs,
                        true,
                    ),
                };
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"id":id,"stream":stream,"type":kind}),
                )
                .await;
            }
            "demux" => {
                let path = arg("path").unwrap_or("");
                if path.is_empty() {
                    return respond_json(
                        &mut socket,
                        400,
                        &json!({"code":400,"message":"path required"}),
                    )
                    .await;
                }
                return match crate::mp4_demux::demux_to_flv(std::path::Path::new(path)) {
                    Ok(out) => {
                        respond_json(
                            &mut socket,
                            200,
                            &json!({"code":0,"path":out.display().to_string()}),
                        )
                        .await
                    }
                    Err(e) => {
                        respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await
                    }
                };
            }
            "extract" => {
                let path = arg("path").unwrap_or("");
                if path.is_empty() {
                    return respond_json(
                        &mut socket,
                        400,
                        &json!({"code":400,"message":"path required"}),
                    )
                    .await;
                }
                let start = arg("start").and_then(|v| v.parse().ok()).unwrap_or(0);
                let end = arg("end").and_then(|v| v.parse().ok()).unwrap_or(0);
                return match crate::mp4::extract_flv(std::path::Path::new(path), start, end) {
                    Ok(out) => {
                        respond_json(
                            &mut socket,
                            200,
                            &json!({"code":0,"path":out.display().to_string()}),
                        )
                        .await
                    }
                    Err(e) => {
                        respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await
                    }
                };
            }
            _ => {
                return respond_json(
                    &mut socket,
                    404,
                    &json!({"code":404,"message":"unknown mp4 action"}),
                )
                .await;
            }
        }
    }
    if path == "/rtp/receive/ps"
        || path == "/rtp/send/ps"
        || path == "/rtp/ps/list"
        || path == "/rtp/ps/stop"
    {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let arg = |name: &str| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
                .map(|v| v.to_string())
        };
        let stream_arg = || -> String {
            arg("stream")
                .or_else(|| arg("streamPath"))
                .or_else(|| match (arg("app"), arg("name")) {
                    (Some(a), Some(n)) => Some(format!("{a}/{n}")),
                    _ => None,
                })
                .unwrap_or_default()
        };
        if path == "/rtp/ps/list" {
            return respond_json(&mut socket, 200, &crate::rtp_ps::list()).await;
        }
        if path == "/rtp/ps/stop" {
            let id = arg("id").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let stopped = id != 0 && crate::rtp_ps::stop(id);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"id":id,"stopped":stopped}),
            )
            .await;
        }
        if path == "/rtp/receive/ps" {
            let stream = stream_arg();
            if stream.is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"stream is required (app/name)"}),
                )
                .await;
            }
            let listen = arg("listen")
                .or_else(|| arg("port").map(|p| format!("0.0.0.0:{p}")))
                .unwrap_or_else(|| "0.0.0.0:5000".to_string());
            let ssrc = arg("ssrc").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
            return match crate::rtp_ps::start_receive(state.streams.clone(), &stream, &listen, ssrc)
                .await
            {
                Ok((id, addr)) => {
                    respond_json(
                        &mut socket,
                        200,
                        &json!({"code":0,"id":id,"stream":stream,"listen":addr.to_string()}),
                    )
                    .await
                }
                Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
            };
        }
        // /rtp/send/ps
        let stream = stream_arg();
        if stream.is_empty() {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":"stream is required (app/name)"}),
            )
            .await;
        }
        let target_addr = arg("target").or_else(|| arg("url")).unwrap_or_default();
        if target_addr.is_empty() {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":"target is required (udp://host:port)"}),
            )
            .await;
        }
        let ssrc = arg("ssrc").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        return match crate::rtp_ps::start_send(state.streams.clone(), &stream, &target_addr, ssrc) {
            Ok(id) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"id":id,"stream":stream,"target":target_addr}),
                )
                .await
            }
            Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
        };
    }
    if let Some(action) = path.strip_prefix("/rtp/api/forward") {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let arg = |name: &str| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
        };
        return match action {
            "/list" | "" => respond_json(&mut socket, 200, &crate::rtp_forward::list()).await,
            "/stop" => {
                let id = arg("id").and_then(|v| v.parse().ok()).unwrap_or(0);
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"stopped":crate::rtp_forward::stop(id),"id":id}),
                )
                .await
            }
            _ => {
                let source = arg("source").unwrap_or("");
                let target_addr = arg("target").unwrap_or("");
                let ssrc = arg("ssrc").and_then(|v| v.parse().ok()).unwrap_or(0);
                let target_ssrc = arg("target_ssrc").and_then(|v| v.parse().ok()).unwrap_or(0);
                match crate::rtp_forward::start(source, target_addr, ssrc, target_ssrc) {
                    Ok(id) => {
                        respond_json(
                            &mut socket,
                            200,
                            &json!({"code":0,"id":id,"source":source,"target":target_addr}),
                        )
                        .await
                    }
                    Err(e) => {
                        respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await
                    }
                }
            }
        };
    }
    if let Some(rest) = path
        .strip_prefix("/replay/ps/")
        .or_else(|| path.strip_prefix("/rtp/replay/ps/"))
    {
        let stream_path = rest.split('?').next().unwrap_or("");
        let dump = target
            .split_once('?')
            .map(|(_, q)| q)
            .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("dump=")))
            .unwrap_or("dump/ps");
        return match crate::rtp_replay::replay_ps(
            &state.streams,
            stream_path,
            std::path::Path::new(dump),
        ) {
            Ok((tags, bytes)) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"stream":stream_path,"tags":tags,"bytes":bytes}),
                )
                .await
            }
            Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
        };
    }
    if let Some(rest) = path.strip_prefix("/gb28181/api/download/") {
        let id = rest.trim_end_matches('/');
        return match crate::gb_state() {
            Some(s) => {
                if method == "POST"
                    && (id.ends_with("/convert")
                        || id.ends_with("/convert/ts")
                        || id.ends_with("/convert/mp4"))
                {
                    let mp4 = id.ends_with("/convert/mp4");
                    let ts = id.ends_with("/convert/ts");
                    let ext = if mp4 {
                        "mp4"
                    } else if ts {
                        "ts"
                    } else {
                        "flv"
                    };
                    let id = id
                        .trim_end_matches("/convert/ts")
                        .trim_end_matches("/convert/mp4")
                        .trim_end_matches("/convert");
                    let input = format!("data/gb_downloads/{id}.ps");
                    let output = format!("data/gb_downloads/{id}.{ext}");
                    let result = if mp4 {
                        crate::gb28181::convert_ps_to_mp4(
                            std::path::Path::new(&input),
                            std::path::Path::new(&output),
                        )
                        .map(|(bytes, videos)| (bytes, videos, 0))
                    } else if ts {
                        crate::gb28181::ps_flv::convert_ps_to_ts(
                            std::path::Path::new(&input),
                            std::path::Path::new(&output),
                        )
                    } else {
                        crate::gb28181::ps_flv::convert_ps_to_flv(
                            std::path::Path::new(&input),
                            std::path::Path::new(&output),
                        )
                    };
                    return match result {
                        Ok((bytes, videos, audios)) => respond_json(
                            &mut socket,
                            200,
                            &json!({"code":0,"url":format!("/gb28181/download/{id}.{ext}"),"bytes":bytes,"videos":videos,"audios":audios}),
                        )
                        .await,
                        Err(e) => respond_json(
                            &mut socket,
                            500,
                            &json!({"code":500,"message":e.to_string()}),
                        )
                        .await,
                    };
                }
                if method == "POST" && id.ends_with("/stop") {
                    let id = id.trim_end_matches("/stop");
                    match s.stop_download(id) {
                        Some(v) => {
                            respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await
                        }
                        None => {
                            respond_json(
                                &mut socket,
                                404,
                                &json!({"code":404,"message":"download not found"}),
                            )
                            .await
                        }
                    }
                } else {
                    respond_json(
                        &mut socket,
                        200,
                        &json!({"code":0,"data":s.download_status()}),
                    )
                    .await
                }
            }
            None => {
                respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"gb28181 disabled"}),
                )
                .await
            }
        };
    }
    if let Some(rest) = path.strip_prefix("/gb28181/download/") {
        let id = rest.trim_end_matches('/');
        if let Some(name) = id.strip_suffix(".flv") {
            let path = format!("data/gb_downloads/{name}.flv");
            return match std::fs::read(&path) {
                Ok(data) => respond_bytes(&mut socket, 200, "video/x-flv", &data).await,
                Err(_) => respond_text(&mut socket, 404, "text/plain", "flv not found").await,
            };
        }
        if let Some(name) = id.strip_suffix(".ts") {
            let path = format!("data/gb_downloads/{name}.ts");
            return match std::fs::read(&path) {
                Ok(data) => respond_bytes(&mut socket, 200, "video/mp2t", &data).await,
                Err(_) => respond_text(&mut socket, 404, "text/plain", "ts not found").await,
            };
        }
        if let Some(name) = id.strip_suffix(".mp4") {
            let path = format!("data/gb_downloads/{name}.mp4");
            return match std::fs::read(&path) {
                Ok(data) => respond_bytes(&mut socket, 200, "video/mp4", &data).await,
                Err(_) => respond_text(&mut socket, 404, "text/plain", "mp4 not found").await,
            };
        }
        let path = format!("data/gb_downloads/{id}.ps");
        return match std::fs::read(&path) {
            Ok(data) => respond_bytes(&mut socket, 200, "application/octet-stream", &data).await,
            Err(_) => respond_text(&mut socket, 404, "text/plain", "download not found").await,
        };
    }
    if path.starts_with("/plan/api/") || path.starts_with("/planstream/api/") {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let body: Value = serde_json::from_str(request_body).unwrap_or(Value::Null);
        let arg = |name: &str| -> String {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
                .map(str::to_string)
                .or_else(|| body[name].as_str().map(str::to_string))
                .or_else(|| body[name].as_u64().map(|v| v.to_string()))
                .unwrap_or_default()
        };
        let flag = |name: &str| -> Option<bool> {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .or_else(|| body[name].as_bool())
        };
        let list_value = |keys: &[&str]| -> Vec<Value> {
            if let Some(list) = body.as_array() {
                return list.clone();
            }
            for key in keys {
                if let Some(list) = body[*key].as_array() {
                    return list.clone();
                }
            }
            Vec::new()
        };
        if let Some(rest) = path.strip_prefix("/plan/api/update/") {
            let id = rest.parse().unwrap_or(0);
            let name = arg("name");
            let plan = arg("plan");
            return match m7s_plugin_crontab::update_plan(
                id,
                if name.is_empty() { None } else { Some(&name) },
                if plan.is_empty() { None } else { Some(&plan) },
                flag("enable"),
            ) {
                Ok(v) => respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await,
                Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
            };
        }
        if let Some(rest) = path.strip_prefix("/plan/api/remove/") {
            let id = rest.parse().unwrap_or(0);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"deleted":m7s_plugin_crontab::delete_plan(id)}),
            )
            .await;
        }
        if path == "/planstream/api/update" {
            let id = arg("id").parse().unwrap_or(0);
            let plan_id = arg("planId").parse().ok();
            let stream_path = arg("streamPath");
            let record_type = arg("recordType");
            let file_path = arg("filePath");
            return match m7s_plugin_crontab::update_stream(
                id,
                plan_id,
                if stream_path.is_empty() {
                    None
                } else {
                    Some(&stream_path)
                },
                if record_type.is_empty() {
                    None
                } else {
                    Some(&record_type)
                },
                if file_path.is_empty() {
                    None
                } else {
                    Some(&file_path)
                },
                flag("enable"),
            ) {
                Ok(v) => respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await,
                Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
            };
        }
        if let Some(rest) = path.strip_prefix("/planstream/api/remove/") {
            let (stream_path, record_type) = rest.rsplit_once('/').unwrap_or((rest, ""));
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"deleted":m7s_plugin_crontab::delete_stream_by_path(stream_path, record_type)}),
            )
            .await;
        }
        if let Some(plan) = path.strip_prefix("/plan/api/parse/") {
            return match m7s_plugin_crontab::validate_plan(plan) {
                Ok(v) => respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await,
                Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
            };
        }
        if path == "/plan/api/batch/add" {
            let items = list_value(&["list", "plans", "data"]);
            let mut data = Vec::new();
            let mut errors = Vec::new();
            for item in items {
                let name = item["name"].as_str().unwrap_or("");
                let plan = item["plan"].as_str().unwrap_or("");
                let enable = item["enable"].as_bool().unwrap_or(true);
                match m7s_plugin_crontab::add_plan(name, plan, enable) {
                    Ok(v) => data.push(v),
                    Err(e) => errors.push(json!({"name":name,"error":e})),
                }
            }
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":data,"count":data.len(),"errors":errors}),
            )
            .await;
        }
        if path == "/plan/api/batch/update" {
            let items = list_value(&["list", "plans", "data"]);
            let mut data = Vec::new();
            let mut errors = Vec::new();
            for item in items {
                let id = item["id"].as_u64().unwrap_or(0);
                let name = item["name"].as_str();
                let plan = item["plan"].as_str();
                let enable = item["enable"].as_bool();
                match m7s_plugin_crontab::update_plan(id, name, plan, enable) {
                    Ok(v) => data.push(v),
                    Err(e) => errors.push(json!({"id":id,"error":e})),
                }
            }
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":data,"count":data.len(),"errors":errors}),
            )
            .await;
        }
        if path == "/plan/api/batch/remove" {
            let mut ids: Vec<u64> = list_value(&["list", "plans", "data"])
                .iter()
                .filter_map(|v| v["id"].as_u64().or_else(|| v.as_u64()))
                .collect();
            if let Some(extra) = body["ids"].as_array() {
                ids.extend(extra.iter().filter_map(|v| v.as_u64()));
            }
            let deleted: Vec<Value> = ids
                .iter()
                .map(|id| json!({"id":id,"deleted":m7s_plugin_crontab::delete_plan(*id)}))
                .collect();
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":deleted,"count":deleted.len()}),
            )
            .await;
        }
        if path == "/planstream/api/batch/add" {
            let items = list_value(&["list", "streams", "data"]);
            let mut data = Vec::new();
            let mut errors = Vec::new();
            for item in items {
                let plan_id = item["planId"].as_u64().unwrap_or(0);
                let stream_path = item["streamPath"].as_str().unwrap_or("");
                let record_type = item["recordType"].as_str().unwrap_or("mp4");
                let file_path = item["filePath"].as_str().unwrap_or("");
                let enable = item["enable"].as_bool().unwrap_or(true);
                match m7s_plugin_crontab::add_stream(
                    plan_id,
                    stream_path,
                    record_type,
                    file_path,
                    enable,
                ) {
                    Ok(v) => data.push(v),
                    Err(e) => errors.push(json!({"streamPath":stream_path,"error":e})),
                }
            }
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":data,"count":data.len(),"errors":errors}),
            )
            .await;
        }
        if path == "/planstream/api/batch/update" {
            let items = list_value(&["list", "streams", "data"]);
            let mut data = Vec::new();
            let mut errors = Vec::new();
            for item in items {
                let id = item["id"].as_u64().unwrap_or(0);
                let plan_id = item["planId"].as_u64();
                let stream_path = item["streamPath"].as_str();
                let record_type = item["recordType"].as_str();
                let file_path = item["filePath"].as_str();
                let enable = item["enable"].as_bool();
                match m7s_plugin_crontab::update_stream(
                    id,
                    plan_id,
                    stream_path,
                    record_type,
                    file_path,
                    enable,
                ) {
                    Ok(v) => data.push(v),
                    Err(e) => errors.push(json!({"id":id,"error":e})),
                }
            }
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":data,"count":data.len(),"errors":errors}),
            )
            .await;
        }
        if path == "/planstream/api/batch/remove" {
            let items = list_value(&["list", "streams", "data"]);
            let mut data = Vec::new();
            for item in items {
                let id = item["id"].as_u64().unwrap_or(0);
                let deleted = if id != 0 {
                    m7s_plugin_crontab::delete_stream(id)
                } else {
                    let stream_path = item["streamPath"].as_str().unwrap_or("");
                    let record_type = item["recordType"].as_str().unwrap_or("mp4");
                    m7s_plugin_crontab::delete_stream_by_path(stream_path, record_type)
                };
                data.push(json!({"id":id,"deleted":deleted}));
            }
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":data,"count":data.len()}),
            )
            .await;
        }
        if path == "/plan/api/list" {
            let page = arg("page").parse().unwrap_or(1);
            let size = arg("pageSize").parse().unwrap_or(10);
            return respond_json(
                &mut socket,
                200,
                &m7s_plugin_crontab::list_plans(page, size),
            )
            .await;
        }
        if path == "/plan/api/add" {
            return match m7s_plugin_crontab::add_plan(
                &arg("name"),
                &arg("plan"),
                flag("enable").unwrap_or(true),
            ) {
                Ok(v) => respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await,
                Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
            };
        }
        if path == "/plan/api/update" {
            let id = arg("id").parse().unwrap_or(0);
            let name = arg("name");
            let plan = arg("plan");
            return match m7s_plugin_crontab::update_plan(
                id,
                if name.is_empty() { None } else { Some(&name) },
                if plan.is_empty() { None } else { Some(&plan) },
                flag("enable"),
            ) {
                Ok(v) => respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await,
                Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
            };
        }
        if path == "/plan/api/delete" {
            let id = arg("id").parse().unwrap_or(0);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"deleted":m7s_plugin_crontab::delete_plan(id)}),
            )
            .await;
        }
        if path == "/plan/api/retries" {
            return respond_json(&mut socket, 200, &m7s_plugin_crontab::retry_stats()).await;
        }
        if path == "/planstream/api/list" {
            return respond_json(&mut socket, 200, &m7s_plugin_crontab::list_streams()).await;
        }
        if path == "/planstream/api/add" {
            return match m7s_plugin_crontab::add_stream(
                arg("planId").parse().unwrap_or(0),
                &arg("streamPath"),
                &arg("recordType"),
                &arg("filePath"),
                flag("enable").unwrap_or(true),
            ) {
                Ok(v) => respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await,
                Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
            };
        }
        if path == "/planstream/api/delete" {
            let id = arg("id").parse().unwrap_or(0);
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"deleted":m7s_plugin_crontab::delete_stream(id)}),
            )
            .await;
        }
        return respond_text(&mut socket, 404, "text/plain", "not found").await;
    }
    if path == "/rtmp/api/push/list" {
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"list":m7s_plugin_rtmp::push::list()}}),
        )
        .await;
    }
    if path == "/rtmp/api/push/stop" {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let id = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("id="))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"stopped":m7s_plugin_rtmp::push::stop(id)}),
        )
        .await;
    }
    if path == "/rtmp/api/push" || path.starts_with("/rtmp/api/push/") {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let stream = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("stream="))
            .map(|v| v.to_string())
            .or_else(|| path.strip_prefix("/rtmp/api/push/").map(|v| v.to_string()))
            .unwrap_or_default();
        let url = q
            .split('&')
            .find_map(|kv| {
                kv.strip_prefix("url=")
                    .or_else(|| kv.strip_prefix("remoteUrl="))
            })
            .unwrap_or("");
        let (app, name) = stream.split_once('/').unwrap_or(("", ""));
        if app.is_empty() || name.is_empty() || url.is_empty() {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":"stream=app/name&url=rtmp://... required"}),
            )
            .await;
        }
        return match state.streams.get(app, name) {
            Some(source) => {
                let id = m7s_plugin_rtmp::push::start(source, stream.clone(), url.to_string());
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"id":id,"stream":stream,"url":url}),
                )
                .await
            }
            None => {
                respond_json(
                    &mut socket,
                    404,
                    &json!({"code":404,"message":"stream not found"}),
                )
                .await
            }
        };
    }
    if path == "/gb28181/api/devices" {
        return match crate::gb_state() {
            Some(s) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":s.devices_json()["devices"]}),
                )
                .await
            }
            None => respond_json(&mut socket, 200, &json!({"code":0,"data":[]})).await,
        };
    }
    if path == "/gb28181/api/media_ports" || path == "/gb28181/api/ports" {
        return match crate::gb_state() {
            Some(s) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":s.media_ports_json()}),
                )
                .await
            }
            None => respond_json(&mut socket, 200, &json!({"code":0,"data":{"range":false}})).await,
        };
    }
    if path == "/gb28181/api/channels" {
        return match crate::gb_state() {
            Some(s) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":s.catalog_channels()}),
                )
                .await
            }
            None => respond_json(&mut socket, 200, &json!({"code":0,"data":[]})).await,
        };
    }
    if let Some(rest) = path.strip_prefix("/gb28181/api/devices/") {
        let mut parts = rest.split('/');
        let device = parts.next().unwrap_or("");
        let action = parts.next().unwrap_or("");
        if !device.is_empty() {
            let body: Value = serde_json::from_str(request_body).unwrap_or(Value::Null);
            match action {
                "ptz" if method == "POST" => {
                    let cmd = body["cmd"]
                        .as_str()
                        .or_else(|| {
                            target.split_once('?').and_then(|(_, q)| {
                                q.split('&').find_map(|kv| kv.strip_prefix("cmd="))
                            })
                        })
                        .unwrap_or("stop");
                    return match crate::gb_state() {
                        Some(s) => match s.send_ptz(device, cmd).await {
                            Ok(()) => {
                                respond_json(
                                    &mut socket,
                                    200,
                                    &json!({"code":0,"device":device,"cmd":cmd}),
                                )
                                .await
                            }
                            Err(e) => {
                                respond_json(
                                    &mut socket,
                                    502,
                                    &json!({"code":502,"message":e.to_string()}),
                                )
                                .await
                            }
                        },
                        None => {
                            respond_json(
                                &mut socket,
                                400,
                                &json!({"code":400,"message":"gb28181 disabled"}),
                            )
                            .await
                        }
                    };
                }
                "control" if method == "POST" => {
                    let xml = body["xml"]
                        .as_str()
                        .or_else(|| body["body"].as_str())
                        .unwrap_or("");
                    if xml.is_empty() {
                        return respond_json(
                            &mut socket,
                            400,
                            &json!({"code":400,"message":"xml required"}),
                        )
                        .await;
                    }
                    return match crate::gb_state() {
                        Some(s) => match s.send_control(device, xml).await {
                            Ok(()) => {
                                respond_json(
                                    &mut socket,
                                    200,
                                    &json!({"code":0,"device":device,"action":"control"}),
                                )
                                .await
                            }
                            Err(e) => {
                                respond_json(
                                    &mut socket,
                                    502,
                                    &json!({"code":502,"message":e.to_string()}),
                                )
                                .await
                            }
                        },
                        None => {
                            respond_json(
                                &mut socket,
                                400,
                                &json!({"code":400,"message":"gb28181 disabled"}),
                            )
                            .await
                        }
                    };
                }
                "record" if method == "POST" => {
                    let start = body["cmd"]
                        .as_str()
                        .or_else(|| {
                            target.split_once('?').and_then(|(_, q)| {
                                q.split('&').find_map(|kv| kv.strip_prefix("cmd="))
                            })
                        })
                        .map(|v| !matches!(v, "stop" | "StopRecord"))
                        .unwrap_or(true);
                    return match crate::gb_state() {
                        Some(s) => match s.send_record(device, start).await {
                            Ok(()) => {
                                respond_json(
                                    &mut socket,
                                    200,
                                    &json!({"code":0,"device":device,"record":if start {"start"} else {"stop"}}),
                                )
                                .await
                            }
                            Err(e) => {
                                respond_json(
                                    &mut socket,
                                    502,
                                    &json!({"code":502,"message":e.to_string()}),
                                )
                                .await
                            }
                        },
                        None => {
                            respond_json(
                                &mut socket,
                                400,
                                &json!({"code":400,"message":"gb28181 disabled"}),
                            )
                            .await
                        }
                    };
                }
                "reboot" | "iframe" if method == "POST" => {
                    let result = match crate::gb_state() {
                        Some(s) if action == "reboot" => s.send_reboot(device).await,
                        Some(s) => s.send_iframe(device).await,
                        None => {
                            return respond_json(
                                &mut socket,
                                400,
                                &json!({"code":400,"message":"gb28181 disabled"}),
                            )
                            .await;
                        }
                    };
                    return match result {
                        Ok(()) => {
                            respond_json(
                                &mut socket,
                                200,
                                &json!({"code":0,"device":device,"action":action}),
                            )
                            .await
                        }
                        Err(e) => {
                            respond_json(
                                &mut socket,
                                502,
                                &json!({"code":502,"message":e.to_string()}),
                            )
                            .await
                        }
                    };
                }
                "invite" if method == "POST" => {
                    let stream = body["streamPath"]
                        .as_str()
                        .or_else(|| body["channelId"].as_str())
                        .unwrap_or("live/test");
                    return match crate::gb_state() {
                        Some(s) => match s.send_invite(device, stream).await {
                            Ok(()) => {
                                respond_json(
                                    &mut socket,
                                    200,
                                    &json!({"code":0,"device":device,"stream":stream}),
                                )
                                .await
                            }
                            Err(e) => {
                                respond_json(
                                    &mut socket,
                                    502,
                                    &json!({"code":502,"message":e.to_string()}),
                                )
                                .await
                            }
                        },
                        None => {
                            respond_json(
                                &mut socket,
                                400,
                                &json!({"code":400,"message":"gb28181 disabled"}),
                            )
                            .await
                        }
                    };
                }
                "bye" if method == "POST" => {
                    return match crate::gb_state() {
                        Some(s) => match s.send_bye(device).await {
                            Ok(()) => respond_json(&mut socket, 200, &json!({"code":0})).await,
                            Err(e) => {
                                respond_json(
                                    &mut socket,
                                    502,
                                    &json!({"code":502,"message":e.to_string()}),
                                )
                                .await
                            }
                        },
                        None => {
                            respond_json(
                                &mut socket,
                                400,
                                &json!({"code":400,"message":"gb28181 disabled"}),
                            )
                            .await
                        }
                    };
                }
                "download" if method == "POST" => {
                    let start = body["start"].as_str().unwrap_or("0");
                    let end = body["end"].as_str().unwrap_or("0");
                    return match crate::gb_state() {
                        Some(s) => match s.start_download(device, start, end).await {
                            Ok(id) => {
                                respond_json(
                                    &mut socket,
                                    200,
                                    &json!({"code":0,"id":id,"status":"downloading"}),
                                )
                                .await
                            }
                            Err(e) => {
                                respond_json(
                                    &mut socket,
                                    502,
                                    &json!({"code":502,"message":e.to_string()}),
                                )
                                .await
                            }
                        },
                        None => {
                            respond_json(
                                &mut socket,
                                400,
                                &json!({"code":400,"message":"gb28181 disabled"}),
                            )
                            .await
                        }
                    };
                }
                "playback" if method == "POST" => {
                    let start = body["start"].as_str().unwrap_or("0");
                    let end = body["end"].as_str().unwrap_or("0");
                    return match crate::gb_state() {
                        Some(s) => match s.send_playback(device, start, end).await {
                            Ok(()) => {
                                respond_json(&mut socket, 200, &json!({"code":0,"device":device}))
                                    .await
                            }
                            Err(e) => {
                                respond_json(
                                    &mut socket,
                                    502,
                                    &json!({"code":502,"message":e.to_string()}),
                                )
                                .await
                            }
                        },
                        None => {
                            respond_json(
                                &mut socket,
                                400,
                                &json!({"code":400,"message":"gb28181 disabled"}),
                            )
                            .await
                        }
                    };
                }
                _ => {}
            }
        }
    }
    if path == "/gb28181/download" {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let id = q
            .split('&')
            .find_map(|kv| {
                kv.strip_prefix("downloadId=")
                    .or_else(|| kv.strip_prefix("id="))
            })
            .and_then(|v| v.parse::<i64>().ok());
        if let (Some(db), Some(id)) = (crate::meta_db::global(), id) {
            if let Ok(rows) = db.list_records() {
                if let Some((_, _, file, _, _, _, _)) = rows.into_iter().find(|r| r.0 == id) {
                    if let Ok(data) = std::fs::read(&file) {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nContent-Disposition: attachment\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        socket.write_all(header.as_bytes()).await?;
                        socket.write_all(&data).await?;
                        return Ok(());
                    }
                }
            }
        }
        return respond_text(&mut socket, 404, "text/plain", "not found").await;
    }
    if path == "/api/record/download" {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        if let Some(id) = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("id="))
            .and_then(|v| v.parse::<i64>().ok())
        {
            if let Some(db) = crate::meta_db::global() {
                if let Ok(rows) = db.list_records() {
                    if let Some((_, _, file, _, _, _, _)) = rows.into_iter().find(|r| r.0 == id) {
                        let data = match std::fs::read(&file) {
                            Ok(d) => d,
                            Err(_) => {
                                return respond_text(&mut socket, 404, "text/plain", "not found")
                                    .await;
                            }
                        };
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        socket.write_all(header.as_bytes()).await?;
                        socket.write_all(&data).await?;
                        return Ok(());
                    }
                }
            }
            return respond_text(&mut socket, 404, "text/plain", "not found").await;
        }
        let rel = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("path="))
            .unwrap_or("");
        let Some(p) = safe_record_path(rel) else {
            return respond_text(&mut socket, 404, "text/plain", "not found").await;
        };
        let data = match std::fs::read(&p) {
            Ok(d) => d,
            Err(_) => return respond_text(&mut socket, 404, "text/plain", "not found").await,
        };
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            data.len()
        );
        socket.write_all(header.as_bytes()).await?;
        socket.write_all(&data).await?;
        return Ok(());
    }
    if path == "/api/record/delete" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        if let Some(id) = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("id="))
            .and_then(|v| v.parse::<i64>().ok())
        {
            let mut removed = false;
            if let Some(db) = crate::meta_db::global() {
                if let Ok(Some(file)) = db.delete_record(id) {
                    removed = remove_record_path(&file);
                }
            }
            return respond_json(
                &mut socket,
                200,
                &json!({"code":0,"id":id,"removed":removed}),
            )
            .await;
        }
        let rel = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("path="))
            .unwrap_or("");
        let ok = safe_record_path(rel)
            .map(|p| std::fs::remove_file(p).is_ok())
            .unwrap_or(false);
        return respond_json(&mut socket, 200, &json!({"code":0,"removed":ok})).await;
    }
    if path == "/api/stream/alias/list" {
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":state.streams.aliases()}),
        )
        .await;
    }
    if path == "/api/stream/alias" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let stream_path = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("streamPath="))
            .unwrap_or("");
        let alias = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("alias="))
            .unwrap_or("");
        let ok = state.streams.set_alias(stream_path, alias);
        crate::audit::log(&caller, &role, "stream.alias", alias, ok);
        return respond_json(&mut socket, 200, &json!({"code":0,"success":ok})).await;
    }
    if path == "/api/stream/alias/delete" {
        if method != "POST" && method != "DELETE" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let alias = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("alias=")))
            .unwrap_or("");
        let ok = state.streams.remove_alias(alias);
        crate::audit::log(&caller, &role, "stream.alias.delete", alias, ok);
        return respond_json(&mut socket, 200, &json!({"code":0,"removed":ok})).await;
    }
    if path == "/api/storage/schemas" {
        return respond_json(&mut socket, 200, &json!({"code":0,"data":{"tables":[
            "streams","rooms","kv","records","alarms","proxies","push_proxies","onvif_devices","alarm_rules","tenants"
        ]}})).await;
    }
    if path == "/api/alarm/list" {
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"list":crate::alarms::list(),"armed":crate::alarms::armed()}}),
        )
        .await;
    }
    if path == "/api/alarm/clear" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"cleared":crate::alarms::clear()}),
        )
        .await;
    }
    if path == "/api/alarm/arming" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let enabled = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("enabled=")))
            .map(|v| v == "true" || v == "1")
            .unwrap_or(true);
        crate::alarms::arm(enabled);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"armed":crate::alarms::armed()}),
        )
        .await;
    }
    if path == "/api/alarm/add" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let val = |k: &str| q.split('&').find_map(|kv| kv.strip_prefix(k)).unwrap_or("");
        let alarm = crate::alarms::add(
            val("code="),
            val("severity="),
            val("message="),
            val("stream="),
        );
        return respond_json(&mut socket, 200, &json!({"code":0,"alarm":alarm})).await;
    }
    if path == "/api/alarm/rules" {
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"list":crate::alarms::list_rules()}}),
        )
        .await;
    }
    if path == "/api/alarm/rules/add" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let val = |k: &str| q.split('&').find_map(|kv| kv.strip_prefix(k)).unwrap_or("");
        let threshold = val("threshold=").parse::<f64>().unwrap_or(0.0);
        let duration = val("duration=").parse::<u64>().unwrap_or(5);
        let rule = crate::alarms::add_rule(
            val("stream="),
            val("metric="),
            threshold,
            duration,
            val("severity="),
        );
        return respond_json(&mut socket, 200, &json!({"code":0,"rule":rule})).await;
    }
    if path == "/api/alarm/rules/delete" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let id = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("id=")))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"deleted":crate::alarms::delete_rule(id)}),
        )
        .await;
    }
    if let Some(rest) = path.strip_prefix("/api/secret/") {
        let (kind, stream_path) = rest.split_once('/').unwrap_or(("", ""));
        let expire = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("expire=")))
            .and_then(|v| u64::from_str_radix(v, 16).ok())
            .unwrap_or_else(|| crate::time::now_ms() as u64 / 1000 + 300);
        let key = match kind {
            "publish" => crate::signed_auth::publish_key(),
            "subscribe" => crate::signed_auth::subscribe_key(),
            _ => None,
        };
        let Some(key) = key else {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":"signing key not configured"}),
            )
            .await;
        };
        return respond_json(&mut socket, 200, &json!({"code":0,"expire":format!("{expire:x}"),"secret":crate::signed_auth::sign(&key, stream_path, expire)})).await;
    }
    if path == "/api/proxy/pull/list" {
        let stats = crate::pull_proxy::sample(&state.streams);
        let list: Vec<_> = crate::pull_proxy::list()
            .into_iter()
            .map(|p| {
                let mut v = serde_json::to_value(&p).unwrap_or_default();
                if let Some((bytes, subscribers, kbps)) = stats.get(&p.id) {
                    v["bytes"] = json!(bytes);
                    v["subscribers"] = json!(subscribers);
                    v["bitrate_kbps"] = json!(kbps);
                }
                v
            })
            .collect();
        return respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":list}})).await;
    }
    if path == "/api/proxy/pull/start" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let stream = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("stream="))
            .unwrap_or("");
        let url = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("url="))
            .unwrap_or("");
        let Some((app, name)) = stream.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "stream=app/name required").await;
        };
        if url.is_empty() {
            return respond_text(&mut socket, 400, "text/plain", "url required").await;
        }
        let id = crate::pull_proxy::start(
            state.streams.clone(),
            app.to_string(),
            name.to_string(),
            url.to_string(),
            q.split('&')
                .find_map(|kv| kv.strip_prefix("record="))
                .is_some_and(|v| v == "1" || v == "true"),
            q.split('&')
                .find_map(|kv| kv.strip_prefix("idle="))
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0),
        );
        return respond_json(&mut socket, 200, &json!({"code":0,"id":id})).await;
    }
    if path == "/api/proxy/pull/stop" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let id = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("id=")))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let ok = crate::pull_proxy::stop(id, &state.streams);
        return respond_json(&mut socket, 200, &json!({"code":0,"stopped":ok})).await;
    }
    if path == "/api/proxy/srt/start" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let val = |k: &str| q.split('&').find_map(|kv| kv.strip_prefix(k)).unwrap_or("");
        let (app, name) = val("stream=").split_once('/').unwrap_or(("", ""));
        let url = val("url=");
        if app.is_empty() || url.is_empty() {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":"stream=app/name and url required"}),
            )
            .await;
        }
        let sid = if val("stream_id=").is_empty() {
            "live/test"
        } else {
            val("stream_id=")
        };
        return match crate::srt_proxy::start(state.streams.clone(), app, name, url, sid) {
            Some(id) => respond_json(&mut socket, 200, &json!({"code":0,"id":id})).await,
            None => {
                respond_json(
                    &mut socket,
                    404,
                    &json!({"code":404,"message":"stream not found"}),
                )
                .await
            }
        };
    }
    if path == "/api/proxy/srt/stop" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let id = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("id=")))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"stopped":crate::srt_proxy::stop(id)}),
        )
        .await;
    }
    if path == "/api/proxy/srt/list" {
        return respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":crate::srt_proxy::list_json(),"ids":crate::srt_proxy::list()}})).await;
    }
    if path == "/api/proxy/push/list" {
        let stats = crate::push_proxy::sample(&state.streams);
        let list: Vec<_> = crate::push_proxy::list()
            .into_iter()
            .map(|p| {
                let mut v = serde_json::to_value(&p).unwrap_or_default();
                if let Some((bytes, subscribers, kbps)) = stats.get(&p.id) {
                    v["bytes"] = json!(bytes);
                    v["subscribers"] = json!(subscribers);
                    v["bitrate_kbps"] = json!(kbps);
                }
                v
            })
            .collect();
        return respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":list}})).await;
    }
    if path == "/api/proxy/push/start" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let stream = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("stream="))
            .unwrap_or("");
        let url = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("url="))
            .unwrap_or("");
        let Some((app, name)) = stream.split_once('/') else {
            return respond_text(&mut socket, 400, "text/plain", "stream=app/name required").await;
        };
        if url.is_empty() {
            return respond_text(&mut socket, 400, "text/plain", "url required").await;
        }
        return match crate::push_proxy::start(state.streams.clone(), app, name, url) {
            Some(id) => respond_json(&mut socket, 200, &json!({"code":0,"id":id})).await,
            None => respond_text(&mut socket, 404, "text/plain", "stream not found").await,
        };
    }
    if path == "/api/proxy/push/stop" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let id = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("id=")))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"stopped":crate::push_proxy::stop(id)}),
        )
        .await;
    }
    if let Some(rest) = path.strip_prefix("/api/proxy/pull/info/") {
        let id = rest
            .split('/')
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        return match crate::pull_proxy::get(id) {
            Some(p) => {
                let mut v = serde_json::to_value(&p).unwrap_or_default();
                if let Some((app, name)) = p.stream.split_once('/') {
                    if let Some(s) = state.streams.get(app, name) {
                        let sj = s.json();
                        v["bytes"] = sj["bytes"].clone();
                        v["subscribers"] = sj["subscribers"].clone();
                        v["cached_tags"] = sj["cached_tags"].clone();
                    }
                }
                respond_json(&mut socket, 200, &json!({"code":0,"data":v})).await
            }
            None => respond_text(&mut socket, 404, "text/plain", "not found").await,
        };
    }
    if let Some(rest) = path.strip_prefix("/api/record/info/") {
        let id = rest
            .split('/')
            .next()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        let rec = crate::meta_db::global().and_then(|db| db.get_record(id).ok().flatten());
        return match rec {
            Some((id, stream, file, kind, start, end, size)) => respond_json(
                &mut socket,
                200,
                &json!({"code":0,"data":{"id":id,"stream":stream,"path":file,"type":kind,"start":start,"end":end,"duration":end.saturating_sub(start),"size":size}}),
            )
            .await,
            None => respond_text(&mut socket, 404, "text/plain", "not found").await,
        };
    }
    if path == "/api/gb28181/list" || path == "/api/gb28181/devices" {
        return match crate::gb_state() {
            Some(s) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":s.devices_json(),"count":s.device_count()}),
                )
                .await
            }
            None => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"devices":[]},"count":0}),
                )
                .await
            }
        };
    }
    if path == "/api/gb28181/stats" {
        return match crate::gb_state() {
            Some(s) => {
                let m = s.media_stats();
                respond_json(&mut socket, 200, &json!({"code":0,"data":{"rtp_packets":m.rtp_packets,"ps_packets":m.ps_packets,"bytes":m.bytes}})).await
            }
            None => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"rtp_packets":0,"ps_packets":0,"bytes":0}}),
                )
                .await
            }
        };
    }
    if path == "/api/gb28181/playback" {
        if method == "POST" {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let paused = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("paused="))
                .map(|v| v == "true" || v == "1");
            let speed = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("speed="))
                .and_then(|v| v.parse::<f32>().ok());
            let range = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("range="))
                .map(|v| v.to_string());
            if let Some(s) = crate::gb_state() {
                s.set_playback_state(paused, speed, range);
            }
        }
        return match crate::gb_state() {
            Some(s) => {
                let p = s.playback();
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"paused":p.paused,"speed":p.speed,"range":p.range}}),
                )
                .await
            }
            None => respond_json(&mut socket, 200, &json!({"code":0,"data":{}})).await,
        };
    }
    if path == "/api/gb28181/ptz" {
        if method == "POST" {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            if let Some(cmd) = q.split('&').find_map(|kv| kv.strip_prefix("cmd=")) {
                if let Some(s) = crate::gb_state() {
                    if let Some(device) = q.split('&').find_map(|kv| kv.strip_prefix("device=")) {
                        if let Err(e) = s.send_ptz(device, cmd).await {
                            return respond_json(
                                &mut socket,
                                502,
                                &json!({"code":502,"message":e.to_string()}),
                            )
                            .await;
                        }
                    } else {
                        s.set_ptz_cmd(cmd);
                    }
                }
            }
        }
        return match crate::gb_state() {
            Some(s) => respond_json(&mut socket, 200, &json!({"code":0,"last":s.last_ptz()})).await,
            None => respond_json(&mut socket, 200, &json!({"code":0,"last":null})).await,
        };
    }
    if path == "/api/gb28181/record_info" {
        if method == "POST" {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let device = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("device="))
                .unwrap_or("");
            let sn = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("sn="))
                .unwrap_or("1");
            let start = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("start="))
                .unwrap_or("2026-01-01T00:00:00");
            let end = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("end="))
                .unwrap_or("2026-12-31T23:59:59");
            if !device.is_empty() {
                if let Some(s) = crate::gb_state() {
                    if let Err(e) = s.send_record_info(device, sn, start, end).await {
                        return respond_json(
                            &mut socket,
                            502,
                            &json!({"code":502,"message":e.to_string()}),
                        )
                        .await;
                    }
                }
            }
            return respond_json(&mut socket, 200, &json!({"code":0,"device":device})).await;
        }
        return match crate::gb_state() {
            Some(s) => {
                respond_text(&mut socket, 200, "application/xml", &s.last_record_info()).await
            }
            None => respond_text(&mut socket, 404, "text/plain", "gb28181 disabled").await,
        };
    }
    if path == "/api/gb28181/record_items" {
        return match crate::gb_state() {
            Some(s) => {
                respond_json(&mut socket, 200, &json!({"code":0,"data":s.record_items()})).await
            }
            None => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"count":0,"items":[]}}),
                )
                .await
            }
        };
    }
    if path == "/api/gb28181/catalog/channels" {
        return match crate::gb_state() {
            Some(s) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":s.catalog_channels()}),
                )
                .await
            }
            None => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":{"count":0,"channels":[]}}),
                )
                .await
            }
        };
    }
    if path == "/api/gb28181/catalog" {
        if method == "POST" {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let device = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("device="))
                .unwrap_or("");
            let sn = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("sn="))
                .unwrap_or("1");
            if !device.is_empty() {
                if let Some(s) = crate::gb_state() {
                    if let Err(e) = s.send_catalog(device, sn).await {
                        return respond_json(
                            &mut socket,
                            502,
                            &json!({"code":502,"message":e.to_string()}),
                        )
                        .await;
                    }
                }
            }
            return respond_json(&mut socket, 200, &json!({"code":0,"device":device,"sn":sn}))
                .await;
        }
        return match crate::gb_state() {
            Some(s) => respond_text(&mut socket, 200, "application/xml", &s.last_catalog()).await,
            None => respond_text(&mut socket, 404, "text/plain", "gb28181 disabled").await,
        };
    }
    if path == "/api/gb28181/broadcast/audio" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let device = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("device="))
            .unwrap_or("");
        let secs = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("secs="))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(2);
        return match crate::gb_state() {
            Some(s) => match s.send_broadcast_audio(device, secs).await {
                Ok(packets) => {
                    respond_json(&mut socket, 200, &json!({"code":0,"packets":packets})).await
                }
                Err(e) => {
                    respond_json(
                        &mut socket,
                        502,
                        &json!({"code":502,"message":e.to_string()}),
                    )
                    .await
                }
            },
            None => {
                respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"gb28181 disabled"}),
                )
                .await
            }
        };
    }
    if path == "/api/gb28181/playback/invite" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let device = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("device="))
            .unwrap_or("");
        let start = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("start="))
            .unwrap_or("0");
        let end = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("end="))
            .unwrap_or("0");
        return match crate::gb_state() {
            Some(s) => match s.send_playback(device, start, end).await {
                Ok(()) => {
                    respond_json(&mut socket, 200, &json!({"code":0,"last":s.last_invite()})).await
                }
                Err(e) => {
                    respond_json(
                        &mut socket,
                        502,
                        &json!({"code":502,"message":e.to_string()}),
                    )
                    .await
                }
            },
            None => {
                respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"gb28181 disabled"}),
                )
                .await
            }
        };
    }
    if path == "/api/gb28181/broadcast" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let device = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("device="))
            .unwrap_or("");
        return match crate::gb_state() {
            Some(s) => match s.send_broadcast(device).await {
                Ok(()) => {
                    respond_json(&mut socket, 200, &json!({"code":0,"last":s.last_invite()})).await
                }
                Err(e) => {
                    respond_json(
                        &mut socket,
                        502,
                        &json!({"code":502,"message":e.to_string()}),
                    )
                    .await
                }
            },
            None => {
                respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"gb28181 disabled"}),
                )
                .await
            }
        };
    }
    if path == "/api/gb28181/bye" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let device = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("device="))
            .unwrap_or("");
        return match crate::gb_state() {
            Some(s) => match s.send_bye(device).await {
                Ok(()) => respond_json(&mut socket, 200, &json!({"code":0})).await,
                Err(e) => {
                    respond_json(
                        &mut socket,
                        404,
                        &json!({"code":404,"message":e.to_string()}),
                    )
                    .await
                }
            },
            None => {
                respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"gb28181 disabled"}),
                )
                .await
            }
        };
    }
    if path == "/api/gb28181/invite" {
        if method == "POST" {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let device = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("device="))
                .unwrap_or("");
            let stream = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("live/test");
            if !device.is_empty() {
                if let Some(s) = crate::gb_state() {
                    if let Err(e) = s.send_invite(device, stream).await {
                        return respond_json(
                            &mut socket,
                            502,
                            &json!({"code":502,"message":e.to_string()}),
                        )
                        .await;
                    }
                }
            }
        }
        return match crate::gb_state() {
            Some(s) => {
                respond_json(&mut socket, 200, &json!({"code":0,"last":s.last_invite()})).await
            }
            None => respond_json(&mut socket, 200, &json!({"code":0,"last":""})).await,
        };
    }
    if path == "/api/device/list" || path == "/api/device/gb28181/list" {
        return match crate::gb_state() {
            Some(state) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"data":state.devices_json()}),
                )
                .await
            }
            None => respond_json(&mut socket, 200, &json!({"code":0,"data":{"devices":[]}})).await,
        };
    }
    if let Some(action) = path.strip_prefix("/onvif/api/") {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let arg = |name: &str| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
                .unwrap_or("")
        };
        let endpoint = arg("endpoint");
        let profile = if arg("profileToken").is_empty() {
            "profile1"
        } else {
            arg("profileToken")
        };
        let result: Result<Value, String> = match action {
            "list" => {
                let statuses = crate::onvif_api::statuses();
                let list: Vec<Value> = crate::onvif_api::list()
                    .into_iter()
                    .map(|d| {
                        let (status, last_seen) = statuses
                            .get(&d.endpoint)
                            .cloned()
                            .unwrap_or_else(|| ("unknown".to_string(), 0));
                        let mut value = serde_json::to_value(&d).unwrap_or(Value::Null);
                        value["status"] = json!(status);
                        value["last_seen"] = json!(last_seen);
                        value
                    })
                    .collect();
                Ok(json!({"code":0,"data":{"list":list}}))
            }
            "adddevice" => {
                if crate::onvif_api::add(endpoint, arg("user"), arg("password")) {
                    Ok(json!({"code":0,"endpoint":endpoint}))
                } else {
                    Err("device exists or invalid endpoint".to_string())
                }
            }
            "deldevice" => Ok(json!({
                "code":0,
                "removed":crate::onvif_api::remove(endpoint)
            })),
            "status" => match crate::onvif_api::client(endpoint) {
                Some(client) => match client.get_device_information().await {
                    Ok(xml) => {
                        crate::onvif_api::record_status(endpoint, "online");
                        Ok(json!({"code":0,"xml":xml}))
                    }
                    Err(e) => {
                        crate::onvif_api::record_status(endpoint, "offline");
                        Err(e.to_string())
                    }
                },
                None => {
                    crate::onvif_api::record_status(endpoint, "offline");
                    Err("device not registered".to_string())
                }
            },
            "services" => crate::onvif_api::services(endpoint).await.map(|xml| {
                let list: Vec<Value> = crate::onvif_api::parse_services(&xml)
                    .into_iter()
                    .map(|(namespace, xaddr)| json!({"namespace":namespace,"xaddr":xaddr}))
                    .collect();
                json!({"code":0,"xml":xml,"data":{"list":list}})
            }),
            "capability" => crate::onvif_api::capability(endpoint)
                .await
                .map(|xml| json!({"code":0,"xml":xml})),
            "ptzPreset" => {
                crate::onvif_api::ptz_soap(endpoint, &crate::onvif_api::ptz_presets_body(profile))
                    .await
                    .map(|xml| json!({"code":0,"xml":xml}))
            }
            "gotoPtzPreset" => crate::onvif_api::ptz_soap(
                endpoint,
                &crate::onvif_api::ptz_goto_body(profile, arg("presetToken")),
            )
            .await
            .map(|xml| json!({"code":0,"xml":xml})),
            "removePtzPreset" => crate::onvif_api::ptz_soap(
                endpoint,
                &crate::onvif_api::ptz_remove_body(profile, arg("presetToken")),
            )
            .await
            .map(|xml| json!({"code":0,"xml":xml})),
            "setPtzPreset" => crate::onvif_api::ptz_soap(
                endpoint,
                &crate::onvif_api::ptz_set_body(profile, arg("presetName")),
            )
            .await
            .map(|xml| json!({"code":0,"xml":xml})),
            "pull" | "close" | "ptz" => {
                return respond_redirect(&mut socket, &format!("/api/onvif/{action}?{q}")).await;
            }
            "imageProfile" => {
                let service = if arg("serviceUrl").is_empty() {
                    crate::onvif_api::imaging_service_url(endpoint)
                } else {
                    arg("serviceUrl").to_string()
                };
                crate::onvif_api::imaging_get(endpoint, &service, profile)
                    .await
                    .map(|xml| json!({"code":0,"xml":xml}))
            }
            "setImageProfile" => {
                let settings = arg("settings");
                if settings.is_empty() {
                    return respond_json(
                        &mut socket,
                        400,
                        &json!({"code":400,"message":"settings XML required"}),
                    )
                    .await;
                }
                let service = if arg("serviceUrl").is_empty() {
                    crate::onvif_api::imaging_service_url(endpoint)
                } else {
                    arg("serviceUrl").to_string()
                };
                crate::onvif_api::imaging_set(endpoint, &service, profile, settings)
                    .await
                    .map(|xml| json!({"code":0,"xml":xml}))
            }
            _ => Err(format!("unknown ONVIF action: {action}")),
        };
        return match result {
            Ok(v) => respond_json(&mut socket, 200, &v).await,
            Err(e) => respond_json(&mut socket, 400, &json!({"code":400,"message":e})).await,
        };
    }
    if path == "/api/onvif/device/discover" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let timeout = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("timeout=")))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(2)
            .clamp(1, 10);
        let found = m7s_plugin_onvif::client::discover(std::time::Duration::from_secs(timeout))
            .await
            .unwrap_or_default();
        let mut added = 0;
        for d in &found {
            if crate::onvif_api::add(&d.endpoint, "", "") {
                added += 1;
            }
        }
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"found":found.len(),"added":added,"devices":crate::onvif_api::list()}),
        )
        .await;
    }
    if path == "/api/onvif/profiles" {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let endpoint = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("endpoint="))
            .unwrap_or("");
        let Some(client) = crate::onvif_api::client(endpoint) else {
            return respond_text(&mut socket, 404, "text/plain", "device not found").await;
        };
        return match client.get_profiles().await {
            Ok(xml) => respond_text(&mut socket, 200, "application/xml", &xml).await,
            Err(e) => {
                respond_json(
                    &mut socket,
                    502,
                    &json!({"code":502,"message":e.to_string()}),
                )
                .await
            }
        };
    }
    if path == "/api/onvif/channels" {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let endpoint = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("endpoint="))
            .unwrap_or("");
        let Some(client) = crate::onvif_api::client(endpoint) else {
            return respond_text(&mut socket, 404, "text/plain", "device not found").await;
        };
        return match client.get_profiles().await {
            Ok(xml) => {
                let list: Vec<_> = crate::onvif_api::parse_profiles(&xml)
                    .into_iter()
                    .map(|(token, name)| json!({"token":token,"name":name}))
                    .collect();
                respond_json(&mut socket, 200, &json!({"code":0,"data":{"list":list}})).await
            }
            Err(e) => {
                respond_json(
                    &mut socket,
                    502,
                    &json!({"code":502,"message":e.to_string()}),
                )
                .await
            }
        };
    }
    if path == "/api/onvif/device/list" {
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"list":crate::onvif_api::list()}}),
        )
        .await;
    }
    if path == "/api/onvif/device/add" || path == "/api/onvif/device/remove" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let endpoint = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("endpoint="))
            .unwrap_or("");
        let ok = if path.ends_with("/add") {
            crate::onvif_api::add(
                endpoint,
                q.split('&')
                    .find_map(|kv| kv.strip_prefix("user="))
                    .unwrap_or(""),
                q.split('&')
                    .find_map(|kv| kv.strip_prefix("password="))
                    .unwrap_or(""),
            )
        } else {
            crate::onvif_api::remove(endpoint)
        };
        return respond_json(&mut socket, 200, &json!({"code":0,"ok":ok})).await;
    }
    if path == "/api/onvif/stream" {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let endpoint = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("endpoint="))
            .unwrap_or("");
        let profile = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("profile="))
            .unwrap_or("profile1");
        let Some(client) = crate::onvif_api::client(endpoint) else {
            return respond_text(&mut socket, 404, "text/plain", "device not found").await;
        };
        return match client.get_stream_uri(profile).await {
            Ok(uri) => respond_json(&mut socket, 200, &json!({"code":0,"uri":uri})).await,
            Err(e) => {
                respond_json(
                    &mut socket,
                    502,
                    &json!({"code":502,"message":e.to_string()}),
                )
                .await
            }
        };
    }
    if path == "/api/onvif/ptz" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let endpoint = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("endpoint="))
            .unwrap_or("");
        let num = |k: &str| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix(k))
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0)
        };
        let Some(client) = crate::onvif_api::client(endpoint) else {
            return respond_text(&mut socket, 404, "text/plain", "device not found").await;
        };
        return match client
            .continuous_move(num("x="), num("y="), num("zoom="))
            .await
        {
            Ok(_) => respond_json(&mut socket, 200, &json!({"code":0})).await,
            Err(e) => {
                respond_json(
                    &mut socket,
                    502,
                    &json!({"code":502,"message":e.to_string()}),
                )
                .await
            }
        };
    }
    if path == "/api/config/record" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let mut cfg = match crate::config::reload() {
            Ok(c) => c,
            Err(e) => {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":e.to_string()}),
                )
                .await;
            }
        };
        if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("enabled=")) {
            cfg.record.enabled = v == "true" || v == "1";
        }
        if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("dir=")) {
            cfg.record.dir = v.to_string();
        }
        if let Err(e) = crate::config::save(&cfg) {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":e.to_string()}),
            )
            .await;
        }
        if let Some(rec) = crate::record::global() {
            rec.reload(cfg.record.clone());
        }
        let record = cfg.record.clone();
        crate::replace_config(cfg);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"record":{"enabled":record.enabled,"dir":record.dir}}),
        )
        .await;
    }
    if path == "/api/config/rtmp" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let mut cfg = match crate::config::reload() {
            Ok(c) => c,
            Err(e) => {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":e.to_string()}),
                )
                .await;
            }
        };
        if let Some(v) = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("chunk_size="))
            .and_then(|v| v.parse::<usize>().ok())
        {
            cfg.rtmp.chunk_size = v.clamp(1, 65536);
        }
        if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("enabled=")) {
            cfg.rtmp.enabled = v == "true" || v == "1";
        }
        if let Err(e) = crate::config::save(&cfg) {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":e.to_string()}),
            )
            .await;
        }
        m7s_plugin_rtmp::server::set_chunk_size(cfg.rtmp.chunk_size);
        let chunk_size = cfg.rtmp.chunk_size;
        crate::replace_config(cfg);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"rtmp":{"chunk_size":chunk_size},"note":"applies to new connections"}),
        )
        .await;
    }
    if path == "/api/config/cluster" || path == "/api/config/gb28181" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let mut cfg = match crate::config::reload() {
            Ok(c) => c,
            Err(e) => {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":e.to_string()}),
                )
                .await;
            }
        };
        if path.ends_with("cluster") {
            if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("enabled=")) {
                cfg.cluster.enabled = v == "true" || v == "1";
            }
            if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("node_id=")) {
                cfg.cluster.node_id = v.to_string();
            }
            if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("advertise=")) {
                cfg.cluster.advertise = v.to_string();
            }
            if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("seeds=")) {
                cfg.cluster.seeds = v
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect();
            }
            if let Some(v) = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("shard_redirect="))
            {
                cfg.cluster.shard_redirect = v == "true" || v == "1";
            }
        } else {
            if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("enabled=")) {
                cfg.gb28181.enabled = v == "true" || v == "1";
            }
            if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("domain=")) {
                cfg.gb28181.domain = v.to_string();
            }
            if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("password=")) {
                cfg.gb28181.password = v.to_string();
            }
            if let Some(v) = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("media_port="))
                .and_then(|v| v.parse().ok())
            {
                cfg.gb28181.media_port = v;
            }
        }
        if let Err(e) = crate::config::save(&cfg) {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":e.to_string()}),
            )
            .await;
        }
        let kind = if path.ends_with("cluster") {
            "cluster"
        } else {
            "gb28181"
        };
        let note = if kind == "cluster" {
            state.cluster.reload(cfg.cluster.clone());
            "cluster reloaded; relay sessions unchanged"
        } else {
            "restart required"
        };
        crate::replace_config(cfg);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"section":kind,"note":note}),
        )
        .await;
    }
    if path == "/api/config/hls" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let mut cfg = match crate::config::reload() {
            Ok(c) => c,
            Err(e) => {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":e.to_string()}),
                )
                .await;
            }
        };
        if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("enabled=")) {
            cfg.hls.enabled = v == "true" || v == "1";
        }
        if let Some(v) = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("segment_secs="))
            .and_then(|v| v.parse().ok())
        {
            cfg.hls.segment_secs = v;
        }
        if let Some(v) = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("max_segments="))
            .and_then(|v| v.parse().ok())
        {
            cfg.hls.max_segments = v;
        }
        if let Some(v) = q.split('&').find_map(|kv| kv.strip_prefix("key=")) {
            cfg.hls.key = v.to_string();
        }
        if let Err(e) = crate::config::save(&cfg) {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":e.to_string()}),
            )
            .await;
        }
        state.hls.reload(cfg.hls.clone());
        let hls = cfg.hls.clone();
        crate::replace_config(cfg);
        crate::audit::log(&caller, &role, "config.hls", "hls", true);
        return respond_json(&mut socket, 200, &json!({"code":0,"hls":{"enabled":hls.enabled,"segment_secs":hls.segment_secs,"max_segments":hls.max_segments}})).await;
    }
    if path == "/api/config/schema" {
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":crate::config::schema()}),
        )
        .await;
    }
    if path == "/api/config/json" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        let mut cfg: crate::config::Config = match serde_json::from_str(request_body) {
            Ok(c) => c,
            Err(e) => {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":e.to_string()}),
                )
                .await;
            }
        };
        // Preserve secrets that the read API redacted as `***`.
        if let Ok(old) = crate::config::reload() {
            if cfg.auth.api_token == "***" {
                cfg.auth.api_token = old.auth.api_token;
            }
            if cfg.auth.publish_key == "***" {
                cfg.auth.publish_key = old.auth.publish_key;
            }
            if cfg.gb28181.password == "***" {
                cfg.gb28181.password = old.gb28181.password;
            }
            if cfg.hls.key == "***" {
                cfg.hls.key = old.hls.key;
            }
        }
        if let Err(e) = cfg.validate() {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":e.to_string()}),
            )
            .await;
        }
        if let Err(e) = crate::config::save(&cfg) {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":e.to_string()}),
            )
            .await;
        }
        state.hls.reload(cfg.hls.clone());
        crate::replace_config(cfg);
        crate::audit::log(&caller, &role, "config.write", "json", true);
        return respond_json(&mut socket, 200, &json!({"code":0})).await;
    }
    if path == "/api/config/yaml/all" {
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        return respond_text(&mut socket, 200, "application/yaml", &crate::config_yaml()).await;
    }
    if path == "/api/config/json/all" {
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        return respond_json(&mut socket, 200, &crate::config_value()).await;
    }
    if let Some(name) = path.strip_prefix("/api/config/json/") {
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        let value = crate::config_value();
        return match value.get(name) {
            Some(v) => respond_json(&mut socket, 200, v).await,
            None => respond_text(&mut socket, 404, "text/plain", "config not found").await,
        };
    }
    if let Some(rest) = path.strip_prefix("/vod/") {
        let (id, file) = rest.split_once('/').unwrap_or((rest, ""));
        let id = id.parse::<i64>().ok().unwrap_or(0);
        let rec = crate::meta_db::global().and_then(|db| db.get_record(id).ok().flatten());
        let Some((_, _, dir, kind, _, _, _)) = rec else {
            return respond_text(&mut socket, 404, "text/plain", "not found").await;
        };
        if kind != "hls" {
            return respond_text(&mut socket, 404, "text/plain", "not HLS recording").await;
        }
        let root = match std::fs::canonicalize(&dir) {
            Ok(p) => p,
            Err(_) => return respond_text(&mut socket, 404, "text/plain", "not found").await,
        };
        let target_path = match std::fs::canonicalize(root.join(file)) {
            Ok(p) => p,
            Err(_) => return respond_text(&mut socket, 404, "text/plain", "not found").await,
        };
        if !target_path.starts_with(&root) || !target_path.is_file() {
            return respond_text(&mut socket, 404, "text/plain", "not found").await;
        }
        let data = match std::fs::read(&target_path) {
            Ok(d) => d,
            Err(_) => return respond_text(&mut socket, 404, "text/plain", "not found").await,
        };
        let ctype = if file.ends_with(".m3u8") {
            "application/vnd.apple.mpegurl"
        } else {
            "video/mp2t"
        };
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
            data.len()
        );
        socket.write_all(header.as_bytes()).await?;
        socket.write_all(&data).await?;
        return Ok(());
    }
    if path == "/mcp" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let req: Value = match serde_json::from_str(request_body) {
            Ok(v) => v,
            Err(e) => return respond_json(
                &mut socket,
                400,
                &json!({"jsonrpc":"2.0","error":{"code":-32700,"message":e.to_string()},"id":null}),
            )
            .await,
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let result = match method {
            "initialize" => json!({
                "protocolVersion":"2024-11-05",
                "capabilities":{"tools":{}},
                "serverInfo":{"name":"m7s-rs","version":env!("CARGO_PKG_VERSION")}
            }),
            "notifications/initialized" => Value::Null,
            "ping" => json!({}),
            "tools/list" => json!({"tools":[
                {"name":"list_streams","description":"List active streams","inputSchema":{"type":"object","properties":{}}},
                {"name":"get_stream","description":"Get one stream","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}},
                {"name":"system_info","description":"Server system info","inputSchema":{"type":"object","properties":{}}},
                {"name":"summary","description":"Streams/proxies/records/alarms counters","inputSchema":{"type":"object","properties":{}}},
                {"name":"list_records","description":"List recording catalog","inputSchema":{"type":"object","properties":{}}},
                {"name":"list_proxies","description":"List pull and push proxies","inputSchema":{"type":"object","properties":{}}},
                {"name":"list_alarms","description":"List alarms","inputSchema":{"type":"object","properties":{}}},
                {"name":"stop_stream","description":"Remove a stream","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}},
                {"name":"start_pull","description":"Start RTSP pull proxy","inputSchema":{"type":"object","properties":{"stream":{"type":"string"},"url":{"type":"string"},"idle":{"type":"number"},"record":{"type":"boolean"}},"required":["stream","url"]}},
                {"name":"stop_pull","description":"Stop RTSP pull proxy","inputSchema":{"type":"object","properties":{"id":{"type":"number"}},"required":["id"]}},
                {"name":"start_push","description":"Start RTMP push proxy","inputSchema":{"type":"object","properties":{"stream":{"type":"string"},"url":{"type":"string"}},"required":["stream","url"]}},
                {"name":"stop_push","description":"Stop RTMP push proxy","inputSchema":{"type":"object","properties":{"id":{"type":"number"}},"required":["id"]}},
                {"name":"start_srt","description":"Push a stream to an SRT listener","inputSchema":{"type":"object","properties":{"stream":{"type":"string"},"url":{"type":"string"},"stream_id":{"type":"string"}},"required":["stream","url"]}},
                {"name":"stop_srt","description":"Stop SRT push proxy","inputSchema":{"type":"object","properties":{"id":{"type":"number"}},"required":["id"]}},
                {"name":"list_srt","description":"List SRT push proxies","inputSchema":{"type":"object","properties":{}}},
                {"name":"set_alias","description":"Set a stream alias","inputSchema":{"type":"object","properties":{"stream":{"type":"string"},"alias":{"type":"string"}},"required":["stream","alias"]}},
                {"name":"delete_alias","description":"Delete a stream alias","inputSchema":{"type":"object","properties":{"alias":{"type":"string"}},"required":["alias"]}},
                {"name":"delete_record","description":"Delete a recording by catalog id","inputSchema":{"type":"object","properties":{"id":{"type":"number"}},"required":["id"]}},
                {"name":"cleanup_records","description":"Delete recordings older than N days","inputSchema":{"type":"object","properties":{"days":{"type":"number"}}}},
                {"name":"arming","description":"Enable/disable alarms","inputSchema":{"type":"object","properties":{"enabled":{"type":"boolean"}},"required":["enabled"]}},
                {"name":"pause_stream","description":"Pause a stream","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}},
                {"name":"resume_stream","description":"Resume a stream","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}},
                {"name":"get_config","description":"Get redacted configuration","inputSchema":{"type":"object","properties":{}}},
                {"name":"stop_record","description":"Stop a recording job","inputSchema":{"type":"object","properties":{"id":{"type":"number"}},"required":["id"]}},
                {"name":"start_record","description":"Start fMP4 recording for a stream","inputSchema":{"type":"object","properties":{"stream":{"type":"string"},"secs":{"type":"number"}},"required":["stream"]}}
            ]}),
            "tools/call" => {
                let name = req
                    .get("params")
                    .and_then(|p| p.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let args = req
                    .get("params")
                    .and_then(|p| p.get("arguments"))
                    .cloned()
                    .unwrap_or(json!({}));
                let arg = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("");
                let payload = match name {
                    "list_streams" => json!({"streams":state.streams.list()}),
                    "get_stream" => {
                        let path = arg("path");
                        let (app, name) = path.split_once('/').unwrap_or(("", ""));
                        match state.streams.get(app, name) {
                            Some(s) => s.json(),
                            None => json!({"error":"not found"}),
                        }
                    }
                    "system_info" => json!({
                        "cpus":std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
                        "os":std::env::consts::OS,
                        "arch":std::env::consts::ARCH,
                        "rss_mb":crate::proc_stats::rss_mb(),
                        "cpu_secs":crate::proc_stats::cpu_secs(),
                        "cpu_percent":crate::proc_stats::cpu_percent(),
                        "threads":crate::proc_stats::threads(),
                        "version":env!("CARGO_PKG_VERSION"),
                        "streams":state.streams.count()
                    }),
                    "summary" => {
                        let list = state.streams.list();
                        let subscribers: u64 = list
                            .iter()
                            .map(|s| s["subscribers"].as_u64().unwrap_or(0))
                            .sum();
                        json!({
                            "streams":list.len(),
                            "subscribers":subscribers,
                            "pull_proxies":crate::pull_proxy::list().len(),
                            "push_proxies":crate::push_proxy::list().len(),
                            "alarms":crate::alarms::list().len()
                        })
                    }
                    "list_records" => {
                        let rows = crate::meta_db::global()
                            .and_then(|db| db.list_records().ok())
                            .unwrap_or_default();
                        json!({"records":rows.into_iter().map(|(id, stream, file, kind, start, end, size)| json!({
                            "id":id,"stream":stream,"path":file,"type":kind,"start":start,"end":end,"duration":end.saturating_sub(start),"size":size
                        })).collect::<Vec<_>>()})
                    }
                    "list_proxies" => json!({
                        "pull":crate::pull_proxy::list(),
                        "push":crate::push_proxy::list()
                    }),
                    "list_alarms" => {
                        json!({"alarms":crate::alarms::list(),"armed":crate::alarms::armed()})
                    }
                    "stop_stream" => {
                        let path = arg("path");
                        let (app, name) = path.split_once('/').unwrap_or(("", ""));
                        json!({"removed":state.streams.remove(app, name)})
                    }
                    "start_pull" => {
                        let stream = arg("stream");
                        let url = arg("url");
                        let (app, name) = stream.split_once('/').unwrap_or(("", ""));
                        if app.is_empty() || url.is_empty() {
                            json!({"error":"stream/url required"})
                        } else {
                            let idle = args.get("idle").and_then(|v| v.as_u64()).unwrap_or(0);
                            let record = args
                                .get("record")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            let id = crate::pull_proxy::start(
                                state.streams.clone(),
                                app.to_string(),
                                name.to_string(),
                                url.to_string(),
                                record,
                                idle,
                            );
                            json!({"proxy_id":id})
                        }
                    }
                    "stop_pull" => {
                        let id = args.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                        json!({"stopped":crate::pull_proxy::stop(id, &state.streams)})
                    }
                    "start_push" => {
                        let stream = arg("stream");
                        let url = arg("url");
                        let (app, name) = stream.split_once('/').unwrap_or(("", ""));
                        if app.is_empty() || url.is_empty() {
                            json!({"error":"stream/url required"})
                        } else {
                            json!({"proxy_id":crate::push_proxy::start(state.streams.clone(), app, name, url)})
                        }
                    }
                    "stop_push" => {
                        let id = args.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                        json!({"stopped":crate::push_proxy::stop(id)})
                    }
                    "start_srt" => {
                        let stream = arg("stream");
                        let url = arg("url");
                        let stream_id = arg("stream_id");
                        let (app, name) = stream.split_once('/').unwrap_or(("", ""));
                        if app.is_empty() || url.is_empty() {
                            json!({"error":"stream/url required"})
                        } else {
                            let sid = if stream_id.is_empty() {
                                "live/test"
                            } else {
                                stream_id
                            };
                            match crate::srt_proxy::start(
                                state.streams.clone(),
                                app,
                                name,
                                url,
                                sid,
                            ) {
                                Some(id) => json!({"proxy_id":id}),
                                None => json!({"error":"stream not found"}),
                            }
                        }
                    }
                    "stop_srt" => {
                        let id = args.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                        json!({"stopped":crate::srt_proxy::stop(id)})
                    }
                    "list_srt" => json!({"list":crate::srt_proxy::list()}),
                    "set_alias" => {
                        let stream = arg("stream");
                        let alias = arg("alias");
                        json!({"success":state.streams.set_alias(stream, alias)})
                    }
                    "delete_alias" => {
                        let alias = arg("alias");
                        json!({"removed":state.streams.remove_alias(alias)})
                    }
                    "delete_record" => {
                        let id = args.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
                        let mut removed = false;
                        if let Some(db) = crate::meta_db::global() {
                            if let Ok(Some(file)) = db.delete_record(id) {
                                removed = remove_record_path(&file);
                            }
                        }
                        json!({"removed":removed})
                    }
                    "cleanup_records" => {
                        let days = args.get("days").and_then(|v| v.as_u64()).unwrap_or(7);
                        let cutoff = (crate::time::now_ms() as u64)
                            .saturating_sub(days.saturating_mul(86_400_000));
                        let mut removed = 0;
                        if let Some(db) = crate::meta_db::global() {
                            if let Ok(rows) = db.list_records() {
                                for (id, _, file, _, start, _, _) in rows {
                                    if start < cutoff {
                                        let _ = remove_record_path(&file);
                                        let _ = db.delete_record(id);
                                        removed += 1;
                                    }
                                }
                            }
                        }
                        json!({"removed":removed,"days":days})
                    }
                    "arming" => {
                        let enabled = args
                            .get("enabled")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(true);
                        crate::alarms::arm(enabled);
                        json!({"armed":crate::alarms::armed()})
                    }
                    "start_record" => {
                        let path = arg("stream");
                        let secs = args.get("secs").and_then(|v| v.as_u64()).unwrap_or(30) as u32;
                        let (app, name) = path.split_once('/').unwrap_or(("", ""));
                        if app.is_empty() || name.is_empty() {
                            json!({"error":"stream=app/name required"})
                        } else {
                            let id = crate::mp4::start_fmp4(
                                state.streams.clone(),
                                app.to_string(),
                                name.to_string(),
                                secs,
                                true,
                            );
                            json!({"record_id":id})
                        }
                    }
                    "pause_stream" => {
                        let path = arg("path");
                        let (app, name) = path.split_once('/').unwrap_or(("", ""));
                        match state.streams.get(app, name) {
                            Some(s) => {
                                s.pause();
                                json!({"paused":true,"path":path})
                            }
                            None => json!({"error":"not found"}),
                        }
                    }
                    "resume_stream" => {
                        let path = arg("path");
                        let (app, name) = path.split_once('/').unwrap_or(("", ""));
                        match state.streams.get(app, name) {
                            Some(s) => {
                                s.resume();
                                json!({"paused":false,"path":path})
                            }
                            None => json!({"error":"not found"}),
                        }
                    }
                    "get_config" => crate::config_value(),
                    "stop_record" => {
                        let id = args.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                        json!({"stopped":crate::mp4::stop_job(id) || crate::mp4::stop_hls(id)})
                    }
                    _ => json!({"error":"unknown tool"}),
                };
                json!({"content":[{"type":"text","text":serde_json::to_string(&payload).unwrap_or_default()}]})
            }
            _ => json!({"error":{"code":-32601,"message":"method not found"}}),
        };
        return respond_json(
            &mut socket,
            200,
            &json!({"jsonrpc":"2.0","id":id,"result":result}),
        )
        .await;
    }
    if path == "/api/subscribe/stop" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let id = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("id=")))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"stopped":state.streams.stop_session(id)}),
        )
        .await;
    }
    if path == "/api/subscribe/change" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let id = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("id="))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let stream = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("stream="))
            .unwrap_or("");
        let (app, name) = stream.split_once('/').unwrap_or(("", ""));
        if app.is_empty() || name.is_empty() {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":"stream=app/name required"}),
            )
            .await;
        }
        let exists = state.streams.get(app, name).is_some();
        let stopped = state.streams.stop_session(id);
        return respond_json(
            &mut socket,
            200,
            &json!({
                "code":0,
                "changed":exists && stopped,
                "action":"reconnect",
                "url":format!("/flv/{app}/{name}.flv"),
                "target_exists":exists,
                "closed":stopped
            }),
        )
        .await;
    }
    if path == "/api/debug/tags" {
        let stream = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("stream=")))
            .unwrap_or("live/test");
        let (app, name) = stream.split_once('/').unwrap_or(("live", "test"));
        let Some(s) = state.streams.get(app, name) else {
            return respond_json(&mut socket, 404, &json!({"code":404})).await;
        };
        let tags = s.cache_snapshot_all();
        let items: Vec<serde_json::Value> = tags
            .iter()
            .take(80)
            .map(|t| {
                let head: String = t.data.iter().take(6).map(|b| format!("{b:02x}")).collect();
                json!({"type": t.tag_type, "ts": t.timestamp, "len": t.data.len(), "head": head})
            })
            .collect();
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"total":tags.len(),"tags":items}),
        )
        .await;
    }
    if path == "/api/stream/list" {
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let page = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("page="))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        let page_size = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("pageSize="))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(100)
            .clamp(1, 1000);
        let all = state.streams.list();
        let total = all.len();
        let start = (page - 1).saturating_mul(page_size);
        let list: Vec<_> = all.into_iter().skip(start).take(page_size).collect();
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"total":total,"pageNum":page,"pageSize":page_size,"list":list}}),
        )
        .await;
    }
    if let Some(rest) = path.strip_prefix("/api/stream/info/") {
        let rest = rest.split('?').next().unwrap_or(rest);
        let Some((app, name)) = rest.split_once('/') else {
            return respond_text(&mut socket, 404, "text/plain", "stream not found").await;
        };
        return match state.streams.get(app, name) {
            Some(stream) => {
                respond_json(&mut socket, 200, &json!({"code":0,"data":stream.json()})).await
            }
            None => respond_text(&mut socket, 404, "text/plain", "stream not found").await,
        };
    }
    if path == "/api/stream/speed" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let path_arg = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("path="))
            .unwrap_or("");
        let speed = q
            .split('&')
            .find_map(|kv| kv.strip_prefix("speed="))
            .and_then(|v| v.parse::<f64>().ok());
        let (app, name) = path_arg.split_once('/').unwrap_or(("", ""));
        let Some(speed) = speed else {
            return respond_json(
                &mut socket,
                400,
                &json!({"code":400,"message":"speed required"}),
            )
            .await;
        };
        let Some(stream) = state.streams.get(app, name) else {
            return respond_json(
                &mut socket,
                404,
                &json!({"code":404,"message":"stream not found"}),
            )
            .await;
        };
        stream.set_speed(speed);
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"path":path_arg,"speed":stream.speed()}),
        )
        .await;
    }
    for (prefix, action) in [
        ("/api/stream/stop/", "stop"),
        ("/api/stream/pause/", "pause"),
        ("/api/stream/resume/", "resume"),
    ] {
        if let Some(rest) = path.strip_prefix(prefix) {
            if method != "POST" {
                return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
            }
            let rest = rest.split('?').next().unwrap_or(rest);
            let Some((app, name)) = rest.split_once('/') else {
                return respond_text(&mut socket, 404, "text/plain", "stream not found").await;
            };
            let Some(stream) = state.streams.get(app, name) else {
                return respond_text(&mut socket, 404, "text/plain", "stream not found").await;
            };
            let ok = match action {
                "stop" => state.streams.remove(app, name),
                "pause" => {
                    stream.pause();
                    true
                }
                _ => {
                    stream.resume();
                    true
                }
            };
            crate::audit::log(&caller, &role, &format!("stream.{action}"), rest, ok);
            return respond_json(&mut socket, 200, &json!({"code":0,"success":ok})).await;
        }
    }
    if path == "/api/subscribers" {
        let list = state.streams.list();
        let subs: Vec<_> = list
            .iter()
            .map(|s| json!({"app":s["app"],"name":s["name"],"subscribers":s["subscribers"]}))
            .collect();
        return respond_json(
            &mut socket,
            200,
            &json!({"code":0,"data":{"list":subs,"sessions":state.streams.sessions_json()}}),
        )
        .await;
    }
    if let Some(rest) = path
        .strip_prefix("/api/stream/annexb/")
        .or_else(|| path.strip_prefix("/annexb/"))
    {
        return serve_annexb(&mut socket, &state, rest).await;
    }
    if let Some((app, name)) = parse_flv_path(&path) {
        if let Some(key) = crate::signed_auth::subscribe_key() {
            if !crate::signed_auth::check_query(&key, &format!("{app}/{name}"), &target) {
                return respond_json(
                    &mut socket,
                    403,
                    &json!({"code":403,"message":"invalid subscribe signature"}),
                )
                .await;
            }
        }
        if role == "tenant" {
            if app != caller {
                return respond_json(
                    &mut socket,
                    403,
                    &json!({"code":403,"message":"tenant stream isolation"}),
                )
                .await;
            }
            if let Some(t) = crate::tenant::get(&caller) {
                let viewers: usize = state
                    .streams
                    .list()
                    .iter()
                    .filter(|s| s["app"].as_str() == Some(caller.as_str()))
                    .map(|s| s["subscribers"].as_u64().unwrap_or(0) as usize)
                    .sum();
                if viewers >= t.max_viewers {
                    return respond_json(
                        &mut socket,
                        429,
                        &json!({"code":429,"message":"tenant viewer quota"}),
                    )
                    .await;
                }
            }
        }
        if is_websocket_upgrade(head) {
            return crate::http_flv::serve_ws(socket, &state, &app, &name, head).await;
        }
        let start = target
            .split_once('?')
            .and_then(|(_, q)| {
                q.split('&').find_map(|kv| {
                    kv.strip_prefix("start=")
                        .or_else(|| kv.strip_prefix("seek="))
                })
            })
            .and_then(|v| v.parse::<u32>().ok());
        let speed = target
            .split_once('?')
            .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("speed=")))
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| *v > 0.05 && *v <= 8.0);
        return crate::http_flv::serve(socket, state, &app, &name, start, speed).await;
    }
    if path == "/hls/api/dvr/export" {
        if method != "POST" {
            return respond_text(&mut socket, 405, "text/plain", "method not allowed").await;
        }
        if role != "admin" && role != "api-token" {
            return respond_json(
                &mut socket,
                403,
                &json!({"code":403,"message":"admin only"}),
            )
            .await;
        }
        let req: Value = match serde_json::from_str(request_body) {
            Ok(v) => v,
            Err(e) => {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":e.to_string()}),
                )
                .await;
            }
        };
        let stream_path = req["stream_path"].as_str().unwrap_or("");
        let start = req["start"].as_u64().unwrap_or(0);
        let end = req["end"].as_u64().unwrap_or(0);
        let asset = req["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("vod-{start}-{end}"));
        let (app, name) = stream_path.split_once('/').unwrap_or(("", stream_path));
        return match state.hls.export_dvr(app, name, start, end, &asset) {
            Ok((playlist_url, segment_count, duration)) => {
                respond_json(
                    &mut socket,
                    200,
                    &json!({
                        "status":"ok",
                        "playlist_url":playlist_url,
                        "segment_count":segment_count,
                        "duration":duration
                    }),
                )
                .await
            }
            Err(e) => {
                respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":e.to_string()}),
                )
                .await
            }
        };
    }
    if let Some((app, name, file)) = parse_hls_path(&path) {
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        if let Some(key) = crate::signed_auth::subscribe_key() {
            if !crate::signed_auth::check_query(&key, &format!("{app}/{name}"), &target) {
                return respond_json(
                    &mut socket,
                    403,
                    &json!({"code":403,"message":"invalid subscribe signature"}),
                )
                .await;
            }
        }
        return serve_hls(socket, state, &app, &name, &file, query, range).await;
    }
    if let Some(rest) = path.strip_prefix("/fmp4/") {
        let mut parts = rest.split('/');
        let app = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("");
        let file = parts.next().unwrap_or("");
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let fm_key = format!("{app}/{name}");
        let Some(stream) = state.streams.get(app, name) else {
            return respond_text(&mut socket, 404, "text/plain", "stream not found").await;
        };
        let tags: Vec<m7s_codec::FlvTag> = stream
            .cache_snapshot_all()
            .iter()
            .map(|t| m7s_codec::FlvTag::new(t.tag_type, t.timestamp, t.data.clone()))
            .collect();
        let fm_encrypt = state.hls.encrypt();
        let fm_aes_key = state.hls.key_bytes();
        match file {
            "key.bin" => {
                if !fm_encrypt {
                    return respond_text(&mut socket, 404, "text/plain", "encryption disabled")
                        .await;
                }
                return respond_bytes(&mut socket, 200, "application/octet-stream", &fm_aes_key)
                    .await;
            }
            "av_init.mp4" => {
                let Some((init, _)) = crate::fmp4::pack_av_all(&tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no A/V").await;
                };
                return respond_bytes(&mut socket, 200, "video/mp4", &init).await;
            }
            "av.m4s" | "av-0.m4s" => {
                let Some((_, segs)) = crate::fmp4::pack_av_all(&tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no A/V").await;
                };
                let Some(seg) = segs.first() else {
                    return respond_text(&mut socket, 404, "text/plain", "no A/V").await;
                };
                let data = fmp4_segment(&seg.0, 0, fm_encrypt, &fm_aes_key);
                return respond_bytes_range(&mut socket, "video/mp4", &data, range).await;
            }
            "aud_init.mp4" => {
                let Some((init, _)) = crate::fmp4::pack_audio_all(&tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no audio").await;
                };
                return respond_bytes(&mut socket, 200, "video/mp4", &init).await;
            }
            "aud.m3u8" => {
                let Some((_, segs)) = crate::fmp4::pack_audio_all(&tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no audio").await;
                };
                let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:7\n");
                if fm_encrypt {
                    out.push_str("#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n");
                }
                out.push_str("#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-MAP:URI=\"aud_init.mp4\"\n");
                for (i, (_, d)) in segs.iter().enumerate() {
                    out.push_str(&format!("#EXTINF:{d:.3},\naud-{i}.m4s\n"));
                }
                out.push_str("#EXT-X-ENDLIST\n");
                return respond_text(&mut socket, 200, "application/vnd.apple.mpegurl", &out).await;
            }
            "aud.m4s" | "aud-0.m4s" => {
                let Some((_, segs)) = crate::fmp4::pack_audio_all(&tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no audio").await;
                };
                let Some(seg) = segs.first() else {
                    return respond_text(&mut socket, 404, "text/plain", "no audio").await;
                };
                let data = fmp4_segment(&seg.0, 0, fm_encrypt, &fm_aes_key);
                return respond_bytes_range(&mut socket, "video/mp4", &data, range).await;
            }
            f if f.starts_with("aud-") && f.ends_with(".m4s") => {
                let idx: usize = f[4..f.len() - 4].parse().unwrap_or(usize::MAX);
                let Some((_, segs)) = crate::fmp4::pack_audio_all(&tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no audio").await;
                };
                let Some(seg) = segs.get(idx) else {
                    return respond_text(&mut socket, 404, "text/plain", "segment not found").await;
                };
                let data = fmp4_segment(&seg.0, idx as u64, fm_encrypt, &fm_aes_key);
                return respond_bytes_range(&mut socket, "video/mp4", &data, range).await;
            }
            "av.m3u8" => {
                let Some((_, segs)) = crate::fmp4::pack_av_all(&tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no A/V").await;
                };
                let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:7\n");
                if fm_encrypt {
                    out.push_str("#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n");
                }
                out.push_str("#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-MAP:URI=\"av_init.mp4\"\n");
                for (i, (_, d)) in segs.iter().enumerate() {
                    out.push_str(&format!("#EXTINF:{d:.3},\nav-{i}.m4s\n"));
                }
                out.push_str("#EXT-X-ENDLIST\n");
                return respond_text(&mut socket, 200, "application/vnd.apple.mpegurl", &out).await;
            }
            "index.m3u8" => {
                let msn = query
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("_HLS_msn="))
                    .and_then(|v| v.parse::<usize>().ok());
                let part = query
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("_HLS_part="))
                    .and_then(|v| v.parse::<usize>().ok());
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                loop {
                    let tags: Vec<m7s_codec::FlvTag> = stream
                        .cache_snapshot_all()
                        .iter()
                        .map(|t| m7s_codec::FlvTag::new(t.tag_type, t.timestamp, t.data.clone()))
                        .collect();
                    if let Some(pk) = crate::fmp4::pack_cached(&fm_key, &tags) {
                        let ready = match msn {
                            None => true,
                            Some(m) => match pk.segments.get(m) {
                                None => false,
                                Some(seg) => part.map(|p| seg.parts.len() > p).unwrap_or(true),
                            },
                        };
                        if ready || std::time::Instant::now() >= deadline {
                            let playlist = crate::fmp4::playlist(&pk.segments);
                            let playlist = if fm_encrypt {
                                fmp4_playlist_key(playlist)
                            } else {
                                playlist
                            };
                            return respond_text(
                                &mut socket,
                                200,
                                "application/vnd.apple.mpegurl",
                                &playlist,
                            )
                            .await;
                        }
                    } else if std::time::Instant::now() >= deadline {
                        return respond_text(&mut socket, 404, "text/plain", "no fmp4 GOP").await;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
            "init.mp4" => {
                let Some(pk) = crate::fmp4::pack_cached(&fm_key, &tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no fmp4 GOP").await;
                };
                return respond_bytes(&mut socket, 200, "video/mp4", &pk.init).await;
            }
            f if f.starts_with("av-") && f.ends_with(".m4s") => {
                let idx: usize = f[3..f.len() - 4].parse().unwrap_or(usize::MAX);
                let Some((_, segs)) = crate::fmp4::pack_av_all(&tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no A/V").await;
                };
                let Some(seg) = segs.get(idx) else {
                    return respond_text(&mut socket, 404, "text/plain", "segment not found").await;
                };
                let data = fmp4_segment(&seg.0, idx as u64, fm_encrypt, &fm_aes_key);
                return respond_bytes_range(&mut socket, "video/mp4", &data, range).await;
            }
            f if f.starts_with("part-") && f.ends_with(".m4s") => {
                let key = &f[5..f.len() - 4];
                let (i, j) = key.split_once('-').unwrap_or(("", ""));
                let (i, j): (usize, usize) = (
                    i.parse().unwrap_or(usize::MAX),
                    j.parse().unwrap_or(usize::MAX),
                );
                let msn = query
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("_HLS_msn="))
                    .and_then(|v| v.parse::<usize>().ok());
                let part_req = query
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("_HLS_part="))
                    .and_then(|v| v.parse::<usize>().ok());
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                loop {
                    let tags: Vec<m7s_codec::FlvTag> = stream
                        .cache_snapshot_all()
                        .iter()
                        .map(|t| m7s_codec::FlvTag::new(t.tag_type, t.timestamp, t.data.clone()))
                        .collect();
                    if let Some(pk) = crate::fmp4::pack_cached(&fm_key, &tags) {
                        let ready = match (msn, part_req) {
                            (Some(m), Some(p)) => pk
                                .segments
                                .get(m)
                                .map(|s| s.parts.len() > p)
                                .unwrap_or(false),
                            _ => true,
                        };
                        if ready {
                            if let Some(part) = pk.segments.get(i).and_then(|s| s.parts.get(j)) {
                                let data =
                                    fmp4_segment(&part.data, i as u64, fm_encrypt, &fm_aes_key);
                                return respond_bytes_range(&mut socket, "video/mp4", &data, range)
                                    .await;
                            }
                            return respond_text(&mut socket, 404, "text/plain", "part not found")
                                .await;
                        }
                    }
                    if std::time::Instant::now() >= deadline {
                        return respond_text(&mut socket, 404, "text/plain", "part not ready")
                            .await;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
            f if f.starts_with("seg-") && f.ends_with(".m4s") => {
                let idx: usize = f[4..f.len() - 4].parse().unwrap_or(usize::MAX);
                let Some(pk) = crate::fmp4::pack_cached(&fm_key, &tags) else {
                    return respond_text(&mut socket, 404, "text/plain", "no fmp4 GOP").await;
                };
                let Some(seg) = pk.segments.get(idx) else {
                    return respond_text(&mut socket, 404, "text/plain", "segment not found").await;
                };
                return respond_bytes_range(&mut socket, "video/mp4", &seg.data, range).await;
            }
            _ => return respond_text(&mut socket, 404, "text/plain", "not found").await,
        }
    }
    if path == "/admin-react" || path == "/admin-react/" {
        return respond_text(
            &mut socket,
            200,
            "text/html; charset=utf-8",
            ADMIN_REACT_HTML,
        )
        .await;
    }
    if path == "/admin.js" {
        return respond_text(&mut socket, 200, "application/javascript", ADMIN_REACT_JS).await;
    }
    if path == "/admin" || path == "/admin/" {
        return respond_text(&mut socket, 200, "text/html; charset=utf-8", ADMIN_HTML).await;
    }
    if path == "/sdk.js" {
        return respond_text(&mut socket, 200, "application/javascript", SDK_JS).await;
    }
    if path == "/adapters/adapter_common.js" {
        return respond_text(
            &mut socket,
            200,
            "application/javascript",
            ADAPTER_COMMON_JS,
        )
        .await;
    }
    if path == "/adapters/zego.js" {
        return respond_text(&mut socket, 200, "application/javascript", ADAPTER_ZEGO_JS).await;
    }
    if path == "/adapters/agora.js" {
        return respond_text(&mut socket, 200, "application/javascript", ADAPTER_AGORA_JS).await;
    }
    if path == "/adapters/e2e.html" {
        return respond_text(
            &mut socket,
            200,
            "text/html; charset=utf-8",
            ADAPTER_E2E_HTML,
        )
        .await;
    }
    if path == "/player" || path == "/player/" {
        return respond_text(&mut socket, 200, "text/html; charset=utf-8", PLAYER_HTML).await;
    }
    if let Some(file) = path.strip_prefix("/recordings/") {
        return match crate::recording::read(&crate::recording::record_dir(), file) {
            Some(data) => {
                let ct = if file.ends_with(".mp4") {
                    "video/mp4"
                } else {
                    "video/x-flv"
                };
                respond_bytes(&mut socket, 200, ct, &data).await
            }
            None => respond_text(&mut socket, 404, "text/plain", "recording not found").await,
        };
    }
    let body = match route.as_str() {
        "/debug/pprof" => {
            let streams = state.streams.count();
            json!({
                "code":0,
                "pid": std::process::id(),
                "streams": streams,
                "subscribers": state.streams.subscriber_count(),
                "dropped": crate::dispatcher::dropped_total(),
                "parallelism": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
                "note":"pprof-lite snapshot; use M7S_TRACING=1 for spans"
            })
        }
        "/health" | "/healthz" => json!({
            "status":"ok",
            "node_id": state.node_id,
            "streams": state.streams.count(),
            "subscribers": state.streams.subscriber_count(),
        }),
        "/metrics" => {
            let mut text = format!(
                "# HELP m7s_streams Current stream count\n# TYPE m7s_streams gauge\nm7s_streams {}\n# HELP m7s_subscribers Current subscriber count\n# TYPE m7s_subscribers gauge\nm7s_subscribers {}\n",
                state.streams.count(),
                state.streams.subscriber_count()
            );
            text.push_str(&format!(
                "# HELP m7s_active_connections Active protocol connections\n# TYPE m7s_active_connections gauge\nm7s_active_connections {}\n# HELP m7s_max_connections Configured connection limit\n# TYPE m7s_max_connections gauge\nm7s_max_connections {}\n",
                m7s_sdk::connections::active(),
                m7s_sdk::connections::limit()
            ));
            text.push_str(
                "# HELP m7s_stream_bytes Per-stream bytes\n# TYPE m7s_stream_bytes counter\n",
            );
            text.push_str("# HELP m7s_stream_subscribers Per-stream subscribers\n# TYPE m7s_stream_subscribers gauge\n");
            for s in state.streams.list() {
                let key = s["key"].as_str().unwrap_or("");
                let bytes = s["bytes"].as_u64().unwrap_or(0);
                let subs = s["subscribers"].as_u64().unwrap_or(0);
                text.push_str(&format!("m7s_stream_bytes{{key=\"{key}\"}} {bytes}\n"));
                text.push_str(&format!("m7s_stream_subscribers{{key=\"{key}\"}} {subs}\n"));
            }
            text.push_str("# HELP m7s_dispatch_dropped_total Frames dropped by dispatchers\n# TYPE m7s_dispatch_dropped_total counter\n");
            text.push_str(&format!(
                "m7s_dispatch_dropped_total {}\n",
                crate::dispatcher::dropped_total()
            ));
            return respond_text(&mut socket, 200, "text/plain; version=0.0.4", &text).await;
        }
        "/api/debug/stream" => {
            if std::env::var("M7S_DEBUG_STREAMS").as_deref() != Ok("1") {
                json!({"code":403,"message":"debug disabled"})
            } else {
                let key = target.split_once('?').map(|(_, q)| q).unwrap_or("");
                let key = key
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("key="))
                    .unwrap_or("");
                let (app, name) = key.split_once('/').unwrap_or(("live", "test"));
                let _ = state.streams.get_or_create(app, name);
                json!({"code":0,"key":key})
            }
        }
        "/api/debug/streams" => {
            if std::env::var("M7S_DEBUG_STREAMS").as_deref() != Ok("1") {
                json!({"code":403,"message":"debug disabled"})
            } else {
                let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
                let prefix = q
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("prefix="))
                    .unwrap_or("live/s");
                let from = q
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("from="))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let to = q
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("to="))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0)
                    .min(50_000);
                let mut created = 0;
                for i in from..to.max(from) {
                    let name = format!("{prefix}{i}");
                    let (app, name) = name.split_once('/').unwrap_or(("live", name.as_str()));
                    let _ = state.streams.get_or_create(app, name);
                    created += 1;
                }
                json!({"code":0,"created":created})
            }
        }
        "/api/connections" => {
            json!({"active":m7s_sdk::connections::active(),"limit":m7s_sdk::connections::limit()})
        }
        "/api/media/info" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let key = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            let (app, name) = key.split_once('/').unwrap_or(("live", key));
            let Some(stream) = state.streams.get(app, name) else {
                return respond_json(
                    &mut socket,
                    404,
                    &json!({"code":404,"message":"stream not found"}),
                )
                .await;
            };
            let tags = stream.cache_snapshot_all();
            let (sps, _pps) = m7s_codec::avc_config(&tags);
            let dims = m7s_codec::sps_dimensions(&sps);
            let asc = tags
                .iter()
                .find(|t| t.tag_type == 8 && t.data.len() > 3 && t.data[1] == 0)
                .and_then(|t| m7s_codec::parse_asc(&t.data[2..4]));
            json!({"code":0,"stream":key,"video":{"width":dims.map(|d| d.0),"height":dims.map(|d| d.1),"profile":m7s_codec::sps_profile_level(&sps).map(|p| p.0),"level":m7s_codec::sps_profile_level(&sps).map(|p| p.1),"fps":m7s_codec::sps_frame_rate(&sps).map(|f| (f * 100.0).round() / 100.0)},"audio":{"object_type":asc.map(|a| a.object_type),"sample_rate":asc.map(|a| a.sample_rate),"channels":asc.map(|a| a.channels)}})
        }
        "/api/events/stream" => {
            let mut rx = crate::events::subscribe();
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
            socket.write_all(head.as_bytes()).await?;
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let limit = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("count="))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let mut sent = 0usize;
            loop {
                if limit > 0 && sent >= limit {
                    break;
                }
                match tokio::time::timeout(Duration::from_secs(10), rx.recv()).await {
                    Ok(Ok(event)) => {
                        socket
                            .write_all(format!("data: {event}\n\n").as_bytes())
                            .await?;
                        socket.flush().await?;
                        sent += 1;
                    }
                    Ok(Err(_)) => break,
                    Err(_) => {
                        socket.write_all(b": ping\n\n").await?;
                        socket.flush().await?;
                    }
                }
            }
            let _ = socket.shutdown().await;
            return Ok(());
        }
        "/api/tenants" => json!({"code":0,"tenants":crate::tenant::list()}),
        "/api/tenants/create" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let token = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("token="))
                .unwrap_or("");
            let max_streams = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("max_streams="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(10);
            let max_viewers = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("max_viewers="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(1000);
            let ok = crate::tenant::create(name, token, max_streams, max_viewers);
            crate::audit::log(&caller, &role, "tenant.create", name, ok);
            json!({"code":0,"created":ok,"tenant":name})
        }
        "/api/tenants/delete" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let removed = crate::tenant::remove(name);
            crate::audit::log(&caller, &role, "tenant.delete", name, removed);
            json!({"code":0,"removed":removed})
        }
        "/events" => {
            socket.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
            ).await?;
            loop {
                let list = state.streams.list();
                let subscribers: u64 = list
                    .iter()
                    .map(|s| s["subscribers"].as_u64().unwrap_or(0))
                    .sum();
                let body = serde_json::json!({"streams": list.len(), "subscribers": subscribers});
                let frame = format!("data: {body}\n\n");
                if socket.write_all(frame.as_bytes()).await.is_err() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            return Ok(());
        }
        "/dashboard" => {
            return respond_text(&mut socket, 200, "text/html; charset=utf-8", DASHBOARD_HTML)
                .await;
        }
        "/api/sysinfo" | "/api/system/info" => {
            let list = state.streams.list();
            let subscribers: u64 = list
                .iter()
                .map(|s| s["subscribers"].as_u64().unwrap_or(0))
                .sum();
            json!({"code":0,"data":{
                "node_id":state.node_id,
                "streams":list.len(),
                "subscribers":subscribers,
                "cpus":std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
                "os":std::env::consts::OS,
                "arch":std::env::consts::ARCH,
                "rss_mb":crate::proc_stats::rss_mb(),
                "cpu_secs":crate::proc_stats::cpu_secs(),
                "cpu_percent":crate::proc_stats::cpu_percent(),
                "threads":crate::proc_stats::threads(),
                "version":env!("CARGO_PKG_VERSION")
            }})
        }
        "/api/summary" => {
            // Atomic aggregate: no per-stream JSON Values (important at 8K streams;
            // /api/summary is polled frequently by dashboards/health checks).
            let (stream_count, subscribers, bytes) = state.streams.stats();
            let pull_proxies = crate::pull_proxy::list().len();
            let push_proxies = crate::push_proxy::list().len();
            let records = crate::meta_db::global()
                .and_then(|db| db.list_records().ok())
                .map(|r| r.len())
                .unwrap_or(0);
            let alarms = crate::alarms::list().len();
            json!({"code":0,"data":{"streams":stream_count,"subscribers":subscribers,"bytes":bytes,"pull_proxies":pull_proxies,"push_proxies":push_proxies,"records":records,"alarms":alarms}})
        }
        "/api/streams" => {
            // High-frequency monitoring on large stream tables (e.g. 8K streams):
            // `?brief=1` returns a compact per-stream view (no latency sampling),
            // keeping the full default response unchanged for existing clients.
            // Both variants are serialized directly to bytes (sorted by key) to
            // avoid an 8K-element serde_json::Value tree and BTreeMap sorting.
            let brief = target
                .split_once('?')
                .map(|(_, q)| q)
                .unwrap_or("")
                .split('&')
                .any(|kv| matches!(kv, "brief=1" | "brief=true" | "lite=1" | "lite=true"));
            let mut bytes = take_streams_json_buffer();
            state.streams.streams_json_into(brief, &mut bytes);
            let res = respond_bytes(&mut socket, 200, "application/json", &bytes).await;
            put_streams_json_buffer(bytes);
            return res;
        }
        "/api/admin/overview" => {
            let plugins = crate::plugins::list();
            let enabled = plugins["plugins"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter(|p| p["status"].as_str() == Some("enabled"))
                        .count()
                })
                .unwrap_or(0);
            json!({
                "code": 0,
                "node_id": state.node_id,
                "streams": state.streams.count(),
                "subscribers": state.streams.subscriber_count(),
                "plugins": {"total": plugins["count"], "enabled": enabled},
                "rooms": m7s_plugin_live::room_infos_list().len(),
                "db": crate::meta_db::global().is_some(),
                "license": crate::license::status(state.streams.count() as u32),
                "actor": caller,
                "role": role,
            })
        }
        "/api/alerts/stream" => {
            let head = "HTTP/1.1 200 OK\\r\\nContent-Type: text/event-stream\\r\\nCache-Control: no-cache\\r\\nConnection: close\\r\\nAccess-Control-Allow-Origin: *\\r\\n\\r\\n";
            socket.write_all(head.as_bytes()).await?;
            for _ in 0..3 {
                let alerts = crate::alerts::evaluate(
                    state.streams.count() as u64,
                    crate::dispatcher::dropped_total(),
                );
                let payload = serde_json::to_string(&alerts).unwrap_or_else(|_| "[]".to_string());
                socket
                    .write_all(format!("data: {payload}\\n\\n").as_bytes())
                    .await?;
                socket.flush().await?;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let _ = socket.shutdown().await;
            return Ok(());
        }
        "/api/alerts" => json!({
            "code": 0,
            "alerts": crate::alerts::evaluate(
                state.streams.count() as u64,
                crate::dispatcher::dropped_total(),
            )
        }),
        "/api/audit/export" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let limit = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("limit="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(1000)
                .min(10000);
            return respond_text(
                &mut socket,
                200,
                "text/csv",
                &crate::audit::export_csv(limit),
            )
            .await;
        }
        "/api/audit" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let limit = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("limit="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(100usize)
                .min(1000);
            json!({"code":0,"entries":crate::audit::recent(limit)})
        }
        "/api/db/streams" => {
            let Some(db) = crate::meta_db::global() else {
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"enabled":false,"streams":[]}),
                )
                .await;
            };
            let list = state.streams.list();
            for s in &list {
                let _ = db.upsert_stream(
                    s["key"].as_str().unwrap_or(""),
                    s["app"].as_str().unwrap_or(""),
                    s["name"].as_str().unwrap_or(""),
                    s["bytes"].as_u64().unwrap_or(0),
                    s["subscribers"].as_u64().unwrap_or(0),
                );
            }
            json!({"code":0,"enabled":true,"streams":db.list_streams().unwrap_or_default()})
        }
        "/api/db/rooms" => {
            let Some(db) = crate::meta_db::global() else {
                return respond_json(
                    &mut socket,
                    200,
                    &json!({"code":0,"enabled":false,"rooms":[]}),
                )
                .await;
            };
            for r in m7s_plugin_live::room_infos_list() {
                let _ = db.upsert_room(&r.name, &r.title, r.created, r.closed);
            }
            json!({"code":0,"enabled":true,"rooms":db.list_rooms().unwrap_or_default()})
        }
        "/api/config/reload" => match crate::config::reload() {
            Ok(cfg) => {
                state.hls.reload(cfg.hls.clone());
                crate::audit::log(&caller, &role, "config.reload", "hls", true);
                json!({"code":0,"reloaded":true,"hls":{"enabled":cfg.hls.enabled,"segment_secs":cfg.hls.segment_secs,"max_segments":cfg.hls.max_segments,"encrypt":cfg.hls.encrypt}})
            }
            Err(e) => json!({"code":400,"reloaded":false,"error":e.to_string()}),
        },
        "/api/stream/delete" => {
            let stream = target
                .split_once('?')
                .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("stream=")))
                .unwrap_or("");
            let (app, name) = stream.split_once('/').unwrap_or(("", ""));
            let removed = state.streams.remove(app, name);
            crate::audit::log(&caller, &role, "stream.delete", stream, removed);
            json!({"code":0,"removed":removed})
        }
        "/api/whip/rid" => {
            let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let stream = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            let rid = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("rid="))
                .unwrap_or("");
            m7s_plugin_webrtc::set_rid(stream, rid);
            json!({"code":0,"stream":stream,"rid":rid})
        }
        "/api/webrtc/capabilities" => json!({
            "code": 0,
            "simulcast_rid": true,
            "auto_layer_switch": true,
            "remb": true,
            "twcc": true,
            "twcc_per_packet": true,
            "transport_cc": true,
            "svc": false,
            "svc_reason": "no SVC encoder in current H.264 stack"
        }),
        "/api/live/join" | "/api/live/leave" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            if path.ends_with("/join") {
                let ok = m7s_plugin_live::join_room(room, user);
                json!({"code":0,"joined":ok,"members":m7s_plugin_live::members(room)})
            } else {
                m7s_plugin_live::leave_room(room, user);
                json!({"code":0,"members":m7s_plugin_live::members(room)})
            }
        }
        "/api/live/gift/events" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let limit = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("limit="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(100)
                .min(1000);
            let events: Vec<serde_json::Value> = m7s_plugin_live::gift_events(room, limit)
                .into_iter()
                .map(|e| json!({"ts":e.ts,"user":e.user,"gift":e.gift,"count":e.count}))
                .collect();
            json!({"code":0,"room":room,"events":events})
        }
        "/api/live/gift/ranking" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let by_value = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("by="))
                .map(|v| v == "value")
                .unwrap_or(false);
            let period = q.split('&').find_map(|kv| kv.strip_prefix("period="));
            let rows = if let Some(period) = period {
                let ms = match period {
                    "hour" => 3_600_000,
                    "day" => 86_400_000,
                    "week" => 604_800_000,
                    _ => 86_400_000,
                };
                m7s_plugin_live::gift_ranking_period(room, ms)
            } else if by_value {
                m7s_plugin_live::gift_ranking_value(room)
            } else {
                m7s_plugin_live::gift_ranking(room)
            };
            let rank: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|(user, total)| json!({"user":user,"total":total}))
                .collect();
            json!({"code":0,"room":room,"ranking":rank})
        }
        "/api/live/gift" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            let gift = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("gift="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let count = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("count="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let total = m7s_plugin_live::send_gift(room, user, gift, count);
            json!({"code":0,"total":total})
        }
        "/api/live/pk" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let side = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("side="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let points = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("points="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            m7s_plugin_live::pk_add(room, side, points);
            let (a, b) = m7s_plugin_live::pk_score(room);
            json!({"code":0,"a":a,"b":b})
        }
        "/api/live/bot" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("bot");
            let text = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("text="))
                .unwrap_or("hello");
            let script = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("script="))
                .unwrap_or("");
            let interval = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("interval="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(1000);
            let messages: Vec<String> = text
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            let ok = if script.is_empty() {
                m7s_plugin_live::start_bot_room(room, user, messages, interval)
            } else {
                m7s_plugin_live::start_bot_room_script(room, user, script, interval)
            };
            json!({"code":0,"started":ok,"room":room})
        }
        "/api/live/bot/stop" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            json!({"code":0,"stopped":m7s_plugin_live::stop_bot_room(room)})
        }
        "/api/live/chat/send" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            let text = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("text="))
                .unwrap_or("");
            match m7s_plugin_live::send_chat(room, user, text) {
                Ok(msg) => json!({"code":0,"message":msg}),
                Err(e) => json!({"code":403,"error":e}),
            }
        }
        "/api/live/chat/list" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let limit = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("limit="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(50usize)
                .min(200);
            json!({"code":0,"messages":m7s_plugin_live::chat_history(room, limit)})
        }
        "/api/live/chat/clear" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            m7s_plugin_live::clear_chat(room);
            json!({"code":0,"room":room})
        }
        "/api/live/seat/take" | "/api/live/seat/leave" | "/api/live/seat/list" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            let index = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("index="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let ok = if path.ends_with("/take") {
                m7s_plugin_live::take_seat(room, user, index)
            } else if path.ends_with("/leave") {
                m7s_plugin_live::leave_seat(room, user)
            } else {
                true
            };
            json!({"code":0,"ok":ok,"seats":m7s_plugin_live::seats(room)})
        }
        "/api/live/kick" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            let ok = m7s_plugin_live::kick(room, user);
            json!({"code":0,"ok":ok,"members":m7s_plugin_live::members(room)})
        }
        "/api/live/mute" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            let on = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("on="))
                .map(|v| v == "1")
                .unwrap_or(true);
            m7s_plugin_live::set_muted(room, user, on);
            json!({"code":0,"muted":m7s_plugin_live::is_muted(room, user)})
        }
        "/api/live/robots" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let count = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("count="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let total = m7s_plugin_live::add_robots(room, count);
            json!({"code":0,"robots":total})
        }
        "/api/live/rooms" => {
            let infos = m7s_plugin_live::room_infos_list();
            let mut rooms: Vec<serde_json::Value> = infos
                .iter()
                .map(|r| {
                    json!({
                        "name": r.name,
                        "title": r.title,
                        "created": r.created,
                        "closed": r.closed,
                        "members": m7s_plugin_live::members(&r.name),
                    })
                })
                .collect();
            for name in m7s_plugin_live::room_names() {
                if !infos.iter().any(|r| r.name == name) {
                    rooms.push(json!({
                        "name": name,
                        "title": "",
                        "created": 0,
                        "closed": false,
                        "members": m7s_plugin_live::members(&name),
                    }));
                }
            }
            json!({"code":0,"rooms":rooms})
        }
        "/api/live/room/create" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let title = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("title="))
                .unwrap_or("");
            let ok = m7s_plugin_live::create_room(room, title);
            json!({"code":0,"created":ok,"room":room})
        }
        "/api/live/room/close" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let ok = m7s_plugin_live::close_room(room);
            json!({"code":0,"closed":ok,"room":room})
        }
        "/api/meeting/rooms" => json!({"code":0,"rooms":m7s_plugin_meeting::room_names()}),
        "/api/meeting/stream" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let stream = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            if stream.is_empty() {
                json!({"code":0,"room":room,"stream":m7s_plugin_meeting::stream_for(room)})
            } else {
                m7s_plugin_meeting::set_stream(room, stream);
                json!({"code":0,"room":room,"stream":stream})
            }
        }
        "/api/recordings" => {
            let items: Vec<serde_json::Value> = crate::recording::list(&crate::recording::record_dir(), &["flv", "mp4"])
                .into_iter()
                .map(|(name, size, modified)| json!({"name":name,"size":size,"modified":modified,"url":format!("/recordings/{name}")}))
                .collect();
            json!({"code":0,"recordings":items})
        }
        "/api/meeting/recordings" => {
            let items: Vec<serde_json::Value> = crate::recording::list(
                &crate::recording::mp4_dir(),
                &["mp4"],
            )
            .into_iter()
            .map(|(name, size, modified)| json!({"name":name,"size":size,"modified":modified}))
            .collect();
            json!({"code":0,"recordings":items})
        }
        "/api/meeting/playback" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let file = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("file="))
                .unwrap_or("");
            match crate::recording::read(&crate::recording::mp4_dir(), file) {
                Some(data) => return respond_bytes(&mut socket, 200, "video/mp4", &data).await,
                None => json!({"code":404,"message":"recording not found"}),
            }
        }
        "/api/meeting/record" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let secs = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("secs="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(5u32);
            match m7s_plugin_meeting::stream_for(room) {
                Some(key) => {
                    let (app, name) = key.split_once('/').unwrap_or(("live", "test"));
                    match crate::mp4::record(app, name, secs).await {
                        Ok(path) => json!({"code":0,"room":room,"path":path}),
                        Err(e) => json!({"code":500,"message":e}),
                    }
                }
                None => json!({"code":404,"message":"room has no stream"}),
            }
        }
        "/api/live/status" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let (a, b) = m7s_plugin_live::pk_score(room);
            json!({"code":0,"room":room,"members":m7s_plugin_live::members(room),"pk":[a,b],"seats":m7s_plugin_live::seats(room),"muted":m7s_plugin_live::muted_users(room),"robots":m7s_plugin_live::robots(room),"gifts":m7s_plugin_live::gift_total(room)})
        }
        "/api/meeting/join" | "/api/meeting/leave" | "/api/meeting/publish" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            let on = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("on="))
                .map(|v| v == "1")
                .unwrap_or(true);
            if path.ends_with("/join") {
                m7s_plugin_meeting::join_room(room, user);
            } else if path.ends_with("/leave") {
                m7s_plugin_meeting::leave_room(room, user);
            } else {
                m7s_plugin_meeting::publish(room, user, on);
            }
            json!({"code":0,"members":m7s_plugin_meeting::members(room),"publishers":m7s_plugin_meeting::publishers(room)})
        }
        "/api/meeting/mute" | "/api/meeting/hand" | "/api/meeting/kick" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            let on = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("on="))
                .map(|v| v == "1")
                .unwrap_or(true);
            if path.ends_with("/mute") {
                m7s_plugin_meeting::set_muted(room, user, on);
            } else if path.ends_with("/hand") {
                m7s_plugin_meeting::raise_hand(room, user, on);
            } else {
                m7s_plugin_meeting::kick(room, user);
            }
            json!({"code":0,"room":room,"user":user,"muted":m7s_plugin_meeting::is_muted(room,user),"hands":m7s_plugin_meeting::hands(room)})
        }
        "/api/meeting/status" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            json!({"code":0,"room":room,"members":m7s_plugin_meeting::members(room),"publishers":m7s_plugin_meeting::publishers(room),"muted":m7s_plugin_meeting::muted_count(room),"hands":m7s_plugin_meeting::hands(room)})
        }
        "/api/wasm/load" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let path = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("path="))
                .unwrap_or("");
            match crate::wasm_plugin::load_file(name, path) {
                Ok(()) => json!({"code":0,"name":name}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/wasm/av" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let tag = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("tag="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(9u8);
            let ts = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("ts="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0u32);
            let key = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("key="))
                .map(|v| v == "1")
                .unwrap_or(false);
            let data = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("data="))
                .unwrap_or("");
            let frame = crate::wasm_plugin::AvFrame {
                tag_type: tag,
                keyframe: key,
                timestamp: ts,
                data: data.as_bytes().to_vec(),
            };
            match crate::wasm_plugin::process_av_registered(name, &frame) {
                Ok(Some(out)) => {
                    json!({"code":0,"tag":out.tag_type,"key":out.keyframe,"ts":out.timestamp,"hex":crate::wasm_plugin::hex(&out.data)})
                }
                Ok(None) => json!({"code":0,"skipped":true}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/wasm/attach" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let src = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("source="))
                .unwrap_or("");
            let dst = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("sink="))
                .unwrap_or("");
            let (sa, sn) = src.split_once('/').unwrap_or(("live", "src"));
            let (da, dn) = dst.split_once('/').unwrap_or(("live", "dst"));
            let source = state.streams.get_or_create(sa, sn);
            let sink = state.streams.get_or_create(da, dn);
            match crate::wasm_plugin::attach_registered(name, source, sink) {
                Ok(_) => json!({"code":0,"name":name,"source":src,"sink":dst}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/wasm/chains" => json!({"code":0,"chains":crate::wasm_plugin::chain_status()}),
        "/api/wasm/list" => {
            let plugins: Vec<serde_json::Value> = crate::wasm_plugin::status()
                .into_iter()
                .map(|(n, e)| json!({"name": n, "enabled": e}))
                .collect();
            json!({"code":0,"plugins":plugins})
        }
        "/api/wasm/enable" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let enabled = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("enabled="))
                .map(|v| v == "1")
                .unwrap_or(true);
            let ok = crate::wasm_plugin::set_enabled(name, enabled);
            json!({"code":0,"updated":ok,"enabled":enabled})
        }
        "/api/wasm/frame" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let tag = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("tag="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(9u8);
            let ts = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("ts="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0u32);
            let data = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("data="))
                .unwrap_or("");
            match crate::wasm_plugin::process_frame_registered(name, tag, ts, data.as_bytes()) {
                Ok(out) => json!({"code":0,"hex":crate::wasm_plugin::hex(&out)}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/wasm/reload" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            match crate::wasm_plugin::reload(name) {
                Ok(()) => json!({"code":0,"name":name}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/wasm/unload" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let removed = crate::wasm_plugin::unload(name);
            json!({"code":0,"removed":removed})
        }
        "/api/wasm/process" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let data = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("data="))
                .unwrap_or("");
            match crate::wasm_plugin::process_registered(name, data.as_bytes()) {
                Ok(out) => json!({"code":0,"hex":crate::wasm_plugin::hex(&out)}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/auth/logout" => json!({"code":0,"message":"logged out"}),
        "/api/auth/userinfo" => json!({"code":0,"data":{"name":caller,"role":role}}),
        "/api/plugins" => crate::plugins::list(),
        "/api/plugins/market" => json!({"code":0,"data":{"list":crate::plugin_market::list()}}),
        "/api/plugins/market/remote" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let url = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("url="))
                .unwrap_or("");
            match crate::plugin_market::remote(url) {
                Ok(list) => json!({"code":0,"data":{"list":list}}),
                Err(e) => json!({"code":400,"message":e}),
            }
        }
        "/api/plugins/market/install-remote" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let url = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("url="))
                .unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            match crate::plugin_market::install_remote(url, name) {
                Ok(v) => v,
                Err(e) => json!({"code":400,"message":e}),
            }
        }
        "/api/plugins/market/install" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let body: Value = serde_json::from_str(request_body).unwrap_or(Value::Null);
            match crate::plugin_market::install(name, &body) {
                Ok(v) => v,
                Err(e) => json!({"code":400,"message":e}),
            }
        }
        "/api/plugins/verify" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let arg = |name: &str| {
                q.split('&')
                    .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
            };
            let path = arg("path").unwrap_or("");
            let expected = arg("sha256").unwrap_or("");
            match crate::plugin_market::verify(path, expected) {
                Ok(ok) => json!({"code":0,"valid":ok}),
                Err(e) => json!({"code":400,"message":e}),
            }
        }
        "/api/plugins/start" | "/api/plugins/stop" => {
            let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let enabled = path == "/api/plugins/start";
            if enabled && !crate::plugin_lifecycle::can_restart(name) {
                return respond_json(
                    &mut socket,
                    409,
                    &json!({"code":409,"message":"plugin listener was stopped; restart the process to bind it again"}),
                )
                .await;
            }
            let result = crate::plugins::set_enabled(name, enabled);
            let ok = result.is_ok();
            crate::audit::log(&caller, &role, "plugin.lifecycle", name, ok);
            match result {
                Ok(disabled) => json!({
                    "code":0,
                    "name":name,
                    "enabled":enabled,
                    "state":if enabled {"running"} else {"stopped"},
                    "disabled":disabled
                }),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/plugins/toggle" => {
            let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let name = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .unwrap_or("");
            let enabled = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("enabled="))
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
            let result = crate::plugins::set_enabled(name, enabled);
            let ok = result.is_ok();
            crate::audit::log(&caller, &role, "plugin.toggle", name, ok);
            match result {
                Ok(disabled) => json!({"code":0,"name":name,"enabled":enabled,"disabled":disabled}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/license" => crate::license::status(state.streams.count() as u32),
        "/api/license/activate" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let token = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("token="))
                .unwrap_or("");
            match crate::license::activate(token) {
                Ok(c) => json!({"code":0,"edition":c.edition,"expires":c.expires,"seats":c.seats}),
                Err(e) => json!({"code":400,"message":e}),
            }
        }
        "/api/license/activate-remote" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let server = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("server="))
                .unwrap_or("");
            let token = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("token="))
                .unwrap_or("");
            match crate::license::activate_remote(server, token).await {
                Ok(c) => json!({"code":0,"edition":c.edition,"expires":c.expires}),
                Err(e) => json!({"code":400,"message":e}),
            }
        }
        "/api/license/revoke" => {
            crate::license::revoke();
            json!({"code":0})
        }
        "/api/login" => {
            let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let username = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("username="))
                .unwrap_or("admin");
            let password = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("password="))
                .unwrap_or("");
            let secret = std::env::var("M7S_JWT_SECRET").unwrap_or_default();
            let env_ok = crate::users::count() == 0
                && username == "admin"
                && !password.is_empty()
                && std::env::var("M7S_ADMIN_PASSWORD").ok().as_deref() == Some(password);
            let mysql_ok = if std::env::var("M7S_MYSQL_URL").is_ok() {
                crate::mysql_users::check(username, password)
                    .await
                    .unwrap_or(false)
            } else {
                false
            };
            let role = if mysql_ok {
                Some("admin".to_string())
            } else if crate::users::check(username, password) {
                Some(crate::users::role(username).unwrap_or_else(|| "viewer".to_string()))
            } else if env_ok {
                Some("admin".to_string())
            } else {
                None
            };
            match role {
                Some(role) => {
                    json!({"code":0,"token":crate::auth::issue_with_role(&secret, username, &role, 3600),"role":role})
                }
                None => json!({"code":401,"message":"invalid username or password"}),
            }
        }
        "/api/users/add" => {
            let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let username = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("username="))
                .unwrap_or("");
            let password = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("password="))
                .unwrap_or("");
            let new_role = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("role="))
                .unwrap_or("admin");
            if username.is_empty() || password.is_empty() {
                json!({"code":400,"message":"username/password required"})
            } else {
                let result = if std::env::var("M7S_MYSQL_URL").is_ok() {
                    crate::mysql_users::add(username, password).await
                } else {
                    crate::users::add_with_role(username, password, new_role)
                        .map_err(|e| e.to_string())
                };
                crate::audit::log(&caller, &role, "user.add", username, result.is_ok());
                match result {
                    Ok(()) => json!({"code":0,"username":username,"role":new_role}),
                    Err(e) => json!({"code":500,"message":e.to_string()}),
                }
            }
        }
        "/api/record/mp4" => {
            let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let stream = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("live/test");
            let secs = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("secs="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(5);
            let (app, name) = stream.split_once('/').unwrap_or(("live", "test"));
            let result = if state.streams.get(app, name).is_some() {
                crate::mp4::record_mp4(&state.streams, app, name, secs).await
            } else {
                crate::mp4::record(app, name, secs).await
            };
            match result {
                Ok(path) => json!({"code":0,"path":path}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/live/mix" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let room = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("room="))
                .unwrap_or("");
            let other = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("other="))
                .unwrap_or("");
            let secs = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("secs="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(2);
            match crate::room_mix::mix_rooms(room, other, secs).await {
                Ok(path) => json!({"code":0,"path":path.to_string_lossy()}),
                Err(e) => json!({"code":400,"message":e}),
            }
        }
        "/api/sei" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let stream_key = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            let text = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("text="))
                .unwrap_or("");
            let (app, name) = stream_key.split_once('/').unwrap_or(("live", stream_key));
            let Some(stream) = state.streams.get(app, name) else {
                return respond_json(
                    &mut socket,
                    404,
                    &json!({"code":404,"message":"stream not found"}),
                )
                .await;
            };
            let mut body = vec![7u8; 16];
            body.extend_from_slice(text.as_bytes());
            let mut sei = vec![0, 0, 1, 0x06, 0x05];
            let mut len = body.len();
            while len >= 255 {
                sei.push(255);
                len -= 255;
            }
            sei.push(len as u8);
            sei.extend_from_slice(&body);
            sei.push(0x80);
            let (_, avcc) = m7s_codec::annexb_to_avcc(&sei);
            let mut data = vec![0x27, 0, 0, 0, 0];
            data.extend_from_slice(&avcc);
            let ts = stream
                .cache_snapshot_all()
                .iter()
                .rev()
                .find(|t| t.tag_type == 9)
                .map(|t| t.timestamp)
                .unwrap_or(0);
            m7s_sdk::TagSink::push_tag(stream.as_ref(), 9, ts, data);
            json!({"code":0,"stream":stream_key,"bytes":sei.len()})
        }
        "/api/mix" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let raw = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("input="))
                .unwrap_or("");
            let secs = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("secs="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let inputs: Vec<String> = raw
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            if inputs.len() < 2 {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"input=a,b required"}),
                )
                .await;
            }
            let result =
                tokio::task::spawn_blocking(move || m7s_plugin_mix::mix_bytes(&inputs, secs)).await;
            match result {
                Ok(Ok(data)) => {
                    let dir = std::path::Path::new("data/mix");
                    let name = format!("mix-{}.mp4", crate::time::now_ms());
                    let path = dir.join(&name);
                    if let Err(e) =
                        std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, &data))
                    {
                        return respond_json(
                            &mut socket,
                            500,
                            &json!({"code":500,"message":e.to_string()}),
                        )
                        .await;
                    }
                    json!({"code":0,"path":path.to_string_lossy(),"size":data.len()})
                }
                Ok(Err(e)) => json!({"code":500,"message":e}),
                Err(e) => json!({"code":500,"message":e.to_string()}),
            }
        }
        "/api/transcode" => {
            let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let stream = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("live/test");
            let secs = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("secs="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(3);
            let width = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("width="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(640);
            let (app, name) = stream.split_once('/').unwrap_or(("live", "test"));
            match crate::transcode::run(app, name, secs, width).await {
                Ok(path) => json!({"code":0,"path":path}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/onvif/event" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let topic = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("topic="))
                .unwrap_or("tns1:VideoSource/MotionAlarm");
            let value = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("value="))
                .unwrap_or("true");
            m7s_plugin_onvif::push_event(topic, value);
            if value == "true" || value == "1" {
                crate::alarms::add("onvif.event", "warning", topic, "");
            }
            json!({"code":0,"topic":topic,"value":value})
        }
        "/api/onvif/pull" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let key = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            let endpoint = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("endpoint="))
                .unwrap_or("");
            let profile = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("profile="))
                .unwrap_or("profile1");
            let user = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("user="))
                .unwrap_or("");
            let password = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("password="))
                .unwrap_or("");
            let (app, name) = key.split_once('/').unwrap_or(("", ""));
            if app.is_empty() || name.is_empty() || endpoint.is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"stream=app/name&endpoint=required"}),
                )
                .await;
            }
            let response_endpoint = endpoint.to_string();
            let streams = state.streams.clone();
            let (endpoint, profile, user, password) = (
                endpoint.to_string(),
                profile.to_string(),
                user.to_string(),
                password.to_string(),
            );
            let (app, name) = (app.to_string(), name.to_string());
            tokio::spawn(async move {
                if let Err(e) = crate::onvif_pull::pull(
                    &endpoint, &profile, &user, &password, streams, &app, &name,
                )
                .await
                {
                    log::warn!("ONVIF pull {endpoint} -> {app}/{name}: {e:#}");
                }
            });
            json!({"code":0,"stream":key,"endpoint":response_endpoint})
        }
        "/api/rtsp/pull" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let key = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            let url = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("url="))
                .unwrap_or("");
            let (app, name) = key.split_once('/').unwrap_or(("", ""));
            if app.is_empty() || name.is_empty() || url.is_empty() {
                return respond_json(
                    &mut socket,
                    400,
                    &json!({"code":400,"message":"stream=app/name&url=required"}),
                )
                .await;
            }
            let streams = state.streams.clone();
            let response_url = url.to_string();
            let url = url.to_string();
            let (app, name) = (app.to_string(), name.to_string());
            tokio::spawn(async move {
                if let Err(e) = crate::rtsp_pull::pull(&url, streams, &app, &name).await {
                    log::warn!("RTSP pull {url}: {e:#}");
                }
            });
            json!({"code":0,"stream":key,"url":response_url})
        }
        "/api/webtransport/push" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let key = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            let url = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("url="))
                .unwrap_or("");
            let (app, name) = key.split_once('/').unwrap_or(("", ""));
            let Some(stream) = state.streams.get(app, name) else {
                return respond_json(
                    &mut socket,
                    404,
                    &json!({"code": 404, "message": "stream not found"}),
                )
                .await;
            };
            let target = url.to_string();
            let egress_target = target.clone();
            let egress_key = key.to_string();
            tokio::spawn(async move {
                if let Err(e) = m7s_plugin_webtransport::push(stream, &egress_target).await {
                    log::warn!("WebTransport egress {egress_key} -> {egress_target}: {e:#}");
                }
            });
            json!({"code": 0, "stream": key, "target": target})
        }
        "/api/srt/push" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let key = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            let url = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("url="))
                .unwrap_or("");
            let id = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("id="))
                .unwrap_or("");
            let (app, name) = key.split_once('/').unwrap_or(("", ""));
            let Some(stream) = state.streams.get(app, name) else {
                return respond_json(
                    &mut socket,
                    404,
                    &json!({"code": 404, "message": "stream not found"}),
                )
                .await;
            };
            let target = url.strip_prefix("srt://").unwrap_or(url).to_string();
            let stream_id = if id.is_empty() {
                key.to_string()
            } else {
                id.to_string()
            };
            let egress_target = target.clone();
            let egress_id = stream_id.clone();
            tokio::spawn(async move {
                if let Err(e) = m7s_plugin_srt::push(stream, &egress_target, &egress_id).await {
                    log::warn!("SRT egress {egress_id} -> {egress_target}: {e:#}");
                }
            });
            json!({"code": 0, "stream": key, "target": target, "stream_id": stream_id})
        }
        "/api/snapshot/history" | "/api/snapshot/query" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let arg = |name: &str| {
                q.split('&')
                    .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
            };
            let stream = arg("stream");
            let start = arg("start").and_then(|v| v.parse::<u64>().ok());
            let end = arg("end").and_then(|v| v.parse::<u64>().ok());
            let limit = arg("limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(100);
            let rows = crate::snap::history(stream, start, end, limit);
            json!({"code":0,"data":{"list":rows,"count":rows.len()}})
        }
        "/api/snapshot/delete" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let path = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("path="))
                .unwrap_or("");
            json!({"code":0,"deleted":crate::snap::delete(path)})
        }
        "/api/snapshot" => {
            let stream = target
                .split_once('?')
                .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("stream=")))
                .unwrap_or("live/test");
            let text = target
                .split_once('?')
                .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("text=")))
                .filter(|t| !t.is_empty());
            let (app, name) = stream.split_once('/').unwrap_or(("live", "test"));
            match crate::snap::capture_with_watermark(app, name, text).await {
                Ok(path) => json!({"code":0,"path":path}),
                Err(e) => json!({"code":500,"message":e}),
            }
        }
        "/api/snapshot/batch" => {
            let body: Value = serde_json::from_str(request_body).unwrap_or(Value::Null);
            let text = body["text"].as_str().filter(|t| !t.is_empty());
            let streams: Vec<(String, String)> = body["streams"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|v| v.as_str())
                        .filter_map(|s| {
                            s.split_once('/')
                                .map(|(a, n)| (a.to_string(), n.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let paths = crate::snap::capture_batch(&streams, text).await;
            let count = paths.len();
            json!({"code":0,"data":paths,"count":count})
        }
        "/api/dynamic/info" => crate::dynamic::info(),
        "/api/dynamic" => {
            let msg = target
                .split_once('?')
                .and_then(|(_, q)| q.split('&').find_map(|kv| kv.strip_prefix("msg=")))
                .unwrap_or("");
            match crate::dynamic::echo(msg) {
                Some(text) => json!({"loaded": true, "echo": text}),
                None => json!({"loaded": false}),
            }
        }
        "/api/hls" => json!({"code":0,"data":{"hls":true}}),
        "/cluster/api/status/local" => state.cluster.status_json(),
        "/cluster/api/servers" => state.cluster.servers_json(),
        "/cluster/api/sessions" => state.cluster.sessions_json(),
        "/cluster/api/relay/sessions" => state.cluster.relays_json(),
        "/cluster/api/allocate/play" => {
            let q = target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let app = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("app="))
                .unwrap_or("live");
            let name = q
                .split('&')
                .find_map(|kv| kv.strip_prefix("stream="))
                .unwrap_or("");
            let (server_id, redirect, address) = state.cluster.allocate_play(app, name);
            json!({
                "code":0,
                "data":{"server_id":server_id,"redirect":redirect,"address":address,"app":app,"stream":name}
            })
        }
        _ => {
            return respond_json(&mut socket, 404, &json!({"code":404,"message":"not found"}))
                .await;
        }
    };
    respond_json(&mut socket, 200, &body).await
}

fn parse_flv_path(path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix("/flv/")?;
    let rest = rest.strip_suffix(".flv").unwrap_or(rest);
    let (app, name) = rest.split_once('/')?;
    Some((app.to_string(), name.to_string()))
}

fn parse_hls_path(path: &str) -> Option<(String, String, String)> {
    let rest = path.strip_prefix("/hls/")?;
    let mut parts = rest.split('/');
    let app = parts.next()?;
    let name = parts.next()?;
    let file = parts.next()?;
    Some((app.to_string(), name.to_string(), file.to_string()))
}

async fn write_two<S>(socket: &mut S, first: &[u8], second: &[u8]) -> std::io::Result<()>
where
    S: AsyncWrite + Unpin,
{
    let mut a = 0usize;
    let mut b = 0usize;
    while a < first.len() || b < second.len() {
        let bufs = [IoSlice::new(&first[a..]), IoSlice::new(&second[b..])];
        let n = socket.write_vectored(&bufs).await?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "zero-length write",
            ));
        }
        let take_first = (first.len() - a).min(n);
        a += take_first;
        let rest = n - take_first;
        if rest > 0 {
            b = (b + rest).min(second.len());
        }
    }
    Ok(())
}

async fn respond_customer<S>(socket: &mut S, result: Result<Value, (u16, String)>) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    match result {
        Ok(v) => respond_json(socket, 200, &v).await,
        Err((code, message)) => {
            respond_json(socket, code, &json!({"code":code,"message":message})).await
        }
    }
}

async fn serve_hls<S>(
    mut socket: S,
    state: AppState,
    app: &str,
    name: &str,
    file: &str,
    query: &str,
    range: Option<(usize, usize)>,
) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    if app == "vod" {
        return serve_hls_vod(&mut socket, &state, name, file).await;
    }
    if state.streams.get(app, name).is_none() {
        let _ = state.cluster.ensure_relay(app, name).await;
        // WaitQueue for HLS playlists: subscribe-before-publish waits for the
        // publisher (same [server] wait_timeout as HTTP-FLV), unless a shard
        // redirect should be returned immediately.
        if state.streams.get(app, name).is_none()
            && file.ends_with(".m3u8")
            && state.cluster.redirect_hls(app, name).is_none()
        {
            let wait_enabled = crate::current_config()
                .map(|c| c.server.wait_timeout > 0)
                .unwrap_or(false);
            let _ = crate::http_flv::wait_for_stream(&state, app, name).await;
            // WaitQueue semantics: when waiting is explicitly enabled and no
            // publisher appeared, return an error instead of serving the
            // legacy empty playlist for a nonexistent stream.
            if wait_enabled && state.streams.get(app, name).is_none() {
                return respond_text(&mut socket, 404, "text/plain", "stream not found").await;
            }
        }
    }
    if !crate::plugins::enabled("hls") {
        return respond_text(&mut socket, 404, "text/plain", "HLS plugin disabled").await;
    }
    let Some(hls) = state.hls.ensure(app, name) else {
        return respond_text(&mut socket, 404, "text/plain", "HLS disabled").await;
    };
    if file == "index.m3u8" && query.split('&').any(|kv| kv.starts_with("_HLS_msn=")) {
        // LL-HLS blocking reload: wait briefly for the requested media sequence.
        if let Some(msn) = query
            .split('&')
            .find_map(|kv| kv.strip_prefix("_HLS_msn="))
            .and_then(|v| v.parse::<u64>().ok())
        {
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while hls.latest_seq() < msn && std::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        let playlist = hls.llhls_playlist(4);
        return respond_text(
            &mut socket,
            200,
            "application/vnd.apple.mpegurl",
            &signed_hls(&playlist, query),
        )
        .await;
    }
    if file == "master.m3u8" {
        let master = state
            .hls
            .master_playlist(app, name)
            .or_else(|| hls_master(&state, app, name));
        return match master {
            Some(text) => {
                respond_text(
                    &mut socket,
                    200,
                    "application/vnd.apple.mpegurl",
                    &signed_hls(&text, query),
                )
                .await
            }
            None => respond_text(&mut socket, 404, "text/plain", "no HLS variants").await,
        };
    }
    if file == "key.bin" {
        return respond_bytes(&mut socket, 200, "application/octet-stream", &hls.key()).await;
    }
    if file == "index.m3u8" {
        if let Some(master) = state.hls.master_playlist(app, name) {
            return respond_text(
                &mut socket,
                200,
                "application/vnd.apple.mpegurl",
                &signed_hls(&master, query),
            )
            .await;
        }
        let rewind = query
            .split('&')
            .any(|kv| kv.eq_ignore_ascii_case("_HLS_rewind=YES"));
        if !rewind && !hls.has_segments() && state.streams.get(app, name).is_some() {
            // A lazy HLS stream starts segmenting on first request. Hold the
            // first playlist briefly so clients do not cache an empty list.
            let target = state.hls.target_secs().clamp(1, 4);
            let deadline = std::time::Instant::now() + Duration::from_secs(target);
            while !hls.has_segments() && std::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        let playlist = if rewind {
            hls.playlist_rewind(4)
        } else {
            hls.playlist(4)
        };
        return respond_text(
            &mut socket,
            200,
            "application/vnd.apple.mpegurl",
            &signed_hls(&playlist, query),
        )
        .await;
    }
    let seq = file
        .strip_prefix("seg-")
        .and_then(|s| s.strip_suffix(".ts"))
        .and_then(|s| s.parse::<u64>().ok());
    let data = seq.and_then(|seq| hls.segment(seq).or_else(|| hls.partial_segment(seq)));
    match data {
        Some(data) => respond_bytes_range(&mut socket, "video/mp2t", data.as_slice(), range).await,
        None => respond_text(&mut socket, 404, "text/plain", "segment not found").await,
    }
}

async fn serve_hls_vod<S>(socket: &mut S, state: &AppState, asset: &str, file: &str) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    if file == "index.m3u8" {
        return match state.hls.vod_playlist(asset) {
            Some(text) => respond_text(socket, 200, "application/vnd.apple.mpegurl", &text).await,
            None => respond_text(socket, 404, "text/plain", "vod not found").await,
        };
    }
    if file == "key.bin" {
        return respond_bytes(
            socket,
            200,
            "application/octet-stream",
            &state.hls.key_bytes(),
        )
        .await;
    }
    let seq = file
        .strip_prefix("seg-")
        .and_then(|s| s.strip_suffix(".ts"))
        .and_then(|s| s.parse::<u64>().ok());
    match seq.and_then(|seq| state.hls.vod_segment(asset, seq)) {
        Some(data) => {
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
                data.len()
            );
            write_two(socket, header.as_bytes(), data.as_slice()).await?;
            socket.flush().await?;
            Ok(())
        }
        None => respond_text(socket, 404, "text/plain", "vod segment not found").await,
    }
}

pub(crate) async fn respond_json<S>(socket: &mut S, status: u16, body: &Value) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let bytes = serde_json::to_vec(body)?;
    respond_text(
        socket,
        status,
        "application/json",
        &String::from_utf8_lossy(&bytes),
    )
    .await
}

pub(crate) async fn respond_text<S>(
    socket: &mut S,
    status: u16,
    content_type: &str,
    body: &str,
) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body.as_bytes()).await?;
    socket.flush().await?;
    let _ = socket.shutdown().await;
    Ok(())
}

async fn respond_bytes<S>(
    socket: &mut S,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let reason = if status == 200 { "OK" } else { "Error" };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body).await?;
    socket.flush().await?;
    let _ = socket.shutdown().await;
    Ok(())
}
/// Reuse `/api/streams` response buffers (up to 4 x ~2 MB) so each poll does not
/// allocate/free a multi-megabyte Vec; the buffer is cleared by
/// `streams_json_into` before writing.
static STREAMS_JSON_BUFFERS: OnceLock<Mutex<Vec<Vec<u8>>>> = OnceLock::new();

fn streams_json_buffers() -> &'static Mutex<Vec<Vec<u8>>> {
    STREAMS_JSON_BUFFERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn take_streams_json_buffer() -> Vec<u8> {
    streams_json_buffers()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pop()
        .unwrap_or_default()
}

fn put_streams_json_buffer(mut buf: Vec<u8>) {
    buf.clear();
    if buf.capacity() <= 4 * 1024 * 1024 {
        let mut pool = streams_json_buffers()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if pool.len() < 4 {
            pool.push(buf);
        }
    }
}

/// Feed a synthetic FLV stream into the local manager (tests / ingest adapters).
pub fn push_tag(streams: &StreamManager, app: &str, name: &str, tag: FlvTag) {
    streams.get_or_create(app, name).push(Arc::new(tag));
}

const ADMIN_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>m7s-rs Admin</title>
<style>body{font:14px system-ui;margin:2rem;background:#111;color:#eee}table{border-collapse:collapse;width:100%}th,td{border:1px solid #333;padding:.5rem;text-align:left}code{color:#7cf}</style></head>
<body><h1>m7s-rs Admin</h1>
<p>Token <input id="token" size="36" placeholder="API token or JWT"> <button onclick="saveToken()">Save</button> <a href="/player" style="color:#7cf">Player</a></p>
<p>Streams: <span id="count">-</span></p><table><thead><tr><th>App</th><th>Stream</th><th>Subscribers</th><th>Bytes</th><th>Started</th><th></th></tr></thead><tbody id="rows"></tbody></table>
<h2>Plugins</h2><table><thead><tr><th>Name</th><th>Status</th><th></th></tr></thead><tbody id="plugs"></tbody></table>
<script>
const tok=()=>localStorage.getItem('m7s_token')||'';
const hdr=()=>tok()?{'Authorization':'Bearer '+tok()}:{};
function saveToken(){localStorage.setItem('m7s_token',document.getElementById('token').value);load();loadPlugins();}
async function load(){
 const r=await fetch('/api/streams',{headers:hdr()}); const j=await r.json();
 const list=(j.data&&j.data.streams)||[]; document.getElementById('count').textContent=list.length;
 document.getElementById('rows').innerHTML=list.map(s=>`<tr><td>${s.app}</td><td>${s.name}</td><td>${s.subscribers}</td><td>${s.bytes}</td><td>${s.started}</td><td><button onclick="del('${s.key}')">Delete</button></td></tr>`).join('');
}
async function loadPlugins(){
 const r=await fetch('/api/plugins',{headers:hdr()}); const j=await r.json();
 const list=(j.plugins)||[];
 document.getElementById('plugs').innerHTML=list.map(p=>`<tr><td>${p.name}</td><td>${p.status}</td><td><button onclick="toggle('${p.name}',${p.status!=='enabled'})">${p.status==='enabled'?'Disable':'Enable'}</button></td></tr>`).join('');
}
async function toggle(n,on){await fetch('/api/plugins/toggle?name='+encodeURIComponent(n)+'&enabled='+(on?1:0),{headers:hdr()});loadPlugins();}
async function del(k){await fetch('/api/stream/delete?stream='+encodeURIComponent(k),{headers:hdr()});load();}
document.getElementById('token').value=tok(); load(); loadPlugins(); setInterval(load,3000);
</script></body></html>"#;

const SDK_JS: &str = include_str!("../web/sdk.js");
const ADAPTER_COMMON_JS: &str = include_str!("../web/adapters/adapter_common.js");
const ADAPTER_ZEGO_JS: &str = include_str!("../web/adapters/zego/index.js");
const ADAPTER_AGORA_JS: &str = include_str!("../web/adapters/agora/index.js");
const ADAPTER_E2E_HTML: &str = include_str!("../tools/adapter_e2e.html");
const ADMIN_REACT_JS: &str = include_str!("../web/admin.js");
const ADMIN_REACT_HTML: &str = "<!doctype html><html><body><div id=\"root\"></div><script src=\"/admin.js\"></script></body></html>";
const PLAYER_HTML: &str = include_str!("../web/player.html");

fn hls_master(state: &AppState, app: &str, name: &str) -> Option<String> {
    let streams = state.streams.list();
    let has = streams
        .iter()
        .any(|s| s["app"].as_str() == Some(app) && s["name"].as_str() == Some(name));
    if !has {
        return None;
    }
    let mut variants: Vec<(String, u32)> =
        vec![(name.to_string(), hls_bandwidth(name).unwrap_or(800))];
    for s in streams.iter() {
        if s["app"].as_str() != Some(app) {
            continue;
        }
        let Some(variant) = s["name"].as_str() else {
            continue;
        };
        if variant == name {
            continue;
        }
        let Some(rest) = variant.strip_prefix(&format!("{name}_")) else {
            continue;
        };
        let Some(kbps) = rest.parse::<u32>().ok().filter(|v| *v >= 100) else {
            continue;
        };
        variants.push((variant.to_string(), kbps));
    }
    variants.sort_by_key(|(_, kbps)| *kbps);
    variants.dedup_by(|a, b| a.1 == b.1);
    let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-INDEPENDENT-SEGMENTS\n");
    for (variant, kbps) in variants {
        out.push_str(&format!(
            "#EXT-X-STREAM-INF:BANDWIDTH={},CODECS=\"avc1.42e01e,mp4a.40.2\"\n../{variant}/index.m3u8\n",
            kbps.saturating_mul(1000)
        ));
    }
    Some(out)
}

fn hls_bandwidth(name: &str) -> Option<u32> {
    name.rsplit_once('_')
        .and_then(|(_, suffix)| suffix.parse::<u32>().ok())
        .filter(|v| *v >= 100)
}

fn fmp4_segment(data: &[u8], seq: u64, enabled: bool, key: &[u8; 16]) -> Vec<u8> {
    if enabled {
        crate::hls::encrypt_segment(data, key, seq)
    } else {
        data.to_vec()
    }
}

pub(crate) async fn respond_redirect<S>(socket: &mut S, location: &str) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let head = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n"
    );
    socket.write_all(head.as_bytes()).await?;
    socket.flush().await?;
    let _ = socket.shutdown().await;
    Ok(())
}

fn parse_range(value: &str) -> Option<(usize, usize)> {
    let (start, end) = value.split_once('-')?;
    let start: usize = start.trim().parse().ok()?;
    let end = end.trim();
    if end.is_empty() {
        Some((start, usize::MAX))
    } else {
        Some((start, end.parse().ok()?))
    }
}

async fn respond_bytes_range<S>(
    socket: &mut S,
    content_type: &str,
    body: &[u8],
    range: Option<(usize, usize)>,
) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let Some((start, requested_end)) = range else {
        return respond_bytes(socket, 200, content_type, body).await;
    };
    if start >= body.len() {
        return respond_text(socket, 416, "text/plain", "range not satisfiable").await;
    }
    let end = requested_end.min(body.len() - 1);
    if end < start {
        return respond_text(socket, 416, "text/plain", "bad range").await;
    }
    let chunk = &body[start..=end];
    let head = format!(
        "HTTP/1.1 206 Partial Content\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        chunk.len(),
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(chunk).await?;
    socket.flush().await?;
    let _ = socket.shutdown().await;
    Ok(())
}

fn fmp4_playlist_key(mut playlist: String) -> String {
    let map = "#EXT-X-MAP:URI=\"init.mp4\"";
    if playlist.contains(map) {
        playlist = playlist.replacen(
            map,
            "#EXT-X-MAP:URI=\"init.mp4\"\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"",
            1,
        );
    }
    playlist
}

fn http_sndbuf() -> usize {
    static SNDBUF: OnceLock<usize> = OnceLock::new();
    *SNDBUF.get_or_init(|| {
        std::env::var("M7S_HTTP_SNDBUF")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(64 * 1024)
    })
}

fn signed_hls(text: &str, query: &str) -> String {
    if query.is_empty() || !query.contains("secret=") {
        return text.to_string();
    }
    text.lines()
        .map(|line| {
            let t = line.trim_end();
            if (t.ends_with(".ts") || t.ends_with(".m3u8")) && !t.contains('?') {
                format!("{t}?{query}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn remove_record_path(path: &str) -> bool {
    let p = std::path::Path::new(path);
    if p.is_dir() {
        std::fs::remove_dir_all(p).is_ok()
    } else {
        std::fs::remove_file(p).is_ok()
    }
}
fn safe_record_path(rel: &str) -> Option<std::path::PathBuf> {
    let root = std::fs::canonicalize("data/mp4").ok()?;
    let p = root.join(rel).canonicalize().ok()?;
    (p.starts_with(&root) && p.is_file()).then_some(p)
}

async fn serve_annexb<S>(socket: &mut S, state: &AppState, rest: &str) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    let path = rest.split('?').next().unwrap_or(rest);
    let Some((app, name)) = path.split_once('/') else {
        return respond_text(socket, 404, "text/plain", "stream not found").await;
    };
    let Some(stream) = state.streams.get(app, name) else {
        return respond_text(socket, 404, "text/plain", "stream not found").await;
    };
    let tags = stream.cache_snapshot_all();
    let mut out = Vec::new();
    if let Some(config) = tags
        .iter()
        .find(|t| t.tag_type == 9 && t.data.len() > 5 && t.data[1] == 0)
    {
        append_avcc_config(&config.data[5..], &mut out);
    }
    if let Some(frame) = tags
        .iter()
        .rev()
        .find(|t| t.tag_type == 9 && t.data.len() > 5 && t.data[1] == 1 && t.data[0] >> 4 == 1)
    {
        out.extend_from_slice(&m7s_codec::avcc_to_annexb(&frame.data[5..]));
    }
    if out.is_empty() {
        return respond_text(socket, 404, "text/plain", "no keyframe").await;
    }
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        out.len()
    );
    socket.write_all(header.as_bytes()).await?;
    socket.write_all(&out).await?;
    Ok(())
}

fn append_avcc_config(avcc: &[u8], out: &mut Vec<u8>) {
    if avcc.len() < 7 {
        return;
    }
    let mut i = 6usize;
    let sps = (avcc[5] & 0x1f) as usize;
    for _ in 0..sps {
        if i + 2 > avcc.len() {
            return;
        }
        let n = u16::from_be_bytes([avcc[i], avcc[i + 1]]) as usize;
        i += 2;
        if i + n > avcc.len() {
            return;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&avcc[i..i + n]);
        i += n;
    }
    if i >= avcc.len() {
        return;
    }
    let pps = avcc[i] as usize;
    i += 1;
    for _ in 0..pps {
        if i + 2 > avcc.len() {
            return;
        }
        let n = u16::from_be_bytes([avcc[i], avcc[i + 1]]) as usize;
        i += 2;
        if i + n > avcc.len() {
            return;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&avcc[i..i + n]);
        i += n;
    }
}

const DASHBOARD_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>m7s dashboard</title><style>body{font-family:system-ui;margin:2rem}table{border-collapse:collapse;width:100%}td,th{border:1px solid #ccc;padding:.4rem;text-align:left}</style></head><body><h1>m7s dashboard</h1><p id="summary">loading...</p><table><thead><tr><th>app</th><th>name</th><th>subscribers</th><th>bytes</th><th>p99 us</th></tr></thead><tbody id="rows"></tbody></table><script>async function load(){const r=await fetch('/api/streams');const j=await r.json();const s=(j.data&&j.data.streams)||[];const subs=s.reduce((a,x)=>a+(x.subscribers||0),0);document.getElementById('summary').textContent=`streams=${s.length} subscribers=${subs}`;document.getElementById('rows').innerHTML=s.map(x=>`<tr><td>${x.app}</td><td>${x.name}</td><td>${x.subscribers}</td><td>${x.bytes}</td><td>${x.latency_p99_us||0}</td></tr>`).join('')}load();setInterval(load,5000);const es=new EventSource('/events');es.onmessage=(e)=>{const j=JSON.parse(e.data);document.getElementById('summary').textContent='streams='+j.streams+' subscribers='+j.subscribers}</script></body></html>"#;

#[cfg(test)]
mod signed_hls_tests {
    use super::signed_hls;
    #[test]
    fn appends_signature_to_uris() {
        let text = "#EXTM3U\n#EXTINF:2,\nseg-1.ts\nindex.m3u8";
        let out = signed_hls(text, "expire=abc&secret=def");
        assert!(out.contains("seg-1.ts?expire=abc&secret=def"));
        assert!(out.contains("index.m3u8?expire=abc&secret=def"));
    }
}
