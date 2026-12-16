#![allow(clippy::collapsible_if)]
#![allow(clippy::items_after_test_module)]
//! GB28181 SIP/PS implementation.
//!
//! Provides REGISTER/MESSAGE keepalive, Catalog, INVITE/Playback dialogs,
//! RTP/PS media receive (`run_media`), platform/cascade helpers and PS→FLV
//! conversion. Real-device interop is validated only at the boundary level;
//! see `docs/GB28181_VALIDATION_2026-12-13.md`.

pub mod platform;
mod port_bitmap;
pub use port_bitmap::PortBitmap;
pub mod ps;
pub mod ps_flv;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::Result;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

use m7s_sdk::StreamApi;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct Device {
    pub id: String,
    pub contact: String,
    pub expires_ms: i64,
    pub last_seen_ms: i64,
}

#[derive(Default)]
struct GbSession {
    demux: PsDemuxer,
    sps: Vec<u8>,
    pps: Vec<u8>,
    ts: u32,
    config_sent: bool,
    asc: Vec<u8>,
    audio_ts: u32,
    last_seq: Option<u16>,
    pending: BTreeMap<u16, Vec<u8>>,
}

struct DownloadSink {
    id: String,
    path: std::path::PathBuf,
    file: Option<std::fs::File>,
    bytes: u64,
    started_ms: i64,
}

pub struct GbState {
    domain: String,
    password: String,
    media_port: u16,
    port_bitmap: RwLock<Option<PortBitmap>>,
    media_stops: Mutex<HashMap<String, (u16, Arc<AtomicBool>)>>,
    devices: RwLock<HashMap<String, Device>>,
    nonces: RwLock<HashMap<String, i64>>,
    media: RwLock<MediaStats>,
    streams: Arc<dyn StreamApi>,
    sessions: RwLock<HashMap<String, GbSession>>,
    ptz: RwLock<Option<String>>,
    playback: RwLock<PlaybackState>,
    last_invite: RwLock<String>,
    playback_target: RwLock<Option<std::net::SocketAddr>>,
    dialogs: RwLock<HashMap<String, InviteDialog>>,
    last_catalog: RwLock<String>,
    download: RwLock<Option<DownloadSink>>,
    last_record_info: RwLock<String>,
    context: Option<m7s_sdk::EngineContext>,
}

#[derive(Debug, Clone)]
pub struct InviteDialog {
    pub contact: String,
    pub from: String,
    pub to: String,
    pub call_id: String,
    pub from_tag: String,
}

impl GbState {
    pub fn new(
        domain: &str,
        password: &str,
        media_port: u16,
        streams: Arc<dyn StreamApi>,
    ) -> Arc<Self> {
        Arc::new(Self {
            domain: domain.to_string(),
            password: password.to_string(),
            media_port,
            port_bitmap: RwLock::new(None),
            media_stops: Mutex::new(HashMap::new()),
            devices: RwLock::new(HashMap::new()),
            nonces: RwLock::new(HashMap::new()),
            media: RwLock::new(MediaStats::default()),
            streams,
            sessions: RwLock::new(HashMap::new()),
            ptz: RwLock::new(None),
            playback: RwLock::new(PlaybackState::default()),
            last_invite: RwLock::new(String::new()),
            playback_target: RwLock::new(None),
            dialogs: RwLock::new(HashMap::new()),
            last_catalog: RwLock::new(String::new()),
            download: RwLock::new(None),
            last_record_info: RwLock::new(String::new()),
            context: None,
        })
    }

    /// Configure a media port range such as `30000-30100`; empty keeps one port.
    pub fn set_media_range(&self, range: &str) -> bool {
        match PortBitmap::parse(range.trim()) {
            Some(pb) => {
                *self.port_bitmap.write().unwrap_or_else(|e| e.into_inner()) = Some(pb);
                true
            }
            None => false,
        }
    }

    pub fn media_ports_json(&self) -> Value {
        let bitmap = self.port_bitmap.read().unwrap_or_else(|e| e.into_inner());
        match &*bitmap {
            Some(pb) => json!({
                "range": true,
                "available": pb.available(),
                "used": pb.used(),
            }),
            None => json!({"range": false, "port": self.media_port}),
        }
    }

