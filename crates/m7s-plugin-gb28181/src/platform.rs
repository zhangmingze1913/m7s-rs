//! Outbound GB28181 platform cascade registration (REGISTER client).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};

use crate::{digest_param, md5_hex};

#[derive(Clone, Debug)]
pub struct PlatformParams {
    pub id: String,
    pub ip: String,
    pub port: u16,
    pub domain: String,
    pub username: String,
    pub password: String,
    pub expires: u64,
}

#[derive(Clone, Debug)]
pub struct PlatformStatus {
    pub id: String,
    pub ip: String,
    pub port: u16,
    pub registered: bool,
    pub at_ms: i64,
    pub expires_ms: i64,
    pub code: u16,
    pub error: String,
    pub local_contact: String,
}

fn statuses() -> &'static Mutex<HashMap<String, PlatformStatus>> {
    static STATUSES: OnceLock<Mutex<HashMap<String, PlatformStatus>>> = OnceLock::new();
    STATUSES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn save(status: PlatformStatus) {
    statuses()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(status.id.clone(), status);
}

pub fn status_json() -> Value {
    let list: Vec<Value> = statuses()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|s| {
            json!({
                "id": s.id,
                "ip": s.ip,
                "port": s.port,
                "registered": s.registered,
                "at": s.at_ms,
                "expires": s.expires_ms,
                "code": s.code,
                "error": s.error,
                "contact": s.local_contact,
            })
        })
        .collect();
    json!({"platforms": list, "count": list.len()})
}

fn local_of(socket: &tokio::net::UdpSocket, target: SocketAddr) -> String {
    let ip = socket
        .local_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string());
    let ip = if ip == "0.0.0.0" || ip == "::" {
        let _ = target;
        std::env::var("M7S_GB_LOCAL_IP").unwrap_or_else(|_| "127.0.0.1".to_string())
    } else {
        ip
    };
    format!(
        "{ip}:{}",
        socket.local_addr().map(|a| a.port()).unwrap_or(0)
    )
}

fn header_value(resp: &str, name: &str) -> Option<String> {
    resp.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) {
            Some(v.trim().to_string())
        } else {
            None
        }
    })
}