    /// Allocate a dedicated media port and start its RTP listener.
    async fn allocate_media(self: &Arc<Self>, device_id: &str) -> Result<u16> {
        self.release_media_port(device_id);
        let port = {
            let bitmap = self.port_bitmap.read().unwrap_or_else(|e| e.into_inner());
            bitmap.as_ref().and_then(PortBitmap::allocate)
        };
        let Some(port) = port else {
            return Ok(self.media_port);
        };
        let socket = match UdpSocket::bind(("0.0.0.0", port)).await {
            Ok(socket) => socket,
            Err(e) => {
                if let Some(pb) = &*self.port_bitmap.read().unwrap_or_else(|e| e.into_inner()) {
                    pb.release(port);
                }
                return Err(e.into());
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.media_stops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(device_id.to_string(), (port, stop.clone()));
        let state = self.clone();
        tokio::spawn(async move {
            if let Err(e) = run_media_until(socket, state, Some(stop)).await {
                log::warn!("GB28181 media port stopped: {e:#}");
            }
        });
        Ok(port)
    }

    fn release_media_port(&self, device_id: &str) {
        if let Some((port, stop)) = self
            .media_stops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(device_id)
        {
            stop.store(true, Ordering::Relaxed);
            if let Some(pb) = &*self.port_bitmap.read().unwrap_or_else(|e| e.into_inner()) {
                pb.release(port);
            }
        }
    }

    fn fresh_nonce(&self) -> String {
        let nonce = format!("{:x}", now_ms());
        self.nonces
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(nonce.clone(), now_ms() + 60_000);
        nonce
    }

    pub fn playback(&self) -> PlaybackState {
        self.playback
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn last_ptz(&self) -> Option<String> {
        self.ptz.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_ptz_cmd(&self, cmd: &str) {
        *self.ptz.write().unwrap_or_else(|e| e.into_inner()) = Some(cmd.to_string());
    }

    pub fn set_playback_state(
        &self,
        paused: Option<bool>,
        speed: Option<f32>,
        range: Option<String>,
    ) {
        let mut p = self.playback.write().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = paused {
            p.paused = v;
        }
        if let Some(v) = speed {
            p.speed = v;
        }
        if let Some(v) = range {
            p.range = v;
        }
    }

    /// Send a Catalog query to a device.
    pub async fn send_catalog(&self, device_id: &str, sn: &str) -> Result<()> {
        let body = format!(
            "<?xml version=\"1.0\"?>\n<Query><CmdType>Catalog</CmdType><SN>{sn}</SN><DeviceID>{device_id}</DeviceID></Query>"
        );
        self.send_sip(device_id, "MESSAGE", "Application/MANSCDP+xml", &body)
            .await
    }

    /// Build a GB28181 DeviceControl MESSAGE body.
    pub fn device_control_body(device_id: &str, inner: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?>\n<Control><CmdType>DeviceControl</CmdType><SN>1</SN><DeviceID>{device_id}</DeviceID>{inner}</Control>"
        )
    }

    /// Send a generic DeviceControl command (RecordCmd, TeleBoot, ...).
    pub async fn send_control(&self, device_id: &str, inner: &str) -> Result<()> {
        let body = Self::device_control_body(device_id, inner);
        self.send_sip(device_id, "MESSAGE", "Application/MANSCDP+xml", &body)
            .await
    }

    pub async fn send_record(&self, device_id: &str, start: bool) -> Result<()> {
        let cmd = if start { "Record" } else { "StopRecord" };
        self.send_control(device_id, &format!("<RecordCmd>{cmd}</RecordCmd>"))
            .await
    }

    pub async fn send_reboot(&self, device_id: &str) -> Result<()> {
        self.send_control(device_id, "<TeleBoot>Boot</TeleBoot>")
            .await
    }

    pub async fn send_iframe(&self, device_id: &str) -> Result<()> {
        self.send_control(device_id, "<IFameCmd>Send</IFameCmd>")
            .await
    }

    /// Send a PTZ control MESSAGE to a registered device (no digest auth yet).
    pub async fn send_ptz(&self, device_id: &str, cmd: &str) -> Result<()> {
        let body = Self::device_control_body(device_id, &format!("<PTZCmd>{cmd}</PTZCmd>"));
        self.send_sip(device_id, "MESSAGE", "Application/MANSCDP+xml", &body)
            .await?;
        self.set_ptz_cmd(cmd);
        Ok(())
    }

    /// Send INVITE with SDP, ACK a 200 response and remember the dialog.
    async fn invite_with_sdp(
        &self,
        device_id: &str,
        sdp: &str,
        mode: &str,
    ) -> Result<Option<String>> {
        let resp = self
            .send_sip_resp(device_id, "INVITE", "application/sdp", sdp)
            .await?;
        *self.last_invite.write().unwrap_or_else(|e| e.into_inner()) = mode.to_string();
        let Some(resp) = resp else { return Ok(None) };
        if !resp.lines().next().unwrap_or("").contains(" 200 ") {
            return Ok(None);
        }
        let contact = header_value(&resp, "Contact")
            .or_else(|| {
                self.devices
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(device_id)
                    .map(|d| d.contact.clone())
            })
            .ok_or_else(|| anyhow::anyhow!("no contact"))?;
        let from = header_value(&resp, "From").unwrap_or_default();
        let to = header_value(&resp, "To").unwrap_or_default();
        let call_id = header_value(&resp, "Call-ID").unwrap_or_default();
        let from_tag = from
            .split(";tag=")
            .nth(1)
            .map(|s| s.split(';').next().unwrap_or(s).to_string())
            .unwrap_or_default();
        let addr = parse_sip_addr(&contact).ok_or_else(|| anyhow::anyhow!("bad contact"))?;
        let socket = UdpSocket::bind("0.0.0.0:0").await?;
        let ack = format!(
            "ACK {contact} SIP/2.0\r\nVia: SIP/2.0/UDP {};branch=z9hG4bK{}\r\nFrom: {from}\r\nTo: {to}\r\nCall-ID: {call_id}\r\nCSeq: 2 ACK\r\nMax-Forwards: 70\r\nContent-Length: 0\r\n\r\n",
            socket.local_addr()?,
            now_ms()
        );
        socket.send_to(ack.as_bytes(), addr).await?;
        self.dialogs
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                device_id.to_string(),
                InviteDialog {
                    contact,
                    from,
                    to,
                    call_id,
                    from_tag,
                },
            );
        Ok(Some(resp))
    }

    pub async fn send_invite(self: &Arc<Self>, device_id: &str, stream: &str) -> Result<()> {
        let local = std::env::var("M7S_GB_LOCAL_IP").unwrap_or_else(|_| "127.0.0.1".to_string());
        let media_port = self.allocate_media(device_id).await?;
        let sdp = format!(
            "v=0\r\no={} 0 0 IN IP4 {local}\r\ns=Play\r\nc=IN IP4 {local}\r\nt=0 0\r\nm=video {} RTP/AVP 96\r\na=recvonly\r\na=rtpmap:96 PS/90000\r\ny={}\r\n",
            self.domain,
            media_port,
            stream.split('@').next_back().unwrap_or("0000000001")
        );
        self.invite_with_sdp(device_id, &sdp, "Live")
            .await
            .map(|_| ())
    }

    /// Start an audio broadcast (Talk) to a device.
    pub async fn send_broadcast(&self, device_id: &str) -> Result<()> {
        let local = std::env::var("M7S_GB_LOCAL_IP").unwrap_or_else(|_| "127.0.0.1".to_string());
        let sdp = format!(
            "v=0\r\no={} 0 0 IN IP4 {local}\r\ns=Talk\r\nc=IN IP4 {local}\r\nt=0 0\r\nm=audio {} RTP/AVP 8\r\na=sendonly\r\na=rtpmap:8 PCMA/8000\r\n",
            self.domain, self.media_port
        );
        self.invite_with_sdp(device_id, &sdp, "Talk")
            .await
            .map(|_| ())
    }

    /// Send PCMA silence RTP after a Talk INVITE (simple intercom downlink).
    pub async fn send_broadcast_audio(&self, device_id: &str, secs: u32) -> Result<u32> {
        let local = std::env::var("M7S_GB_LOCAL_IP").unwrap_or_else(|_| "127.0.0.1".to_string());
        let sdp = format!(
            "v=0\r\no={} 0 0 IN IP4 {local}\r\ns=Talk\r\nc=IN IP4 {local}\r\nt=0 0\r\nm=audio {} RTP/AVP 8\r\na=sendonly\r\na=rtpmap:8 PCMA/8000\r\n",
            self.domain, self.media_port
        );
        let resp = self
            .invite_with_sdp(device_id, &sdp, "Talk")
            .await?
            .ok_or_else(|| anyhow::anyhow!("no INVITE response"))?;
        let (ip, port) =
            parse_sdp_media(&resp).ok_or_else(|| anyhow::anyhow!("no media in SDP"))?;
        let target: std::net::SocketAddr = format!("{ip}:{port}")
            .parse()
            .map_err(|_| anyhow::anyhow!("bad media addr"))?;
        let socket = UdpSocket::bind("0.0.0.0:0").await?;
        let packets = secs.clamp(1, 60) * 50;
        for i in 0..packets {
            let seq = (i % 65536) as u16;
            let ts = i * 160;
            let mut pkt = Vec::with_capacity(13);
            pkt.extend_from_slice(&[0x80, 0x08]);
            pkt.extend_from_slice(&seq.to_be_bytes());
            pkt.extend_from_slice(&ts.to_be_bytes());
            pkt.extend_from_slice(&0x6d37735fu32.to_be_bytes());
            pkt.push(0xd5); // PCMA silence
            socket.send_to(&pkt, target).await?;
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        Ok(packets)
    }

    /// Start playback of a recorded range on a device.
    pub async fn send_playback(&self, device_id: &str, start: &str, end: &str) -> Result<()> {
        let local = std::env::var("M7S_GB_LOCAL_IP").unwrap_or_else(|_| "127.0.0.1".to_string());
        let sdp = format!(
            "v=0\r\no={} 0 0 IN IP4 {local}\r\ns=Playback\r\nc=IN IP4 {local}\r\nt={start} {end}\r\nm=video {} RTP/AVP 96\r\na=recvonly\r\na=rtpmap:96 PS/90000\r\na=downloadspeed:1\r\n",
            self.domain, self.media_port
        );
        self.invite_with_sdp(device_id, &sdp, "Playback")
            .await
            .map(|_| ())
    }

    /// Start a device recording download: INVITE playback and write raw PS to
    /// `data/gb_downloads/<id>.ps` until `stop_download`.
    pub async fn start_download(&self, device_id: &str, start: &str, end: &str) -> Result<String> {
        let id = format!("gbdl_{}", now_ms());
        let dir = std::path::Path::new("data/gb_downloads");
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("{id}.ps"));
        let file = std::fs::File::create(&path)?;
        *self.download.write().unwrap_or_else(|e| e.into_inner()) = Some(DownloadSink {
            id: id.clone(),
            path,
            file: Some(file),
            bytes: 0,
            started_ms: now_ms(),
        });
        self.send_playback(device_id, start, end).await?;
        Ok(id)
    }

    /// Append raw PS bytes received from the device while a download is active.
    pub fn append_download(&self, payload: &[u8]) -> bool {
        let mut guard = self.download.write().unwrap_or_else(|e| e.into_inner());
        let Some(sink) = guard.as_mut() else {
            return false;
        };
        if let Some(file) = sink.file.as_mut() {
            use std::io::Write;
            if file.write_all(payload).is_err() {
                return false;
            }
            sink.bytes += payload.len() as u64;
        }
        true
    }

    pub fn stop_download(&self, id: &str) -> Option<Value> {
        let mut guard = self.download.write().unwrap_or_else(|e| e.into_inner());
        let sink = guard.as_ref()?;
        if sink.id != id {
            return None;
        }
        let mut sink = guard.take().unwrap();
        if let Some(file) = sink.file.as_mut() {
            use std::io::Write;
            let _ = file.flush();
        }
        Some(json!({
            "id": sink.id,
            "path": sink.path.display().to_string(),
            "bytes": sink.bytes,
            "elapsed_ms": now_ms().saturating_sub(sink.started_ms),
        }))
    }

    pub fn download_status(&self) -> Value {
        let guard = self.download.read().unwrap_or_else(|e| e.into_inner());
        match guard.as_ref() {
            Some(sink) => json!({
                "active": true,
                "id": sink.id,
                "path": sink.path.display().to_string(),
                "bytes": sink.bytes,
                "elapsed_ms": now_ms().saturating_sub(sink.started_ms),
            }),
            None => json!({"active": false}),
        }
    }

    /// Forward a local stream to an upper platform over RTP/PS (cascade egress).
    pub async fn forward_stream(
        &self,
        app: &str,
        name: &str,
        target: std::net::SocketAddr,
    ) -> Result<()> {
        let stream = self
            .streams
            .stream(app, name)
            .ok_or_else(|| anyhow::anyhow!("stream not found: {app}/{name}"))?;
        let mut reader = stream.tag_reader();
        let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
        let mut mux = crate::ps::PsMuxer::default();
        let mut sps: Vec<u8> = Vec::new();
        let mut pps: Vec<u8> = Vec::new();
        loop {
            let mut sent = false;
            while let Some(tag) = reader.try_next() {
                sent = true;
                let pts = tag.timestamp.wrapping_mul(90);
                if tag.tag_type == 9 && tag.data.len() > 5 {
                    if tag.data[1] == 0 {
                        if let Some((s, p)) = parse_avc_config(&tag.data[5..]) {
                            sps = s;
                            pps = p;
                        }
                        continue;
                    }
                    if tag.data[1] != 1 {
                        continue;
                    }
                    let keyframe = tag.data[0] >> 4 == 1;
                    let video = avcc_to_annexb(&tag.data[5..], keyframe, &sps, &pps);
                    if video.is_empty() {
                        continue;
                    }
                    let ps = mux.pack(pts, &video, None, None);
                    for packet in mux.rtp(pts, &ps) {
                        socket.send_to(&packet, target).await?;
                    }
                } else if tag.tag_type == 8 && tag.data.len() > 2 && tag.data[1] == 1 {
                    let ps = mux.pack(pts, &[], Some(pts), Some(&tag.data[2..]));
                    for packet in mux.rtp(pts, &ps) {
                        socket.send_to(&packet, target).await?;
                    }
                }
            }
            if !sent {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }
    }

    /// Send BYE for the remembered dialog.
    pub async fn send_bye(&self, device_id: &str) -> Result<()> {
        self.release_media_port(device_id);
        let dialog = self
            .dialogs
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(device_id)
            .ok_or_else(|| anyhow::anyhow!("no invite dialog"))?;
        let addr = parse_sip_addr(&dialog.contact).ok_or_else(|| anyhow::anyhow!("bad contact"))?;
        let socket = UdpSocket::bind("0.0.0.0:0").await?;
        let bye = format!(
            "BYE {} SIP/2.0\r\nVia: SIP/2.0/UDP {};branch=z9hG4bK{}\r\nFrom: {}\r\nTo: {}\r\nCall-ID: {}\r\nCSeq: 3 BYE\r\nMax-Forwards: 70\r\nContent-Length: 0\r\n\r\n",
            dialog.contact,
            socket.local_addr()?,
            now_ms(),
            dialog.from,
            dialog.to,
            dialog.call_id
        );
        socket.send_to(bye.as_bytes(), addr).await?;
        Ok(())
    }

    async fn send_sip(&self, device_id: &str, method: &str, ctype: &str, body: &str) -> Result<()> {
        self.send_sip_resp(device_id, method, ctype, body)
            .await
            .map(|_| ())
    }

    async fn send_sip_resp(
        &self,
        device_id: &str,
        method: &str,
        ctype: &str,
        body: &str,
    ) -> Result<Option<String>> {
        let contact = {
            let devices = self.devices.read().unwrap_or_else(|e| e.into_inner());
            devices
                .get(device_id)
                .map(|d| d.contact.clone())
                .ok_or_else(|| anyhow::anyhow!("device not registered"))?
        };
        let addr = parse_sip_addr(&contact).ok_or_else(|| anyhow::anyhow!("bad contact"))?;
        let socket = UdpSocket::bind("0.0.0.0:0").await?;
        let branch = format!("z9hG4bK{}", now_ms());
        let call_id = format!("{}@{}", now_ms(), self.domain);
        let from_tag = format!("{}", now_ms());
        let msg = format!(
            "{method} {contact} SIP/2.0\r\nVia: SIP/2.0/UDP {};branch={branch}\r\nFrom: <sip:{}@{}>;tag={from_tag}\r\nTo: <{contact}>\r\nCall-ID: {call_id}\r\nCSeq: 1 {method}\r\nContent-Type: {ctype}\r\nMax-Forwards: 70\r\nContent-Length: {}\r\n\r\n{body}",
            socket.local_addr()?,
            self.domain,
            self.domain,
            body.len()
        );
        socket.send_to(msg.as_bytes(), addr).await?;
        let mut buf = [0u8; 8192];
        let mut resp = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            socket.recv_from(&mut buf),
        )
        .await
        .ok()
        .and_then(|r| r.ok())
        .map(|(n, _)| String::from_utf8_lossy(&buf[..n]).to_string());
        if let Some(r) = resp.clone() {
            if r.contains(" 401 ") || r.contains(" 407 ") {
                if let Some(auth) = self.digest_header(method, &contact, &r, &branch, &call_id) {
                    let msg = format!(
                        "{method} {contact} SIP/2.0\r\nVia: SIP/2.0/UDP {};branch={branch}\r\nFrom: <sip:{}@{}>;tag={from_tag}\r\nTo: <{contact}>\r\nCall-ID: {call_id}\r\nCSeq: 2 {method}\r\n{auth}Content-Type: {ctype}\r\nMax-Forwards: 70\r\nContent-Length: {}\r\n\r\n{body}",
                        socket.local_addr()?,
                        self.domain,
                        self.domain,
                        body.len()
                    );
                    socket.send_to(msg.as_bytes(), addr).await?;
                    resp = tokio::time::timeout(
                        std::time::Duration::from_secs(2),
                        socket.recv_from(&mut buf),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .map(|(n, _)| String::from_utf8_lossy(&buf[..n]).to_string());
                }
            }
        }
        Ok(resp)
    }

    fn digest_header(
        &self,
        method: &str,
        uri: &str,
        response: &str,
        _branch: &str,
        _call_id: &str,
    ) -> Option<String> {
        let line = response.lines().find(|l| {
            let lower = l.to_ascii_lowercase();
            lower.starts_with("www-authenticate:") || lower.starts_with("proxy-authenticate:")
        })?;
        let realm = header_param(line, "realm")?;
        let nonce = header_param(line, "nonce")?;
        let qop = header_param(line, "qop");
        let user = std::env::var("M7S_GB_USER").unwrap_or_else(|_| self.domain.clone());
        let cnonce = format!("{:x}", now_ms());
        let ha1 = md5_hex(&format!("{user}:{realm}:{}", self.password));
        let ha2 = md5_hex(&format!("{method}:{uri}"));
        let (response_hash, extra) = if qop.as_deref().is_some_and(|q| q.contains("auth")) {
            let nc = "00000001";
            (
                md5_hex(&format!("{ha1}:{nonce}:{nc}:{cnonce}:auth:{ha2}")),
                format!(", qop=auth, nc={nc}, cnonce=\"{cnonce}\""),
            )
        } else {
            (md5_hex(&format!("{ha1}:{nonce}:{ha2}")), String::new())
        };
        Some(format!(
            "Authorization: Digest username=\"{user}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{uri}\", response=\"{response_hash}\", algorithm=MD5{extra}\r\n"
        ))
    }

    pub fn playback_target(&self) -> Option<std::net::SocketAddr> {
        *self
            .playback_target
            .read()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn last_invite(&self) -> String {
        self.last_invite
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn last_catalog(&self) -> String {
        self.last_catalog
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn catalog_channels(&self) -> Value {
        let xml = self.last_catalog();
        let items: Vec<Value> = xml
            .split("<Item>")
            .skip(1)
            .filter_map(|chunk| {
                let id = tag_value(chunk, "DeviceID")?.to_string();
                let name = tag_value(chunk, "Name").unwrap_or(&id).to_string();
                let status = tag_value(chunk, "Status").unwrap_or("ON").to_string();
                Some(json!({"id":id,"name":name,"status":status}))
            })
            .collect();
        json!({"count": items.len(), "channels": items})
    }

    pub async fn send_record_info(
        &self,
        device_id: &str,
        sn: &str,
        start: &str,
        end: &str,
    ) -> Result<()> {
        let body = format!(
            "<?xml version=\"1.0\"?>\n<Query><CmdType>RecordInfo</CmdType><SN>{sn}</SN><DeviceID>{device_id}</DeviceID><StartTime>{start}</StartTime><EndTime>{end}</EndTime></Query>"
        );
        self.send_sip(device_id, "MESSAGE", "Application/MANSCDP+xml", &body)
            .await
    }

    pub fn last_record_info(&self) -> String {
        self.last_record_info
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn record_items(&self) -> Value {
        let xml = self.last_record_info();
        let items: Vec<Value> = xml
            .split("<Item>")
            .skip(1)
            .map(|chunk| {
                json!({
                    "device_id": tag_value(chunk, "DeviceID").unwrap_or(""),
                    "name": tag_value(chunk, "Name").unwrap_or(""),
                    "file_path": tag_value(chunk, "FilePath").unwrap_or(""),
                    "start": tag_value(chunk, "StartTime").unwrap_or(""),
                    "end": tag_value(chunk, "EndTime").unwrap_or(""),
                })
            })
            .collect();
        json!({"count": items.len(), "items": items})
    }

    /// Remove a registered device (Apifox device management).
    pub fn remove_device(&self, id: &str) -> bool {
        self.devices
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id)
            .is_some()
    }

    /// Update a device contact/expiry (Apifox device management).
    pub fn update_device(&self, id: &str, contact: &str, expires_secs: Option<u64>) -> bool {
        let mut devices = self.devices.write().unwrap_or_else(|e| e.into_inner());
        let Some(device) = devices.get_mut(id) else {
            return false;
        };
        if !contact.is_empty() {
            device.contact = contact.to_string();
        }
        if let Some(secs) = expires_secs {
            device.expires_ms = now_ms() + (secs as i64) * 1000;
        }
        device.last_seen_ms = now_ms();
        true
    }

    pub fn device_count(&self) -> usize {
        self.devices.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn media_stats(&self) -> MediaStats {
        self.media.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn devices_json(&self) -> Value {
        json!({
            "devices": self.devices.read().unwrap_or_else(|e| e.into_inner()).values().map(|d| json!({
                "id": d.id,
                "contact": d.contact,
                "expires_ms": d.expires_ms,
            })).collect::<Vec<_>>()
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackState {
    pub paused: bool,
    pub speed: f32,
    pub range: String,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            paused: false,
            speed: 1.0,
            range: String::new(),
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct MediaStats {
    pub rtp_packets: u64,
    pub ps_packets: u64,
    pub bytes: u64,
}

pub fn expire_devices(state: &GbState) {
    let now = now_ms();
    state
        .devices
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|_, d| d.expires_ms > now);
}

pub async fn expire_loop(state: Arc<GbState>) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        expire_devices(&state);
    }
}
pub async fn run_media(socket: UdpSocket, state: Arc<GbState>) -> Result<()> {
    run_media_until(socket, state, None).await
}

async fn wait_media_stop(stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

async fn run_media_until(
    socket: UdpSocket,
    state: Arc<GbState>,
    stop: Option<Arc<AtomicBool>>,
) -> Result<()> {
    log::info!("GB28181 RTP listening on {}", socket.local_addr()?);
    let mut buf = [0u8; 65536];
    loop {
        let (n, peer) = match &stop {
            Some(stop) => tokio::select! {
                result = socket.recv_from(&mut buf) => result?,
                _ = wait_media_stop(stop.clone()) => return Ok(()),
            },
            None => socket.recv_from(&mut buf).await?,
        };
        let seq = rtp_seq(&buf[..n]);
        let Some(payload) = rtp_payload(&buf[..n]) else {
            continue;
        };
        {
            let mut stats = state.media.write().unwrap_or_else(|e| e.into_inner());
            stats.rtp_packets += 1;
            stats.bytes += payload.len() as u64;
            if payload.windows(4).any(|w| w == [0, 0, 1, 0xba]) {
                stats.ps_packets += 1;
            }
        }
        state.append_download(payload);
        let key = peer.ip().to_string();
        let stream = state.streams.stream("gb", &key);
        let Some(stream) = stream else {
            continue;
        };
        let mut sessions = state.sessions.write().unwrap_or_else(|e| e.into_inner());
        let session = sessions.entry(key).or_default();
        if let Some(seq) = seq {
            let expected = session.last_seq.map(|s| s.wrapping_add(1));
            if session.last_seq.is_none() || expected == Some(seq) {
                session.last_seq = Some(seq);
                process_payload(&stream, session, payload);
                loop {
                    let next = session.last_seq.unwrap_or(seq).wrapping_add(1);
                    let Some(data) = session.pending.remove(&next) else {
                        break;
                    };
                    session.last_seq = Some(next);
                    process_payload(&stream, session, &data);
                }
            } else if session.pending.len() < 64 {
                session.pending.insert(seq, payload.to_vec());
            } else {
                process_payload(&stream, session, payload);
            }
        } else {
            process_payload(&stream, session, payload);
        }
    }
}

fn process_payload(stream: &Arc<dyn m7s_sdk::TagStream>, session: &mut GbSession, payload: &[u8]) {
    session.demux.push(payload);
    while let Some((code, pes, pts, dts)) = session.demux.next_pes() {
        if let Some(pts) = pts {
            session.ts = pts / 90;
            session.audio_ts = pts / 90;
        }
        if (0xc0..=0xcf).contains(&code) {
            if let Some((raw, asc)) = adts_frame(&pes) {
                if session.asc != asc {
                    session.asc = asc.clone();
                    let mut cfg = vec![0xaf, 0];
                    cfg.extend_from_slice(&asc);
                    stream.push_tag(8, session.audio_ts, cfg);
                }
                let mut data = vec![0xaf, 1];
                data.extend_from_slice(&raw);
                stream.push_tag(8, session.audio_ts, data);
                session.audio_ts = session.audio_ts.wrapping_add(23);
            }
            continue;
        }
        if !(0xe0..=0xef).contains(&code) {
            continue;
        }
        let nalus = annexb_nalus(&pes);
        for nalu in &nalus {
            if nalu.is_empty() {
                continue;
            }
            match nalu[0] & 0x1f {
                7 => {
                    session.sps = nalu.to_vec();
                    session.config_sent = false;
                }
                8 => {
                    session.pps = nalu.to_vec();
                    session.config_sent = false;
                }
                _ => {}
            }
        }
        let keyframe = nalus.iter().any(|n| !n.is_empty() && n[0] & 0x1f == 5);
        let cts = pts
            .zip(dts)
            .map(|(p, d)| p.saturating_sub(d) / 90)
            .unwrap_or(0);
        if !session.config_sent && !session.sps.is_empty() && !session.pps.is_empty() {
            let avcc = avc_config(&session.sps, &session.pps);
            let mut d = vec![0x17, 0, 0, 0, 0];
            d.extend_from_slice(&avcc);
            stream.push_tag(9, session.ts, d);
            session.config_sent = true;
        }
        // One FLV video tag per access unit: all slice NALUs of the frame
        // must stay together (a frame can contain several AVCC NALUs; splitting
        // them into separate tags makes H.264 decoders treat each slice as an
        // incomplete access unit and report P-frame concealment errors).
        let mut data = vec![if keyframe { 0x17 } else { 0x27 }, 1, 0, 0, 0];
        data[2..5].copy_from_slice(&cts.to_be_bytes()[1..]);
        for nalu in nalus {
            if nalu.is_empty() || matches!(nalu[0] & 0x1f, 7 | 8) {
                continue;
            }
            data.extend_from_slice(&(nalu.len() as u32).to_be_bytes());
            data.extend_from_slice(nalu);
        }
        if data.len() > 5 {
            stream.push_tag(9, session.ts, data);
        }
        session.ts = session.ts.wrapping_add(40);
    }
}
pub(crate) fn adts_frame(data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if data.len() < 7 || data[0] != 0xff || data[1] & 0xf0 != 0xf0 {
        return None;
    }
    let profile = (data[2] >> 6) & 0x03;
    let freq = (data[2] >> 2) & 0x0f;
    let channels = ((data[2] & 0x01) << 2) | (data[3] >> 6);
    let len =
        (((data[3] & 0x03) as usize) << 11) | ((data[4] as usize) << 3) | ((data[5] as usize) >> 5);
    if len < 7 || len > data.len() {
        return None;
    }
    let asc = vec![
        ((profile + 1) << 3) | (freq >> 1),
        ((freq & 1) << 7) | (channels << 3),
    ];
    Some((data[7..len].to_vec(), asc))
}

/// Wrap a raw AAC frame in an ADTS header decoded from AudioSpecificConfig.
pub fn adts_pack(asc: &[u8], frame: &[u8]) -> Vec<u8> {
    let object_type = asc.first().map(|b| (b >> 3) & 0x1f).unwrap_or(2).max(1);
    let profile = (object_type - 1).min(3);
    let freq = asc
        .first()
        .map(|b| ((b & 0x07) << 1) | (asc.get(1).copied().unwrap_or(0) >> 7))
        .unwrap_or(4);
    let channel = asc.get(1).map(|b| (b >> 3) & 0x0f).unwrap_or(2).max(1);
    let len = frame.len() + 7;
    let mut out = Vec::with_capacity(len);
    out.push(0xff);
    out.push(0xf1);
    out.push((profile << 6) | (freq << 2) | (channel >> 2));
    out.push(((channel & 3) << 6) | ((len >> 11) as u8 & 0x03));
    out.push((len >> 3) as u8);
    out.push((((len & 0x07) as u8) << 5) | 0x1f);
    out.push(0xfc);
    out.extend_from_slice(frame);
    out
}
fn avc_config(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let mut out = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    out.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    out.extend_from_slice(sps);
    out.push(1);
    out.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    out.extend_from_slice(pps);
    out
}
pub(crate) fn annexb_nalus(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i..i + 3] == [0, 0, 1] {
            let start = i + 3;
            // Find the next start code. For a 4-byte code (00 00 00 01) the
            // search finds 00 00 01 one byte in, so the preceding 0 belongs to
            // the start code, not to the current NALU: trim trailing zeros.
            let mut next = data.len();
            let mut j = start;
            while j + 3 <= data.len() {
                if data[j..j + 3] == [0, 0, 1] {
                    next = j;
                    break;
                }
                j += 1;
            }
            let mut end = next;
            while end > start && data[end - 1] == 0 {
                end -= 1;
            }
            if end > start {
                out.push(&data[start..end]);
            }
            i = next;
        } else {
            i += 1;
        }
    }
    out
}
fn rtp_seq(packet: &[u8]) -> Option<u16> {
    (packet.len() >= 4).then(|| u16::from_be_bytes([packet[2], packet[3]]))
}
fn rtp_payload(packet: &[u8]) -> Option<&[u8]> {
    if packet.len() < 12 || (packet[0] >> 6) != 2 {
        return None;
    }
    let csrc = (packet[0] & 0x0f) as usize;
    let mut offset = 12 + csrc * 4;
    if packet[0] & 0x10 != 0 {
        if packet.len() < offset + 4 {
            return None;
        }
        let ext_len = u16::from_be_bytes([packet[offset + 2], packet[offset + 3]]) as usize;
        offset += 4 + ext_len * 4;
    }
    (offset <= packet.len()).then_some(&packet[offset..])
}

#[derive(Default)]
pub struct PsDemuxer {
    buffer: Vec<u8>,
}

impl PsDemuxer {
    pub fn push(&mut self, data: &[u8]) {
        self.buffer.extend_from_slice(data);
    }

    #[allow(clippy::type_complexity)]
    pub fn next_pes(&mut self) -> Option<(u8, Vec<u8>, Option<u32>, Option<u32>)> {
        loop {
            let Some(start) = self.buffer.windows(3).position(|w| w == [0, 0, 1]) else {
                if self.buffer.len() > 2 {
                    let keep = self.buffer.len() - 2;
                    self.buffer.drain(..keep);
                }
                return None;
            };
            if start > 0 {
                self.buffer.drain(..start);
            }
            if self.buffer.len() < 6 {
                return None;
            }
            let code = self.buffer[3];
            if code == 0xba {
                if self.buffer.len() < 5 {
                    return None;
                }
                let mpeg2 = self.buffer[4] & 0xc0 == 0x40;
                let header = if mpeg2 {
                    if self.buffer.len() < 14 {
                        return None;
                    }
                    14 + (self.buffer[13] & 0x07) as usize
                } else {
                    12
                };
                if self.buffer.len() < header {
                    return None;
                }
                self.buffer.drain(..header);
                continue;
            }
            if code == 0xb9 {
                self.buffer.drain(..4);
                continue;
            }
            if code == 0xbb || code == 0xbc {
                let len = u16::from_be_bytes([self.buffer[4], self.buffer[5]]) as usize;
                let total = 6 + len;
                if self.buffer.len() < total {
                    return None;
                }
                self.buffer.drain(..total);
                continue;
            }
            if !(0xc0..=0xef).contains(&code) {
                self.buffer.drain(..3);
                continue;
            }
            let len = u16::from_be_bytes([self.buffer[4], self.buffer[5]]) as usize;
            let total = if len == 0 { self.buffer.len() } else { 6 + len };
            if self.buffer.len() < total {
                return None;
            }
            let has_pts = total >= 9 && self.buffer[6] & 0xc0 == 0x80;
            let payload_start = if has_pts {
                9 + self.buffer[8] as usize
            } else {
                6
            };
            if payload_start >= total {
                self.buffer.drain(..total);
                continue;
            }
            let payload = self.buffer[payload_start..total].to_vec();
            // PES PTS/DTS (90 kHz) in the optional header; `process_payload`
            // and `ps_flv` convert to milliseconds.
            let pts = (has_pts && total >= 14)
                .then(|| parse_pes_ts(&self.buffer[9..14]))
                .flatten();
            let dts = (has_pts && self.buffer[7] & 0xc0 == 0xc0 && total >= 19)
                .then(|| parse_pes_ts(&self.buffer[14..19]))
                .flatten();
            self.buffer.drain(..total);
            return Some((code, payload, pts, dts));
        }
    }
}

/// Parse the 5-byte PES timestamp field into 90 kHz ticks.
fn parse_pes_ts(b: &[u8]) -> Option<u32> {
    if b.len() < 5 {
        return None;
    }
    Some(
        (((b[0] >> 1) & 0x07) as u32) << 30
            | (b[1] as u32) << 22
            | ((b[2] >> 1) as u32) << 15
            | (b[3] as u32) << 7
            | ((b[4] >> 1) as u32),
    )
}

/// Standalone RTP/PS → FLV receiver for the `/rtp/receive/ps` API.
///
/// Reuses the same sequence reordering and PS demux path as GB28181 media
/// receive; the caller only supplies stream and RTP packet bytes.
#[derive(Default)]
pub struct PsReceiver {
    session: GbSession,
    packets: u64,
}

impl PsReceiver {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one RTP packet (12-byte fixed header, optional CSRC/extension).
    pub fn push_rtp_packet(&mut self, stream: &Arc<dyn m7s_sdk::TagStream>, packet: &[u8]) {
        self.packets += 1;
        let seq = rtp_seq(packet);
        let Some(payload) = rtp_payload(packet) else {
            return;
        };
        if let Some(seq) = seq {
            let expected = self.session.last_seq.map(|s| s.wrapping_add(1));
            if self.session.last_seq.is_none() || expected == Some(seq) {
                self.session.last_seq = Some(seq);
                process_payload(stream, &mut self.session, payload);
                loop {
                    let next = self.session.last_seq.unwrap_or(seq).wrapping_add(1);
                    let Some(data) = self.session.pending.remove(&next) else {
                        break;
                    };
                    self.session.last_seq = Some(next);
                    process_payload(stream, &mut self.session, &data);
                }
            } else if self.session.pending.len() < 64 {
                self.session.pending.insert(seq, payload.to_vec());
            } else {
                process_payload(stream, &mut self.session, payload);
            }
        } else {
            process_payload(stream, &mut self.session, payload);
        }
    }

    /// Feed raw PS bytes that were not packetized in RTP.
    pub fn push_payload(&mut self, stream: &Arc<dyn m7s_sdk::TagStream>, payload: &[u8]) {
        process_payload(stream, &mut self.session, payload);
    }

    pub fn rtp_packets(&self) -> u64 {
        self.packets
    }
}

pub async fn run(socket: UdpSocket, state: Arc<GbState>) -> Result<()> {
    log::info!("GB28181 SIP listening on {}", socket.local_addr()?);
    let mut buf = [0u8; 8192];
    loop {
        let (n, peer) = socket.recv_from(&mut buf).await?;
        let text = String::from_utf8_lossy(&buf[..n]);
        for response in handle(&text, &state) {
            let _ = socket.send_to(response.as_bytes(), peer).await;
        }
    }
}

/// SIP over TCP (inbound REGISTER/MESSAGE); server-initiated requests still use
/// the device contact transport.
pub async fn run_tcp(listener: TcpListener, state: Arc<GbState>) -> Result<()> {
    log::info!("GB28181 SIP/TCP listening on {}", listener.local_addr()?);
    loop {
        let (stream, peer) = listener.accept().await?;
        log::info!("GB28181 SIP/TCP connection from {peer}");
        let state = state.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_stream(stream, state).await {
                log::warn!("GB28181 SIP/TCP {peer}: {e:#}");
            }
        });
    }
}

fn next_sip_message(data: &[u8]) -> Option<(String, usize)> {
    let text = String::from_utf8_lossy(data);
    let head_end = text.find("\r\n\r\n")? + 4;
    let head = &text[..head_end];
    let content_len = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-length") {
                v.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    let total = head_end + content_len;
    if data.len() < total {
        return None;
    }
    Some((text[..total].to_string(), total))
}

pub async fn handle_stream<S>(mut stream: S, state: Arc<GbState>) -> Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        while let Some((message, used)) = next_sip_message(&buf) {
            for response in handle(&message, &state) {
                stream.write_all(response.as_bytes()).await?;
            }
            buf.drain(..used);
        }
    }
}

fn handle(text: &str, state: &Arc<GbState>) -> Vec<String> {
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text, ""));
    let mut lines = head.lines();
    let Some(line) = lines.next() else {
        return Vec::new();
    };
    let method = line.split_whitespace().next().unwrap_or("");
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let from = headers.get("from").cloned().unwrap_or_default();
    let to = headers.get("to").cloned().unwrap_or_default();
    let via = headers.get("via").cloned().unwrap_or_default();
    let call_id = headers.get("call-id").cloned().unwrap_or_default();
    let cseq = headers.get("cseq").cloned().unwrap_or_default();
    let contact = headers.get("contact").cloned().unwrap_or_default();
    let expires = headers
        .get("expires")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(3600);
    let id = uri_user(&from).unwrap_or_else(|| "unknown".to_string());
    match method {
        "REGISTER" => {
            let nonce = state.fresh_nonce();
            if !state.password.is_empty()
                && !authorized(&headers, &state.domain, &state.password, &state.nonces)
            {
                return vec![challenge(
                    &state.domain,
                    &via,
                    &from,
                    &to,
                    &call_id,
                    &cseq,
                    &nonce,
                )];
            }
            if expires == 0 {
                state
                    .devices
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                return vec![response(
                    &state.domain,
                    &via,
                    &from,
                    &to,
                    &call_id,
                    &cseq,
                    None,
                    0,
                )];
            }
            state
                .devices
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .insert(
                    id.clone(),
                    Device {
                        id: id.clone(),
                        contact: contact.clone(),
                        expires_ms: now_ms() + expires * 1000,
                        last_seen_ms: now_ms(),
                    },
                );
            vec![response(
                &state.domain,
                &via,
                &from,
                &to,
                &call_id,
                &cseq,
                Some(&contact),
                expires,
            )]
        }
        "INVITE" => {
            let mode = if body.contains("s=Playback") || body.contains("S=Playback") {
                "Playback"
            } else {
                "Live"
            };
            *state.last_invite.write().unwrap_or_else(|e| e.into_inner()) = mode.to_string();
            if mode == "Playback" {
                if let Some(addr) = sdp_target(body) {
                    *state
                        .playback_target
                        .write()
                        .unwrap_or_else(|e| e.into_inner()) = Some(addr);
                    if let Ok(path) = std::env::var("M7S_GB_PLAYBACK_FILE") {
                        tokio::spawn(async move {
                            let Ok(sock) = tokio::net::UdpSocket::bind("0.0.0.0:0").await else {
                                return;
                            };
                            let start = std::env::var("M7S_GB_PLAYBACK_START_MS")
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(0);
                            let speed = std::env::var("M7S_GB_PLAYBACK_SPEED")
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(1.0);
                            let _ = crate::ps::play_flv_file_range(
                                std::path::Path::new(&path),
                                &sock,
                                addr,
                                start,
                                speed,
                            )
                            .await;
                        });
                    }
                }
            }
            let cascade = sdp_y(body).filter(|v| v.contains('/')).map(str::to_string);
            if let (Some(path), Some(target)) = (cascade.clone(), sdp_target(body)) {
                if let Some((app, name)) = path.split_once('/') {
                    let state_fwd = Arc::clone(state);
                    let app = app.to_string();
                    let name = name.to_string();
                    tokio::spawn(async move {
                        if let Err(e) = state_fwd.forward_stream(&app, &name, target).await {
                            log::warn!("GB28181 cascade forward {app}/{name}: {e:#}");
                        }
                    });
                }
            }
            vec![invite_response(
                &state.domain,
                &via,
                &from,
                &to,
                &call_id,
                &cseq,
                state.media_port,
                cascade.is_some(),
            )]
        }
        "ACK" => vec![response(
            &state.domain,
            &via,
            &from,
            &to,
            &call_id,
            &cseq,
            None,
            0,
        )],
        "BYE" => {
            state
                .sessions
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            vec![response(
                &state.domain,
                &via,
                &from,
                &to,
                &call_id,
                &cseq,
                None,
                0,
            )]
        }
        "MESSAGE" => {
            if let Some(d) = state
                .devices
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .get_mut(&id)
            {
                d.last_seen_ms = now_ms();
            }
            let mut out = vec![response(
                &state.domain,
                &via,
                &from,
                &to,
                &call_id,
                &cseq,
                None,
                0,
            )];
            if body.contains("<CmdType>DeviceControl</CmdType>") {
                if let Some(cmd) = tag_value(body, "PTZCmd") {
                    *state.ptz.write().unwrap_or_else(|e| e.into_inner()) = Some(cmd.to_string());
                }
            }
            if body.contains("<CmdType>PlaybackControl</CmdType>") {
                let mut playback = state.playback.write().unwrap_or_else(|e| e.into_inner());
                if let Some(pause) = tag_value(body, "PAUSE") {
                    playback.paused = pause.eq_ignore_ascii_case("PAUSE");
                }
                if let Some(speed) = tag_value(body, "Speed").and_then(|v| v.parse::<f32>().ok()) {
                    playback.speed = speed;
                }
                if let Some(range) = tag_value(body, "Range") {
                    playback.range = range.to_string();
                }
            }
            if body.contains("<CmdType>Catalog</CmdType>") {
                if body.contains("<DeviceList") || body.contains("<Response>") {
                    *state
                        .last_catalog
                        .write()
                        .unwrap_or_else(|e| e.into_inner()) = body.to_string();
                } else {
                    let xml = catalog_xml(state, body);
                    out[0] = response_with_body(
                        &state.domain,
                        &via,
                        &from,
                        &to,
                        &call_id,
                        &cseq,
                        "Application/MANSCDP+xml",
                        &xml,
                    );
                    out.push(catalog_message(state, &from, &to, body));
                }
            }
            if body.contains("<CmdType>RecordInfo</CmdType>") {
                if body.contains("<RecordList") || body.contains("<Response>") {
                    *state
                        .last_record_info
                        .write()
                        .unwrap_or_else(|e| e.into_inner()) = body.to_string();
                } else {
                    out.push(record_message(state, &from, body));
                }
            }
            out
        }
        _ => Vec::new(),
    }
}
#[allow(clippy::too_many_arguments)]
fn sdp_target(body: &str) -> Option<std::net::SocketAddr> {
    let ip = body
        .lines()
        .find_map(|l| l.trim().strip_prefix("c=IN IP4 "))?;
    let port: u16 = body
        .lines()
        .find_map(|l| l.trim().strip_prefix("m=video "))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    format!("{ip}:{port}").parse().ok()
}

fn sdp_y(body: &str) -> Option<&str> {
    body.lines()
        .find_map(|l| l.trim().strip_prefix("y="))
        .map(str::trim)
}

/// Parse an AVCDecoderConfigurationRecord into SPS/PPS (Annex-B-less).
pub fn parse_avc_config(cfg: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if cfg.len() < 9 {
        return None;
    }
    let mut pos = 6;
    let num_sps = (cfg[5] & 0x1f) as usize;
    let mut sps = Vec::new();
    for _ in 0..num_sps {
        let len = u16::from_be_bytes([*cfg.get(pos)?, *cfg.get(pos + 1)?]) as usize;
        pos += 2;
        sps = cfg.get(pos..pos + len)?.to_vec();
        pos += len;
    }
    if pos >= cfg.len() {
        return None;
    }
    let num_pps = cfg[pos] as usize;
    pos += 1;
    let mut pps = Vec::new();
    for _ in 0..num_pps {
        let len = u16::from_be_bytes([*cfg.get(pos)?, *cfg.get(pos + 1)?]) as usize;
        pos += 2;
        pps = cfg.get(pos..pos + len)?.to_vec();
        pos += len;
    }
    if sps.is_empty() || pps.is_empty() {
        None
    } else {
        Some((sps, pps))
    }
}

/// Convert 4-byte-length-prefixed AVCC NALUs to Annex-B, prepending SPS/PPS
/// before keyframes for GB28181 PS/RTP egress.
pub fn avcc_to_annexb(payload: &[u8], keyframe: bool, sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + sps.len() + pps.len() + 16);
    if keyframe && !sps.is_empty() && !pps.is_empty() {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(sps);
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(pps);
    }
    let mut pos = 0usize;
    while pos + 4 <= payload.len() {
        let len = u32::from_be_bytes([
            payload[pos],
            payload[pos + 1],
            payload[pos + 2],
            payload[pos + 3],
        ]) as usize;
        pos += 4;
        if len == 0 || pos + len > payload.len() {
            break;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&payload[pos..pos + len]);
        pos += len;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn invite_response(
    domain: &str,
    via: &str,
    from: &str,
    to: &str,
    call_id: &str,
    cseq: &str,
    port: u16,
    sendonly: bool,
) -> String {
    let to = if to.contains(";tag=") {
        to.to_string()
    } else {
        format!("{to};tag=m7s")
    };
    let direction = if sendonly { "sendonly" } else { "recvonly" };
    let media_port = if sendonly { 0 } else { port };
    let sdp = format!(
        "v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\ns=m7s-rs\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\nm=video {media_port} RTP/AVP 96\r\na=rtpmap:96 PS/90000\r\na={direction}\r\ny=0100000001\r\n"
    );
    format!(
        "SIP/2.0 200 OK\r\nVia: {via}\r\nFrom: {from}\r\nTo: {to}\r\nCall-ID: {call_id}\r\nCSeq: {cseq}\r\nContact: <sip:server@{domain}>\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\n\r\n{sdp}",
        sdp.len()
    )
}
fn catalog_message(state: &GbState, from: &str, _to: &str, body: &str) -> String {
    let sn = tag_value(body, "SN").unwrap_or("1");
    let target = tag_value(body, "DeviceID")
        .map(str::to_string)
        .or_else(|| uri_user(from))
        .unwrap_or_default();
    let devices = state.devices.read().unwrap_or_else(|e| e.into_inner());
    let items: String = devices
        .values()
        .map(|d| {
            format!(
                "<Item><DeviceID>{}</DeviceID><Name>{}</Name><Status>ON</Status></Item>",
                d.id, d.id
            )
        })
        .collect();
    let xml = format!(
        "<?xml version=\"1.0\"?><Response><CmdType>Catalog</CmdType><SN>{sn}</SN><DeviceID>{target}</DeviceID><SumNum>{}</SumNum><DeviceList Num=\"{}\">{items}</DeviceList></Response>",
        devices.len(),
        devices.len()
    );
    format!(
        "MESSAGE sip:{target}@{} SIP/2.0\r\nVia: SIP/2.0/UDP {}\r\nFrom: <sip:server@{}>;tag=m7s\r\nTo: <sip:{target}@{}>\r\nCall-ID: catalog-{sn}\r\nCSeq: 1 MESSAGE\r\nContent-Type: Application/MANSCDP+xml\r\nContent-Length: {}\r\n\r\n{xml}",
        state.domain,
        state.domain,
        state.domain,
        state.domain,
        xml.len()
    )
}

fn record_message(state: &GbState, from: &str, body: &str) -> String {
    let sn = tag_value(body, "SN").unwrap_or("1");
    let target = tag_value(body, "DeviceID")
        .map(str::to_string)
        .or_else(|| uri_user(from))
        .unwrap_or_default();
    let start = tag_value(body, "StartTime").unwrap_or("");
    let end = tag_value(body, "EndTime").unwrap_or("");
    let mut items = String::new();
    let mut count = 0usize;
    if let Ok(dir) = std::env::var("M7S_GB_RECORD_DIR") {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                    continue;
                };
                if !matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "flv" | "mkv") {
                    continue;
                }
                let time = record_time(name);
                if !start.is_empty() && time.as_str() < start {
                    continue;
                }
                if !end.is_empty() && time.as_str() > end {
                    continue;
                }
                count += 1;
                items.push_str(&format!(
                    "<Item><DeviceID>{target}</DeviceID><Name>{name}</Name><FilePath>{}</FilePath><StartTime>{time}</StartTime><EndTime>{time}</EndTime><Secrecy>0</Secrecy><Type>time</Type></Item>",
                    path.display()
                ));
            }
        }
    }
    let xml = format!(
        "<?xml version=\"1.0\"?><Response><CmdType>RecordInfo</CmdType><SN>{sn}</SN><DeviceID>{target}</DeviceID><SumNum>{count}</SumNum><RecordList Num=\"{count}\">{items}</RecordList></Response>"
    );
    format!(
        "MESSAGE sip:{target}@{} SIP/2.0\r\nVia: SIP/2.0/UDP {}\r\nFrom: <sip:server@{}>;tag=m7s\r\nTo: <sip:{target}@{}>\r\nCall-ID: record-{sn}\r\nCSeq: 1 MESSAGE\r\nContent-Type: Application/MANSCDP+xml\r\nContent-Length: {}\r\n\r\n{xml}",
        state.domain,
        state.domain,
        state.domain,
        state.domain,
        xml.len()
    )
}

fn record_time(name: &str) -> String {
    let digits: String = name.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 14 {
        return format!(
            "{}-{}-{}T{}:{}:{}",
            &digits[0..4],
            &digits[4..6],
            &digits[6..8],
            &digits[8..10],
            &digits[10..12],
            &digits[12..14]
        );
    }
    "1970-01-01T00:00:00".to_string()
}
fn authorized(
    headers: &HashMap<String, String>,
    realm: &str,
    password: &str,
    nonces: &RwLock<HashMap<String, i64>>,
) -> bool {
    let Some(auth) = headers.get("authorization") else {
        return false;
    };
    let Some(username) = digest_param(auth, "username") else {
        return false;
    };
    let Some(uri) = digest_param(auth, "uri") else {
        return false;
    };
    let Some(response) = digest_param(auth, "response") else {
        return false;
    };
    let Some(nonce) = digest_param(auth, "nonce") else {
        return false;
    };
    {
        let values = nonces.read().unwrap_or_else(|e| e.into_inner());
        let Some(expires) = values.get(nonce) else {
            return false;
        };
        if *expires < now_ms() {
            return false;
        }
    }
    let ha1 = md5_hex(&format!("{username}:{realm}:{password}"));
    let ha2 = md5_hex(&format!("REGISTER:{uri}"));
    let expected = match digest_param(auth, "qop") {
        Some(qop) => {
            let nc = digest_param(auth, "nc").unwrap_or("00000001");
            let cnonce = digest_param(auth, "cnonce").unwrap_or("");
            md5_hex(&format!("{ha1}:{nonce}:{nc}:{cnonce}:{qop}:{ha2}"))
        }
        None => md5_hex(&format!("{ha1}:{nonce}:{ha2}")),
    };
    if response.eq_ignore_ascii_case(&expected) {
        nonces
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(nonce);
        true
    } else {
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn challenge(
    realm: &str,
    via: &str,
    from: &str,
    to: &str,
    call_id: &str,
    cseq: &str,
    nonce: &str,
) -> String {
    let to = if to.contains(";tag=") {
        to.to_string()
    } else {
        format!("{to};tag=m7s")
    };
    format!(
        "SIP/2.0 401 Unauthorized\r\nVia: {via}\r\nFrom: {from}\r\nTo: {to}\r\nCall-ID: {call_id}\r\nCSeq: {cseq}\r\nWWW-Authenticate: Digest realm=\"{realm}\", nonce=\"{nonce}\", qop=\"auth\", algorithm=MD5\r\nContent-Length: 0\r\n\r\n"
    )
}

#[allow(clippy::too_many_arguments)]
fn response(
    domain: &str,
    via: &str,
    from: &str,
    to: &str,
    call_id: &str,
    cseq: &str,
    contact: Option<&str>,
    expires: i64,
) -> String {
    let to = if to.contains(";tag=") {
        to.to_string()
    } else {
        format!("{to};tag=m7s")
    };
    let mut out = format!(
        "SIP/2.0 200 OK\r\nVia: {via}\r\nFrom: {from}\r\nTo: {to}\r\nCall-ID: {call_id}\r\nCSeq: {cseq}\r\n"
    );
    if let Some(contact) = contact {
        out.push_str(&format!("Contact: {contact}\r\nExpires: {expires}\r\n"));
    }
    out.push_str(&format!(
        "Server: m7s-rs/{domain}\r\nContent-Length: 0\r\n\r\n"
    ));
    out
}

#[allow(clippy::too_many_arguments)]
fn response_with_body(
    domain: &str,
    via: &str,
    from: &str,
    to: &str,
    call_id: &str,
    cseq: &str,
    content_type: &str,
    body: &str,
) -> String {
    let to = if to.contains(";tag=") {
        to.to_string()
    } else {
        format!("{to};tag=m7s")
    };
    format!(
        "SIP/2.0 200 OK\r\nVia: {via}\r\nFrom: {from}\r\nTo: {to}\r\nCall-ID: {call_id}\r\nCSeq: {cseq}\r\nServer: m7s-rs/{domain}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn catalog_xml(state: &GbState, body: &str) -> String {
    let sn = tag_value(body, "SN").unwrap_or("1");
    let target = tag_value(body, "DeviceID")
        .map(str::to_string)
        .or_else(|| uri_user(body))
        .unwrap_or_default();
    let mut items = String::new();
    let mut count = 0usize;
    {
        let devices = state.devices.read().unwrap_or_else(|e| e.into_inner());
        for d in devices.values() {
            items.push_str(&format!(
                "<Item><DeviceID>{}</DeviceID><Name>{}</Name><Status>ON</Status></Item>",
                d.id, d.id
            ));
            count += 1;
        }
    }
    for stream in state.streams.list() {
        items.push_str(&format!(
            "<Item><DeviceID>stream:{}</DeviceID><Name>{}</Name><Status>ON</Status><Parental>0</Parental></Item>",
            stream.key, stream.key
        ));
        count += 1;
    }
    format!(
        "<?xml version=\"1.0\"?><Response><CmdType>Catalog</CmdType><SN>{sn}</SN><DeviceID>{target}</DeviceID><SumNum>{count}</SumNum><DeviceList Num=\"{count}\">{items}</DeviceList></Response>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{Duration, timeout};
    struct Null;
    impl StreamApi for Null {
        fn stream(&self, _app: &str, _name: &str) -> Option<Arc<dyn m7s_sdk::TagStream>> {
            None
        }
        fn get(&self, _app: &str, _name: &str) -> Option<Arc<dyn m7s_sdk::TagStream>> {
            None
        }
        fn list(&self) -> Vec<m7s_sdk::StreamInfo> {
            Vec::new()
        }
        fn count(&self) -> usize {
            0
        }
    }
    fn null_streams() -> Arc<dyn StreamApi> {
        Arc::new(Null)
    }

    #[test]
    fn md5_vectors() {
        assert_eq!(md5_hex(""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
    }

    #[test]
    fn avc_helpers_convert_annexb() {
        let sps = [0x67, 0x42, 0x00, 0x1e];
        let pps = [0x68, 0xce, 0x3c, 0x80];
        let mut cfg = vec![1, 0x42, 0, 0x1e, 0xff, 0xe1];
        cfg.extend_from_slice(&(sps.len() as u16).to_be_bytes());
        cfg.extend_from_slice(&sps);
        cfg.push(1);
        cfg.extend_from_slice(&(pps.len() as u16).to_be_bytes());
        cfg.extend_from_slice(&pps);
        let (s, p) = parse_avc_config(&cfg).unwrap();
        assert_eq!(s, sps);
        assert_eq!(p, pps);
        let mut payload = Vec::new();
        payload.extend_from_slice(&5u32.to_be_bytes());
        payload.extend_from_slice(&[0x65, 1, 2, 3, 4]);
        let out = avcc_to_annexb(&payload, true, &sps, &pps);
        assert!(out.starts_with(&[0, 0, 0, 1, 0x67]));
        assert!(out.ends_with(&[0, 0, 0, 1, 0x65, 1, 2, 3, 4]));
    }

    #[test]
    fn download_sink_writes_raw_ps() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let path = std::env::temp_dir().join(format!("gbdl_test_{}.ps", now_ms()));
        let file = std::fs::File::create(&path).unwrap();
        *state.download.write().unwrap() = Some(DownloadSink {
            id: "dl1".to_string(),
            path: path.clone(),
            file: Some(file),
            bytes: 0,
            started_ms: now_ms(),
        });
        assert!(state.append_download(&[0, 0, 1, 0xba, 1, 2, 3]));
        let stopped = state.stop_download("dl1").unwrap();
        assert_eq!(stopped["bytes"], 7);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 7);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn parses_user() {
        assert_eq!(
            uri_user("<sip:34020000001320000001@3402000000>"),
            Some("34020000001320000001".to_string())
        );
    }

    #[test]
    fn ptz_retries_with_digest() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let state = GbState::new("3402000000", "", 30000, null_streams());
            tokio::spawn(run(listener, state.clone()));
            let device = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let device_addr = device.local_addr().unwrap();
            let request = format!("REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@{device_addr}>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n");
            device.send_to(request.as_bytes(), addr).await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = timeout(Duration::from_secs(2), device.recv_from(&mut buf)).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(state.device_count(), 1);
            let send = tokio::spawn({
                let state = state.clone();
                async move { state.send_ptz("34020000001320000001", "A50F0101").await }
            });
            let (n, peer) = timeout(Duration::from_secs(2), device.recv_from(&mut buf)).await.unwrap().unwrap();
            let _first = String::from_utf8_lossy(&buf[..n]).to_string();
            let challenge = "SIP/2.0 401 Unauthorized\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:3402000000@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 MESSAGE\r\nWWW-Authenticate: Digest realm=\"3402000000\", nonce=\"abc123\", qop=\"auth\", algorithm=MD5\r\nContent-Length: 0\r\n\r\n";
            device.send_to(challenge.as_bytes(), peer).await.unwrap();
            let (n, _) = timeout(Duration::from_secs(3), device.recv_from(&mut buf)).await.unwrap().unwrap();
            let second = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(second.contains("Authorization: Digest"), "{second}");
            assert!(second.contains("response="));
            let _ = send.await;
        });
    }

    #[test]
    fn registers_device() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let state = GbState::new("3402000000", "", 30000, null_streams());
            tokio::spawn(run(listener, state.clone()));
            let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let request = "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@127.0.0.1>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n";
            client.send_to(request.as_bytes(), addr).await.unwrap();
            let mut buf = [0u8; 2048];
            let (n, _) = timeout(Duration::from_secs(2), client.recv_from(&mut buf))
                .await
                .unwrap()
                .unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).starts_with("SIP/2.0 200 OK"));
            assert_eq!(state.device_count(), 1);
        });
    }
    #[test]
    fn register_without_digest_is_401() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let state = GbState::new("3402000000", "12345", 30000, null_streams());
            tokio::spawn(run(listener, state.clone()));
            let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let request = "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@127.0.0.1>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n";
            client.send_to(request.as_bytes(), addr).await.unwrap();
            let mut buf = [0u8; 2048];
            let (n, _) = timeout(Duration::from_secs(2), client.recv_from(&mut buf)).await.unwrap().unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).starts_with("SIP/2.0 401 Unauthorized"));
            assert_eq!(state.device_count(), 0);
        });
    }
    #[test]
    fn catalog_lists_registered_device() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let register = "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@127.0.0.1>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(handle(register, &state).len(), 1);
        let query = "MESSAGE sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:3402000000@3402000000>\r\nCall-ID: 2\r\nCSeq: 1 MESSAGE\r\nContent-Type: Application/MANSCDP+xml\r\nContent-Length: 74\r\n\r\n<Query><CmdType>Catalog</CmdType><SN>1</SN><DeviceID>34020000001320000001</DeviceID></Query>";
        let responses = handle(query, &state);
        assert_eq!(responses.len(), 2);
        assert!(responses[1].contains("<CmdType>Catalog</CmdType>"));
        assert!(responses[1].contains("34020000001320000001"));
    }
    #[test]
    fn catalog_response_is_stored() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let register = "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@127.0.0.1>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n";
        let _ = handle(register, &state);
        let response = "MESSAGE sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:3402000000@3402000000>\r\nCall-ID: 3\r\nCSeq: 1 MESSAGE\r\nContent-Type: Application/MANSCDP+xml\r\nContent-Length: 120\r\n\r\n<Response><CmdType>Catalog</CmdType><SN>1</SN><DeviceID>34020000001320000001</DeviceID><DeviceList Num=\"1\"><Item><DeviceID>34020000001320000001</DeviceID><Name>cam</Name></Item></DeviceList></Response>";
        let _ = handle(response, &state);
        assert!(state.last_catalog().contains("<DeviceList"));
        assert!(state.last_catalog().contains("cam"));
        let channels = state.catalog_channels();
        assert_eq!(channels["count"], 1);
        assert_eq!(channels["channels"][0]["name"], "cam");
    }

    #[test]
    fn record_info_response_is_stored() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let register = "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@127.0.0.1>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n";
        let _ = handle(register, &state);
        let response = "MESSAGE sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:3402000000@3402000000>\r\nCall-ID: 4\r\nCSeq: 1 MESSAGE\r\nContent-Type: Application/MANSCDP+xml\r\nContent-Length: 160\r\n\r\n<Response><CmdType>RecordInfo</CmdType><SN>1</SN><DeviceID>34020000001320000001</DeviceID><RecordList Num=\"1\"><Item><DeviceID>34020000001320000001</DeviceID><Name>rec</Name><FilePath>ftp://x/a.mp4</FilePath><StartTime>2026-01-01T00:00:00</StartTime><EndTime>2026-01-01T00:01:00</EndTime></Item></RecordList></Response>";
        let _ = handle(response, &state);
        let items = state.record_items();
        assert_eq!(items["count"], 1);
        assert_eq!(items["items"][0]["name"], "rec");
    }

    #[test]
    fn invite_playback_records_mode() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let request = "INVITE sip:34020000001320000001@3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:3402000000@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 9\r\nCSeq: 1 INVITE\r\nContent-Type: application/sdp\r\nContent-Length: 0\r\n\r\nv=0\r\ns=Playback\r\nt=0 0\r\n";
        let responses = handle(request, &state);
        assert!(responses[0].starts_with("SIP/2.0 200 OK"));
        assert_eq!(state.last_invite(), "Playback");
    }

    #[test]
    fn invite_playback_records_target() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let request = "INVITE sip:34020000001320000001@3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:3402000000@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 10\r\nCSeq: 1 INVITE\r\nContent-Type: application/sdp\r\nContent-Length: 0\r\n\r\nv=0\r\ns=Playback\r\nc=IN IP4 127.0.0.1\r\nm=video 40000 RTP/AVP 96\r\n";
        let _ = handle(request, &state);
        assert_eq!(
            state.playback_target(),
            Some("127.0.0.1:40000".parse().unwrap())
        );
    }

    #[test]
    fn ptz_control_records_command() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let msg = "MESSAGE sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:3402000000@3402000000>\r\nCall-ID: 3\r\nCSeq: 1 MESSAGE\r\nContent-Type: Application/MANSCDP+xml\r\nContent-Length: 0\r\n\r\n<Control><CmdType>DeviceControl</CmdType><SN>1</SN><DeviceID>34020000001320000001</DeviceID><PTZCmd>ABCD1234</PTZCmd></Control>";
        let responses = handle(msg, &state);
        assert_eq!(responses.len(), 1);
        assert!(responses[0].starts_with("SIP/2.0 200 OK"));
        assert_eq!(state.last_ptz().as_deref(), Some("ABCD1234"));
    }

    #[test]
    fn playback_control_updates_state() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let msg = "MESSAGE sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:3402000000@3402000000>\r\nCall-ID: pc\r\nCSeq: 1 MESSAGE\r\nContent-Type: Application/MANSCDP+xml\r\nContent-Length: 0\r\n\r\n<Control><CmdType>PlaybackControl</CmdType><SN>1</SN><DeviceID>34020000001320000001</DeviceID><PAUSE>PAUSE</PAUSE><Speed>2.0</Speed><Range>2026-11-21T10:00:00Z/2026-11-21T10:05:00Z</Range></Control>";
        let responses = handle(msg, &state);
        assert!(responses[0].starts_with("SIP/2.0 200 OK"));
        let playback = state.playback();
        assert!(playback.paused);
        assert_eq!(playback.speed, 2.0);
        assert_eq!(playback.range, "2026-11-21T10:00:00Z/2026-11-21T10:05:00Z");
    }

    #[test]
    fn record_info_returns_empty_list() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let msg = "MESSAGE sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:3402000000@3402000000>\r\nCall-ID: ri\r\nCSeq: 1 MESSAGE\r\nContent-Type: Application/MANSCDP+xml\r\nContent-Length: 0\r\n\r\n<Query><CmdType>RecordInfo</CmdType><SN>7</SN><DeviceID>34020000001320000001</DeviceID></Query>";
        let responses = handle(msg, &state);
        assert_eq!(responses.len(), 2);
        assert!(responses[1].contains("<CmdType>RecordInfo</CmdType>"));
        assert!(responses[1].contains("<RecordList Num=\"0\">"));
    }

    #[test]
    fn register_with_qop_digest() {
        let state = GbState::new("3402000000", "12345", 30000, null_streams());
        let nonce = "abc123";
        state
            .nonces
            .write()
            .unwrap()
            .insert(nonce.to_string(), now_ms() + 60_000);
        let user = "34020000001320000001";
        let uri = "sip:3402000000";
        let nc = "00000001";
        let cnonce = "clientnonce";
        let ha1 = md5_hex(&format!("{user}:3402000000:12345"));
        let ha2 = md5_hex(&format!("REGISTER:{uri}"));
        let resp = md5_hex(&format!("{ha1}:{nonce}:{nc}:{cnonce}:auth:{ha2}"));
        let request = format!(
            "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:{user}@3402000000>;tag=x\r\nTo: <sip:{user}@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:{user}@127.0.0.1>\r\nAuthorization: Digest username=\"{user}\", realm=\"3402000000\", nonce=\"{nonce}\", uri=\"{uri}\", response=\"{resp}\", qop=auth, nc={nc}, cnonce=\"{cnonce}\"\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n"
        );
        let responses = handle(&request, &state);
        assert!(responses[0].starts_with("SIP/2.0 200 OK"));
        assert_eq!(state.device_count(), 1);
    }
    #[test]
    fn invite_returns_sdp() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let request = "INVITE sip:34020000001320000001@3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:3402000000@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 3\r\nCSeq: 1 INVITE\r\nContent-Type: application/sdp\r\nContent-Length: 0\r\n\r\n";
        let responses = handle(request, &state);
        assert!(responses[0].starts_with("SIP/2.0 200 OK"));
        assert!(responses[0].contains("m=video 30000 RTP/AVP 96"));
        assert!(responses[0].contains("PS/90000"));
    }
    #[test]
    fn parses_rtp_ps_payload() {
        let mut packet = vec![0x80, 96, 0, 1, 0, 0, 0, 1, 0x12, 0x34, 0x56, 0x78];
        packet.extend_from_slice(&[0, 0, 1, 0xba, 1, 2, 3]);
        let payload = rtp_payload(&packet).unwrap();
        assert!(payload.windows(4).any(|w| w == [0, 0, 1, 0xba]));
    }
    #[test]
    fn demuxes_ps_video_pes() {
        let mut ps = PsDemuxer::default();
        ps.push(&[0, 0, 1, 0xba, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        ps.push(&[0, 0, 1, 0xe0, 0, 7, 0x80, 0, 0, 0x65, 1, 2, 3]);
        let (code, payload, _, _) = ps.next_pes().unwrap();
        assert_eq!(code, 0xe0);
        assert_eq!(payload, vec![0x65, 1, 2, 3]);
    }
    #[test]
    fn parses_adts() {
        let data = [0xff, 0xf1, 0x50, 0x80, 0x01, 0x20, 0xfc, 0x11, 0x22];
        let (raw, asc) = adts_frame(&data).unwrap();
        assert_eq!(raw.len(), 2);
        assert_eq!(asc[1] >> 3, 2);
    }
    #[test]
    fn unregister_expires_zero() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let base = "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@127.0.0.1>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(handle(base, &state).len(), 1);
        assert_eq!(state.device_count(), 1);
        let unreg = base.replace("Expires: 3600", "Expires: 0");
        assert_eq!(handle(&unreg, &state).len(), 1);
        assert_eq!(state.device_count(), 0);
    }
    #[test]
    fn expires_devices() {
        let state = GbState::new("3402000000", "", 30000, null_streams());
        state.devices.write().unwrap().insert(
            "1".to_string(),
            Device {
                id: "1".to_string(),
                contact: String::new(),
                expires_ms: now_ms() - 1,
                last_seen_ms: now_ms() - 1,
            },
        );
        expire_devices(&state);
        assert_eq!(state.device_count(), 0);
    }
    #[test]
    fn record_info_lists_files() {
        let dir = std::env::temp_dir().join(format!("m7s-gb-rec-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("20261122120000.mp4");
        std::fs::write(&file, b"mp4").unwrap();
        unsafe { std::env::set_var("M7S_GB_RECORD_DIR", &dir) };
        let state = GbState::new("3402000000", "", 30000, null_streams());
        let body = "<CmdType>RecordInfo</CmdType><SN>7</SN><DeviceID>34020000001320000001</DeviceID><StartTime>2026-11-01T00:00:00</StartTime><EndTime>2026-12-01T00:00:00</EndTime>";
        let msg = record_message(&state, "<sip:34020000001320000001@3402000000>", body);
        assert!(msg.contains("<SumNum>1</SumNum>"), "{msg}");
        assert!(msg.contains("20261122120000.mp4"), "{msg}");
        assert!(msg.contains("2026-11-22T12:00:00"), "{msg}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

pub fn tag_value<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(&xml[start..end])
}

pub fn digest_param<'a>(auth: &'a str, key: &str) -> Option<&'a str> {
    let auth = auth.strip_prefix("Digest ").unwrap_or(auth);
    auth.split(',')
        .filter_map(|part| part.trim().split_once('='))
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().trim_matches('"'))
}

pub fn md5_hex(input: &str) -> String {
    use md5::Digest;
    let mut hasher = md5::Md5::new();
    hasher.update(input.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub fn uri_user(value: &str) -> Option<String> {
    let start = value.find("sip:")? + 4;
    let rest = &value[start..];
    let end = rest
        .find('@')
        .or_else(|| rest.find(' '))
        .unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

impl GbState {
    pub fn with_context(
        domain: &str,
        password: &str,
        media_port: u16,
        ctx: m7s_sdk::EngineContext,
    ) -> Arc<Self> {
        let streams = ctx.stream_api().expect("GB28181 requires StreamApi");
        let state = Self::new(domain, password, media_port, streams);
        Arc::new(Self {
            domain: state.domain.clone(),
            password: state.password.clone(),
            media_port: state.media_port,
            port_bitmap: RwLock::new(None),
            media_stops: Mutex::new(HashMap::new()),
            devices: RwLock::new(HashMap::new()),
            nonces: RwLock::new(HashMap::new()),
            media: RwLock::new(MediaStats::default()),
            streams: state.streams.clone(),
            sessions: RwLock::new(HashMap::new()),
            ptz: RwLock::new(None),
            playback: RwLock::new(PlaybackState::default()),
            last_invite: RwLock::new(String::new()),
            playback_target: RwLock::new(None),
            dialogs: RwLock::new(HashMap::new()),
            last_catalog: RwLock::new(String::new()),
            download: RwLock::new(None),
            last_record_info: RwLock::new(String::new()),
            context: Some(ctx),
        })
    }

    pub fn context(&self) -> Option<&m7s_sdk::EngineContext> {
        self.context.as_ref()
    }
}

fn header_value(response: &str, name: &str) -> Option<String> {
    let prefix = format!("{}:", name.to_ascii_lowercase());
    response.lines().find_map(|l| {
        if l.to_ascii_lowercase().starts_with(&prefix) {
            l.split_once(':').map(|(_, v)| v.trim().to_string())
        } else {
            None
        }
    })
}

fn parse_sdp_media(response: &str) -> Option<(String, u16)> {
    let mut ip = None;
    let mut port = None;
    for line in response.lines() {
        if let Some(rest) = line.trim().strip_prefix("c=IN IP4 ") {
            ip = Some(rest.split('/').next()?.to_string());
        } else if let Some(rest) = line.trim().strip_prefix("m=audio ") {
            port = rest.split_whitespace().next()?.parse::<u16>().ok();
        }
    }
    Some((ip?, port?))
}
fn parse_sip_addr(contact: &str) -> Option<std::net::SocketAddr> {
    let contact = contact.trim().trim_start_matches('<').trim_end_matches('>');
    let rest = contact.strip_prefix("sip:")?;
    let host_port = rest.split('@').nth(1)?.split(';').next()?;
    let host_port = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:5060")
    };
    host_port.parse().ok()
}

#[cfg(test)]
mod annexb_tests {
    use super::annexb_nalus;

    #[test]
    fn splits_three_and_four_byte_start_codes_without_stray_zeros() {
        let data = [
            0, 0, 1, // PES prefix / 3-byte start
            0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1e, // SPS (4-byte start)
            0, 0, 0, 1, 0x68, 0xce, 0x06, 0xe2, // PPS
            0, 0, 0, 1, 0x65, 1, 2, 3, // IDR
        ];
        let nalus = annexb_nalus(&data);
        assert_eq!(nalus.len(), 3, "no stray zero NALU: {nalus:?}");
        assert_eq!(nalus[0], &[0x67, 0x42, 0x00, 0x1e]);
        assert_eq!(nalus[1], &[0x68, 0xce, 0x06, 0xe2]);
        assert_eq!(nalus[2], &[0x65, 1, 2, 3]);
        let three = [0, 0, 1, 0x41, 9, 8, 0, 0, 1, 0x41, 7];
        let nalus = annexb_nalus(&three);
        assert_eq!(nalus, vec![&[0x41, 9, 8][..], &[0x41, 7][..]]);
    }
}

#[cfg(test)]
mod sip_tests {
    use super::parse_sip_addr;
    #[test]
    fn parses_contact() {
        assert_eq!(
            parse_sip_addr("sip:34020000001320000001@127.0.0.1:5070"),
            Some("127.0.0.1:5070".parse().unwrap())
        );
        assert_eq!(
            parse_sip_addr("<sip:34020000001320000001@127.0.0.1>"),
            Some("127.0.0.1:5060".parse().unwrap())
        );
    }
}
fn header_param(line: &str, key: &str) -> Option<String> {
    let idx = line.find(&format!("{key}="))?;
    let rest = &line[idx + key.len() + 1..];
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(stripped[..end].to_string())
    } else {
        let end = rest.find(',').unwrap_or(rest.len());
        Some(rest[..end].trim().to_string())
    }
}
#[cfg(test)]
mod digest_tests {
    use super::header_param;
    #[test]
    fn parses_challenge_params() {
        let line = "WWW-Authenticate: Digest realm=\"3402000000\", nonce=\"abc\", qop=\"auth\"";
        assert_eq!(header_param(line, "realm").unwrap(), "3402000000");
        assert_eq!(header_param(line, "nonce").unwrap(), "abc");
        assert!(header_param(line, "qop").unwrap().contains("auth"));
    }
}

#[cfg(test)]
mod invite_tests {
    use super::*;
    use tokio::time::{Duration, timeout};
    struct Null;
    impl StreamApi for Null {
        fn stream(&self, _app: &str, _name: &str) -> Option<Arc<dyn m7s_sdk::TagStream>> {
            None
        }
        fn get(&self, _app: &str, _name: &str) -> Option<Arc<dyn m7s_sdk::TagStream>> {
            None
        }
        fn list(&self) -> Vec<m7s_sdk::StreamInfo> {
            Vec::new()
        }
        fn count(&self) -> usize {
            0
        }
    }
    fn null_streams() -> Arc<dyn StreamApi> {
        Arc::new(Null)
    }
    #[test]
    fn invite_sends_sdp_with_digest() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let state = GbState::new("3402000000", "", 30000, null_streams());
            tokio::spawn(run(listener, state.clone()));
            let device = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let device_addr = device.local_addr().unwrap();
            let request = format!("REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@{device_addr}>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n");
            device.send_to(request.as_bytes(), addr).await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = timeout(Duration::from_secs(2), device.recv_from(&mut buf)).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(state.device_count(), 1);
            let send = tokio::spawn({
                let state = state.clone();
                async move { state.send_invite("34020000001320000001", "live/test").await }
            });
            let (n, peer) = timeout(Duration::from_secs(2), device.recv_from(&mut buf)).await.unwrap().unwrap();
            let first = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(first.starts_with("INVITE "), "{first}");
            assert!(first.contains("v=0"));
            let challenge = "SIP/2.0 401 Unauthorized\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:3402000000@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 INVITE\r\nWWW-Authenticate: Digest realm=\"3402000000\", nonce=\"abc123\", qop=\"auth\", algorithm=MD5\r\nContent-Length: 0\r\n\r\n";
            device.send_to(challenge.as_bytes(), peer).await.unwrap();
            let (n, _) = timeout(Duration::from_secs(3), device.recv_from(&mut buf)).await.unwrap().unwrap();
            let second = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(second.contains("Authorization: Digest"), "{second}");
            assert!(second.contains("m=video"));
            let call_id = header_value(&second, "Call-ID").unwrap();
            let from = header_value(&second, "From").unwrap();
            let to = header_value(&second, "To").unwrap();
            let via = header_value(&second, "Via").unwrap();
            let ok = format!("SIP/2.0 200 OK\r\nVia: {via}\r\nFrom: {from}\r\nTo: {to};tag=dev1\r\nCall-ID: {call_id}\r\nCSeq: 2 INVITE\r\nContact: <sip:34020000001320000001@{device_addr}>\r\nContent-Length: 0\r\n\r\n");
            device.send_to(ok.as_bytes(), peer).await.unwrap();
            let (n, _) = timeout(Duration::from_secs(3), device.recv_from(&mut buf)).await.unwrap().unwrap();
            let ack = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(ack.starts_with("ACK "), "{ack}");
            send.await.unwrap().unwrap();
            state.send_bye("34020000001320000001").await.unwrap();
            let (n, _) = timeout(Duration::from_secs(3), device.recv_from(&mut buf)).await.unwrap().unwrap();
            let bye = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(bye.starts_with("BYE "), "{bye}");
        });
    }
}