fn response_code(resp: &str) -> u16 {
    resp.lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

fn register_message(
    p: &PlatformParams,
    local: &str,
    call_id: &str,
    cseq: u32,
    auth: Option<&str>,
) -> String {
    let uri = format!("sip:{}", p.domain);
    let mut msg = format!(
        "REGISTER {uri} SIP/2.0\r\n\
         Via: SIP/2.0/UDP {local};rport;branch=z9hG4bK{}\r\n\
         From: <sip:{}@{}>;tag={}\r\n\
         To: <sip:{}@{}>\r\n\
         Call-ID: {call_id}\r\n\
         CSeq: {cseq} REGISTER\r\n\
         Contact: <sip:{}@{local}>\r\n\
         Max-Forwards: 70\r\n\
         Expires: {}\r\n\
         User-Agent: m7s-rs\r\n",
        now_ms(),
        p.username,
        p.domain,
        now_ms(),
        p.id,
        p.domain,
        p.username,
        p.expires
    );
    if let Some(auth) = auth {
        msg.push_str(auth);
        msg.push_str("\r\n");
    }
    msg.push_str("Content-Length: 0\r\n\r\n");
    msg
}

fn digest_auth(resp: &str, p: &PlatformParams, uri: &str) -> Option<String> {
    let challenge = header_value(resp, "WWW-Authenticate")
        .or_else(|| header_value(resp, "Proxy-Authenticate"))?;
    let realm = digest_param(&challenge, "realm").unwrap_or("m7s");
    let nonce = digest_param(&challenge, "nonce")?;
    let opaque = digest_param(&challenge, "opaque");
    let qop = digest_param(&challenge, "qop");
    let cnonce = format!("{:x}", now_ms());
    let nc = "00000001";
    let ha1 = md5_hex(&format!("{}:{realm}:{}", p.username, p.password));
    let ha2 = md5_hex(&format!("REGISTER:{uri}"));
    let (response, qop_part) = if qop.is_some_and(|q| q.contains("auth")) {
        (
            md5_hex(&format!("{ha1}:{nonce}:{nc}:{cnonce}:auth:{ha2}")),
            format!(", qop=auth, nc={nc}, cnonce=\"{cnonce}\""),
        )
    } else {
        (md5_hex(&format!("{ha1}:{nonce}:{ha2}")), String::new())
    };
    let mut out = format!(
        "Authorization: Digest username=\"{}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{uri}\", response=\"{response}\", algorithm=MD5{qop_part}",
        p.username
    );
    if let Some(opaque) = opaque {
        out.push_str(&format!(", opaque=\"{opaque}\""));
    }
    Some(out)
}

/// Register once with a platform. Returns the latest status; the caller may
/// schedule refresh by calling again before `expires`.
pub async fn register(p: PlatformParams) -> PlatformStatus {
    let target = match format!("{}:{}", p.ip, p.port).parse::<SocketAddr>() {
        Ok(addr) => addr,
        Err(e) => {
            let status = PlatformStatus {
                id: p.id.clone(),
                ip: p.ip.clone(),
                port: p.port,
                registered: false,
                at_ms: now_ms(),
                expires_ms: 0,
                code: 0,
                error: format!("bad address: {e}"),
                local_contact: String::new(),
            };
            save(status.clone());
            return status;
        }
    };
    let socket = match tokio::net::UdpSocket::bind("0.0.0.0:0").await {
        Ok(s) => s,
        Err(e) => {
            let status = PlatformStatus {
                id: p.id.clone(),
                ip: p.ip.clone(),
                port: p.port,
                registered: false,
                at_ms: now_ms(),
                expires_ms: 0,
                code: 0,
                error: e.to_string(),
                local_contact: String::new(),
            };
            save(status.clone());
            return status;
        }
    };
    let _ = socket.connect(target).await;
    let local = local_of(&socket, target);
    let call_id = format!("{}@{}", now_ms(), p.domain);
    let msg = register_message(&p, &local, &call_id, 1, None);
    let mut status = PlatformStatus {
        id: p.id.clone(),
        ip: p.ip.clone(),
        port: p.port,
        registered: false,
        at_ms: now_ms(),
        expires_ms: 0,
        code: 0,
        error: String::new(),
        local_contact: local.clone(),
    };
    if let Err(e) = socket.send(msg.as_bytes()).await {
        status.error = e.to_string();
        save(status.clone());
        return status;
    }
    let mut buf = [0u8; 8192];
    let mut response = String::new();
    if let Ok(Ok(n)) = tokio::time::timeout(Duration::from_secs(3), socket.recv(&mut buf)).await {
        response = String::from_utf8_lossy(&buf[..n]).to_string();
    }
    if response.is_empty() {
        status.error = "register timeout".to_string();
        save(status.clone());
        return status;
    }
    let code = response_code(&response);
    status.code = code;
    if code == 401 || code == 407 {
        let uri = format!("sip:{}", p.domain);
        if let Some(auth) = digest_auth(&response, &p, &uri) {
            let msg = register_message(&p, &local, &call_id, 2, Some(&auth));
            if let Err(e) = socket.send(msg.as_bytes()).await {
                status.error = e.to_string();
                save(status.clone());
                return status;
            }
            response.clear();
            if let Ok(Ok(n)) =
                tokio::time::timeout(Duration::from_secs(3), socket.recv(&mut buf)).await
            {
                response = String::from_utf8_lossy(&buf[..n]).to_string();
            }
            status.code = response_code(&response);
        }
    }
    status.registered = status.code == 200;
    if status.registered {
        status.at_ms = now_ms();
        status.expires_ms = status.at_ms + (p.expires as i64) * 1000;
        status.error.clear();
        log::info!(
            "GB28181 platform {} registered at {}:{}",
            p.id,
            p.ip,
            p.port
        );
    } else {
        status.error = response.lines().next().unwrap_or("no response").to_string();
        log::warn!(
            "GB28181 platform {} register failed: {}",
            p.id,
            status.error
        );
    }
    save(status.clone());
    status
}

/// Keep a platform registration alive until the task is cancelled.
pub async fn run(p: PlatformParams) {
    loop {
        let status = register(p.clone()).await;
        let wait = if status.registered {
            (p.expires.max(30) / 2).max(15)
        } else {
            15
        };
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_against_fake_registrar() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let registrar = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let addr = registrar.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let (n, peer) = registrar.recv_from(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let via = header_value(&req, "Via").unwrap_or_default();
                let from = header_value(&req, "From").unwrap_or_default();
                let to = header_value(&req, "To").unwrap_or_default();
                let call_id = header_value(&req, "Call-ID").unwrap_or_default();
                let cseq = header_value(&req, "CSeq").unwrap_or_default();
                let resp = format!(
                    "SIP/2.0 200 OK\r\nVia: {via}\r\nFrom: {from}\r\nTo: {to}\r\nCall-ID: {call_id}\r\nCSeq: {cseq}\r\nContent-Length: 0\r\n\r\n"
                );
                registrar.send_to(resp.as_bytes(), peer).await.unwrap();
            });
            let status = register(PlatformParams {
                id: "34020000001320000001".to_string(),
                ip: addr.ip().to_string(),
                port: addr.port(),
                domain: "3402000000".to_string(),
                username: "34020000001320000001".to_string(),
                password: String::new(),
                expires: 3600,
            })
            .await;
            server.await.unwrap();
            assert!(status.registered, "{status:?}");
            assert!(status_json()["count"].as_u64().unwrap() >= 1);
        });
    }
}