#[cfg(test)]
mod broadcast_tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::time::{Duration, timeout};
    struct Null;
    impl StreamApi for Null {
        fn stream(&self, _app: &str, _name: &str) -> Option<Arc<dyn m7s_sdk::TagStream>> {
            None
        }
        fn get(&self, _app: &str, _name: &str) -> Option<Arc<dyn m7s_sdk::TagStream>> {
            None
        }
        fn list(&self) -> Vec<m7s_sdk::StreamInfo> {
            Vec::new()
        }
        fn count(&self) -> usize {
            0
        }
    }
    fn null_streams() -> Arc<dyn StreamApi> {
        Arc::new(Null)
    }
    #[test]
    fn broadcast_audio_sends_rtp() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let state = GbState::new("3402000000", "", 30000, null_streams());
            tokio::spawn(run(listener, state.clone()));
            let device = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let device_addr = device.local_addr().unwrap();
            let register = format!("REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@{device_addr}>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n");
            device.send_to(register.as_bytes(), addr).await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = timeout(Duration::from_secs(2), device.recv_from(&mut buf)).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            let send = tokio::spawn({
                let state = state.clone();
                async move { state.send_broadcast_audio("34020000001320000001", 1).await }
            });
            let (n, peer) = timeout(Duration::from_secs(2), device.recv_from(&mut buf)).await.unwrap().unwrap();
            let invite = String::from_utf8_lossy(&buf[..n]).to_string();
            let call_id = header_value(&invite, "Call-ID").unwrap();
            let from = header_value(&invite, "From").unwrap();
            let to = header_value(&invite, "To").unwrap();
            let via = header_value(&invite, "Via").unwrap();
            let ok = format!("SIP/2.0 200 OK\r\nVia: {via}\r\nFrom: {from}\r\nTo: {to};tag=d1\r\nCall-ID: {call_id}\r\nCSeq: 2 INVITE\r\nContact: <sip:34020000001320000001@{device_addr}>\r\nContent-Type: application/sdp\r\nContent-Length: 60\r\n\r\nv=0\r\nc=IN IP4 127.0.0.1\r\nm=audio {} RTP/AVP 8\r\n", device_addr.port());
            device.send_to(ok.as_bytes(), peer).await.unwrap();
            let packets = send.await.unwrap().unwrap();
            assert_eq!(packets, 50);
            let mut got_rtp = false;
            for _ in 0..5 {
                let (n, _) = timeout(Duration::from_secs(2), device.recv_from(&mut buf)).await.unwrap().unwrap();
                if buf[0] == 0x80 && n == 13 {
                    got_rtp = true;
                    break;
                }
            }
            assert!(got_rtp);
        });
    }

    #[test]
    fn cascade_forward_sends_rtp() {
        use m7s_sdk::{Tag, TagReader, TagSink, TagStream};

        struct FakeReader {
            tags: Vec<Tag>,
        }
        impl TagReader for FakeReader {
            fn try_next(&mut self) -> Option<Tag> {
                if self.tags.is_empty() {
                    None
                } else {
                    Some(self.tags.remove(0))
                }
            }
        }
        struct FakeStream {
            tags: Vec<Tag>,
        }
        impl TagSink for FakeStream {
            fn push_tag(&self, _tag_type: u8, _timestamp: u32, _data: Vec<u8>) {}
            fn leave(&self) {}
        }
        impl TagStream for FakeStream {
            fn tag_reader(&self) -> Box<dyn TagReader> {
                Box::new(FakeReader {
                    tags: self.tags.clone(),
                })
            }
            fn snapshot(&self) -> Vec<Tag> {
                self.tags.clone()
            }
            fn tap(&self) -> tokio::sync::broadcast::Receiver<std::sync::Arc<Tag>> {
                tokio::sync::broadcast::channel(1).1
            }
        }
        struct FakeStreams {
            stream: Arc<dyn TagStream>,
        }
        impl StreamApi for FakeStreams {
            fn stream(&self, _app: &str, _name: &str) -> Option<Arc<dyn TagStream>> {
                Some(self.stream.clone())
            }
            fn get(&self, _app: &str, _name: &str) -> Option<Arc<dyn TagStream>> {
                Some(self.stream.clone())
            }
            fn list(&self) -> Vec<m7s_sdk::StreamInfo> {
                Vec::new()
            }
            fn count(&self) -> usize {
                1
            }
        }

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let recv = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let target = recv.local_addr().unwrap();
            let sps = [0x67, 0x42, 0x00, 0x1e];
            let pps = [0x68, 0xce, 0x3c, 0x80];
            let mut cfg = vec![1, 0x42, 0, 0x1e, 0xff, 0xe1];
            cfg.extend_from_slice(&(sps.len() as u16).to_be_bytes());
            cfg.extend_from_slice(&sps);
            cfg.push(1);
            cfg.extend_from_slice(&(pps.len() as u16).to_be_bytes());
            cfg.extend_from_slice(&pps);
            let mut config = vec![0x17, 0, 0, 0, 0];
            config.extend_from_slice(&cfg);
            let mut frame = vec![0x17, 1, 0, 0, 0];
            frame.extend_from_slice(&5u32.to_be_bytes());
            frame.extend_from_slice(&[0x65, 1, 2, 3, 4]);
            let stream: Arc<dyn TagStream> = Arc::new(FakeStream {
                tags: vec![
                    Tag {
                        tag_type: 9,
                        timestamp: 0,
                        data: config,
                    },
                    Tag {
                        tag_type: 9,
                        timestamp: 40,
                        data: frame,
                    },
                ],
            });
            let state = GbState::new(
                "3402000000",
                "",
                30000,
                Arc::new(FakeStreams { stream }),
            );
            let listener = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let server_addr = listener.local_addr().unwrap();
            tokio::spawn(run(listener, state.clone()));
            let invite = format!(
                "INVITE sip:3402000000@3402000000 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1\r\nFrom: <sip:platform@3402000000>;tag=p\r\nTo: <sip:3402000000@3402000000>\r\nCall-ID: 9\r\nCSeq: 1 INVITE\r\nContent-Type: application/sdp\r\nContent-Length: 120\r\n\r\nv=0\r\nc=IN IP4 127.0.0.1\r\nm=video {} RTP/AVP 96\r\na=recvonly\r\ny=live/foo\r\n",
                target.port()
            );
            recv.send_to(invite.as_bytes(), server_addr).await.unwrap();
            let mut buf = [0u8; 2048];
            let (n, _) = timeout(Duration::from_secs(2), recv.recv_from(&mut buf))
                .await
                .unwrap()
                .unwrap();
            let response = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(response.starts_with("SIP/2.0 200"), "{response}");
            assert!(response.contains("a=sendonly"), "{response}");
            let (n, _) = timeout(Duration::from_secs(2), recv.recv_from(&mut buf))
                .await
                .unwrap()
                .unwrap();
            assert!(n > 16);
            assert_eq!(buf[0], 0x80);
            assert_eq!(&buf[12..16], &[0, 0, 1, 0xba]);
        });
    }

    #[test]
    fn registers_device_over_tcp() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let state = GbState::new("3402000000", "", 30000, null_streams());
            tokio::spawn(run_tcp(listener, state.clone()));
            let mut client = TcpStream::connect(addr).await.unwrap();
            let request = "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/TCP 127.0.0.1\r\nFrom: <sip:34020000001320000001@3402000000>;tag=x\r\nTo: <sip:34020000001320000001@3402000000>\r\nCall-ID: 1\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000001@127.0.0.1;transport=tcp>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n";
            client.write_all(request.as_bytes()).await.unwrap();
            let mut buf = [0u8; 2048];
            let n = timeout(Duration::from_secs(2), client.read(&mut buf))
                .await
                .unwrap()
                .unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).starts_with("SIP/2.0 200 OK"));
            assert_eq!(state.device_count(), 1);
        });
    }

    #[test]
    fn registers_device_over_duplex() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let (mut client, server) = tokio::io::duplex(8192);
            let state = GbState::new("3402000000", "", 30000, null_streams());
            tokio::spawn(handle_stream(server, state.clone()));
            let request = "REGISTER sip:3402000000 SIP/2.0\r\nVia: SIP/2.0/TCP 127.0.0.1\r\nFrom: <sip:34020000001320000002@3402000000>;tag=x\r\nTo: <sip:34020000001320000002@3402000000>\r\nCall-ID: 2\r\nCSeq: 1 REGISTER\r\nContact: <sip:34020000001320000002@127.0.0.1;transport=tcp>\r\nExpires: 3600\r\nContent-Length: 0\r\n\r\n";
            client.write_all(request.as_bytes()).await.unwrap();
            let mut buf = [0u8; 2048];
            let n = timeout(Duration::from_secs(2), client.read(&mut buf))
                .await
                .unwrap()
                .unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).starts_with("SIP/2.0 200 OK"));
            assert_eq!(state.device_count(), 1);
        });
    }

    #[test]
    fn media_range_allocates_and_releases() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let state = GbState::new("3402000000", "", 30000, null_streams());
            assert!(state.set_media_range("41000-41002"));
            let port = state.clone().allocate_media("dev-1").await.unwrap();
            assert!((41000..=41002).contains(&port));
            assert_eq!(state.media_ports_json()["available"], 2);
            state.release_media_port("dev-1");
            assert_eq!(state.media_ports_json()["available"], 3);
        });
    }

    #[test]
    fn control_xml_wraps_body() {
        let body =
            GbState::device_control_body("34020000001320000001", "<Preset><Cmd>Set</Cmd></Preset>");
        assert!(body.contains("<Preset>"));
        assert!(body.contains("34020000001320000001"));
    }

    #[test]
    fn device_control_xml() {
        let body =
            GbState::device_control_body("34020000001320000001", "<RecordCmd>Record</RecordCmd>");
        assert!(body.contains("<DeviceID>34020000001320000001</DeviceID>"));
        assert!(body.contains("<RecordCmd>Record</RecordCmd>"));
        assert!(body.contains("<CmdType>DeviceControl</CmdType>"));
        let ptz = GbState::device_control_body("1", &format!("<PTZCmd>{}</PTZCmd>", "A50F"));
        assert!(ptz.contains("<PTZCmd>A50F</PTZCmd>"));
    }
}
