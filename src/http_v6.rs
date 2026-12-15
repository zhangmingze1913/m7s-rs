//! Monibuca v6 compatible REST API (`/v6/api/*`) and config framework (`/config/*`).
//!
//! The legacy `/v6/api/*` -> `/api/*` alias in `http.rs` remains as a fallback
//! for paths not implemented here. Implementing the v6 shapes lets v6 clients
//! and dashboards talk to m7s-rs directly.

use anyhow::Result;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

use crate::http::{AppState, respond_json, respond_text};
use crate::stream::Stream;

fn arg<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn v6_stream(stream: &Arc<Stream>) -> Value {
    let video_codec = stream.video_codec().to_ascii_uppercase();
    let audio_codec = stream.audio_codec().to_ascii_uppercase();
    json!({
        "path": stream.key(),
        "state": 1,
        "subscribers": stream.subscriber_count(),
        "start_time_ms": stream.started_ms(),
        "plugin_name": "server",
        "stream_type": "server",
        "is_paused": stream.is_paused(),
        "speed": stream.speed(),
        "buffer_time_ms": 0,
        "video_track": {
            "codec": if video_codec.is_empty() { Value::Null } else { json!(video_codec) },
            "width": 0, "height": 0, "bps": 0, "fps": 0, "gop": 0,
            "is_ready": !video_codec.is_empty(),
        },
        "audio_track": {
            "codec": if audio_codec.is_empty() { Value::Null } else { json!(audio_codec) },
            "sample_rate": 0, "channels": 0, "bps": 0,
            "is_ready": !audio_codec.is_empty(),
        },
        "recording": [],
    })
}

fn stream_by_key(state: &AppState, key: &str) -> Option<Arc<Stream>> {
    let (app, name) = key.split_once('/')?;
    state.streams.get(app, name)
}

async fn empty_204<S: AsyncWrite + Unpin>(socket: &mut S) -> Result<()> {
    socket
        .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await?;
    Ok(())
}

fn problem(status: u16, title: &str, detail: &str) -> Value {
    json!({"type":"about:blank","title":title,"status":status,"detail":detail})
}

fn plugin_names(cfg: &Value) -> Vec<String> {
    let mut names: Vec<String> = cfg
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names.push("global".to_string());
    names.sort();
    names.dedup();
    names
}

fn plugin_key(plugin: &str) -> Option<&'static str> {
    match plugin {
        "global" | "server" | "http" => Some("server"),
        "mp4" | "record" => Some("record"),
        "tls" => Some("tls"),
        "rtmp" => Some("rtmp"),
        "srt" => Some("srt"),
        "webrtc" => Some("webrtc"),
        "webtransport" => Some("webtransport"),
        "rtsp" => Some("rtsp"),
        "gb28181" => Some("gb28181"),
        "hls" => Some("hls"),
        "cluster" => Some("cluster"),
        "auth" => Some("auth"),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProxyKind {
    Pull,
    Push,
}

#[derive(Clone)]
struct ProxyCfg {
    id: u64,
    kind: ProxyKind,
    name: String,
    url: String,
    stream_path: String,
    enabled: bool,
    on_start: bool,
    record: bool,
    idle_secs: u64,
    active: Option<u64>,
}

fn proxies() -> &'static Mutex<HashMap<u64, ProxyCfg>> {
    static PROXIES: OnceLock<Mutex<HashMap<u64, ProxyCfg>>> = OnceLock::new();
    PROXIES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn disabled_aliases() -> &'static Mutex<HashMap<String, String>> {
    static DISABLED: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    DISABLED.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_proxy_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn proxy_running(p: &ProxyCfg) -> bool {
    let Some(active) = p.active else {
        return false;
    };
    match p.kind {
        ProxyKind::Pull => crate::pull_proxy::get(active).is_some(),
        ProxyKind::Push => crate::push_proxy::list().iter().any(|x| x.id == active),
    }
}

fn proxy_json(p: &ProxyCfg) -> Value {
    let running = proxy_running(p);
    let status = if !p.enabled {
        "disabled"
    } else if running {
        "running"
    } else if p.on_start {
        "starting"
    } else {
        "stopped"
    };
    let (url_key, on_key) = match p.kind {
        ProxyKind::Pull => ("pull_url", "pull_on_start"),
        ProxyKind::Push => ("push_url", "push_on_start"),
    };
    json!({
        "id": p.id,
        "name": p.name,
        "stream_path": p.stream_path,
        url_key: p.url,
        "url": p.url,
        "enabled": p.enabled,
        on_key: p.on_start,
        "record": p.record,
        "idle_secs": p.idle_secs,
        "status": status,
        "active_id": p.active,
    })
}

fn proxy_list(kind: ProxyKind) -> Vec<Value> {
    let mut list: Vec<ProxyCfg> = proxies()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .filter(|p| p.kind == kind)
        .cloned()
        .collect();
    list.sort_by_key(|p| p.id);
    list.iter().map(proxy_json).collect()
}

fn proxy_start(state: &AppState, p: &mut ProxyCfg) -> bool {
    if p.active.is_some() && proxy_running(p) {
        return true;
    }
    let Some((app, name)) = p.stream_path.split_once('/') else {
        return false;
    };
    p.active = match p.kind {
        ProxyKind::Pull => Some(crate::pull_proxy::start(
            state.streams.clone(),
            app.to_string(),
            name.to_string(),
            p.url.clone(),
            p.record,
            p.idle_secs,
        )),
        ProxyKind::Push => crate::push_proxy::start(state.streams.clone(), app, name, &p.url),
    };
    p.active.is_some()
}

fn proxy_stop(state: &AppState, p: &mut ProxyCfg) -> bool {
    let Some(active) = p.active.take() else {
        return false;
    };
    match p.kind {
        ProxyKind::Pull => crate::pull_proxy::stop(active, &state.streams),
        ProxyKind::Push => crate::push_proxy::stop(active),
    }
}

fn parse_proxy_body(
    kind: ProxyKind,
    body: &str,
    existing: Option<&ProxyCfg>,
) -> Result<ProxyCfg, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("invalid JSON: {e}"))?;
    if !v.is_object() {
        return Err("body must be a JSON object".to_string());
    }
    let s = |key: &str| {
        v.get(key)
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
    };
    let url = s("pull_url")
        .or_else(|| s("push_url"))
        .or_else(|| s("url"))
        .map(str::to_string)
        .or_else(|| existing.map(|e| e.url.clone()))
        .unwrap_or_default();
    if url.is_empty() {
        return Err("pull_url/push_url (url) is required".to_string());
    }
    let stream_path = s("stream_path")
        .or_else(|| s("stream"))
        .map(str::to_string)
        .or_else(|| existing.map(|e| e.stream_path.clone()))
        .unwrap_or_default();
    if !stream_path.contains('/') {
        return Err("stream_path must be app/name".to_string());
    }
    let id = existing.map(|e| e.id).unwrap_or_else(next_proxy_id);
    let name = s("name")
        .map(str::to_string)
        .or_else(|| existing.map(|e| e.name.clone()))
        .unwrap_or_else(|| format!("proxy-{id}"));
    let on_start = v
        .get("pull_on_start")
        .or_else(|| v.get("push_on_start"))
        .or_else(|| v.get("on_start"))
        .and_then(|x| x.as_bool())
        .or_else(|| existing.map(|e| e.on_start))
        .unwrap_or(true);
    let enabled = v
        .get("enabled")
        .and_then(|x| x.as_bool())
        .or_else(|| existing.map(|e| e.enabled))
        .unwrap_or(true);
    let record = v
        .get("record")
        .and_then(|x| x.as_bool())
        .or_else(|| existing.map(|e| e.record))
        .unwrap_or(false);
    let idle_secs = v
        .get("idle_secs")
        .or_else(|| v.get("idle"))
        .and_then(|x| x.as_u64())
        .or_else(|| existing.map(|e| e.idle_secs))
        .unwrap_or(0);
    Ok(ProxyCfg {
        id,
        kind,
        name,
        url,
        stream_path,
        enabled,
        on_start,
        record,
        idle_secs,
        active: None,
    })
}

async fn handle_proxy_item<S>(
    socket: &mut S,
    state: &AppState,
    kind: ProxyKind,
    rest: &str,
    method: &str,
    body: &str,
    role: &str,
) -> Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (id_str, action) = rest.split_once('/').unwrap_or((rest, ""));
    let action = action.trim_matches('/');
    let Ok(id) = percent_decode(id_str).parse::<u64>() else {
        respond_json(
            socket,
            400,
            &problem(400, "Bad Request", "invalid proxy id"),
        )
        .await?;
        return Ok(true);
    };
    let write_op = method == "PUT" || method == "DELETE" || method == "POST";
    if write_op && role != "admin" && role != "api-token" {
        respond_json(socket, 403, &problem(403, "Forbidden", "admin only")).await?;
        return Ok(true);
    }
    match (method, action) {
        ("GET", "") => {
            let p = {
                let list = proxies().lock().unwrap_or_else(|e| e.into_inner());
                list.get(&id).filter(|p| p.kind == kind).cloned()
            };
            match p {
                Some(p) => respond_json(socket, 200, &proxy_json(&p)).await?,
                None => {
                    respond_json(socket, 404, &problem(404, "Not Found", "proxy not found")).await?
                }
            }
            Ok(true)
        }
        ("PUT", "") => {
            let existing = {
                let list = proxies().lock().unwrap_or_else(|e| e.into_inner());
                list.get(&id).filter(|p| p.kind == kind).cloned()
            };
            let Some(existing) = existing else {
                respond_json(socket, 404, &problem(404, "Not Found", "proxy not found")).await?;
                return Ok(true);
            };
            let mut next = match parse_proxy_body(kind, body, Some(&existing)) {
                Ok(p) => p,
                Err(e) => {
                    respond_json(socket, 400, &problem(400, "Bad Request", &e)).await?;
                    return Ok(true);
                }
            };
            let mut old = existing;
            proxy_stop(state, &mut old);
            if next.enabled {
                proxy_start(state, &mut next);
            }
            let val = proxy_json(&next);
            proxies()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id, next);
            respond_json(socket, 200, &json!({"code":0,"data":val})).await?;
            Ok(true)
        }
        ("DELETE", "") => {
            let removed = proxies()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            let Some(mut p) = removed.filter(|p| p.kind == kind) else {
                respond_json(socket, 404, &problem(404, "Not Found", "proxy not found")).await?;
                return Ok(true);
            };
            proxy_stop(state, &mut p);
            empty_204(socket).await?;
            Ok(true)
        }
        ("POST", "start" | "stop" | "enable" | "disable") => {
            let mut p = {
                let list = proxies().lock().unwrap_or_else(|e| e.into_inner());
                list.get(&id).filter(|p| p.kind == kind).cloned()
            };
            let Some(p) = p.as_mut() else {
                respond_json(socket, 404, &problem(404, "Not Found", "proxy not found")).await?;
                return Ok(true);
            };
            match action {
                "start" => {
                    p.enabled = true;
                    proxy_start(state, p);
                }
                "stop" => {
                    proxy_stop(state, p);
                }
                "enable" => {
                    p.enabled = true;
                    if p.on_start {
                        proxy_start(state, p);
                    }
                }
                "disable" => {
                    p.enabled = false;
                    proxy_stop(state, p);
                }
                _ => {}
            }
            let val = proxy_json(p);
            proxies()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id, p.clone());
            respond_json(socket, 200, &json!({"code":0,"data":val})).await?;
            Ok(true)
        }
        _ => {
            respond_json(
                socket,
                404,
                &problem(404, "Not Found", "unknown proxy action"),
            )
            .await?;
            Ok(true)
        }
    }
}

async fn handle_task<S>(
    socket: &mut S,
    state: &AppState,
    rest: &str,
    method: &str,
    role: &str,
) -> Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (id_part, action) = rest.split_once('/').unwrap_or((rest, ""));
    let id = percent_decode(id_part);
    let action = action.trim_matches('/');
    if method != "POST" {
        respond_json(socket, 405, &problem(405, "Method Not Allowed", "use POST")).await?;
        return Ok(true);
    }
    if role != "admin" && role != "api-token" {
        respond_json(socket, 403, &problem(403, "Forbidden", "admin only")).await?;
        return Ok(true);
    }
    if action != "stop" && action != "restart" {
        respond_json(
            socket,
            404,
            &problem(404, "Not Found", "unknown task action"),
        )
        .await?;
        return Ok(true);
    }
    // Task ids are `pull:<id>`, `push:<id>`, `stream:<app>/<name>`, or a bare
    // numeric proxy id.
    if let Some(sp) = id.strip_prefix("stream:") {
        if action == "restart" {
            respond_json(
                socket,
                400,
                &problem(400, "Bad Request", "stream tasks cannot be restarted"),
            )
            .await?;
            return Ok(true);
        }
        let stopped = sp
            .split_once('/')
            .map(|(a, n)| state.streams.remove(a, n))
            .unwrap_or(false);
        respond_json(
            socket,
            if stopped { 200 } else { 404 },
            &json!({"code":if stopped {0} else {404},"id":id,"stopped":stopped}),
        )
        .await?;
        return Ok(true);
    }
    let (kind, pid) = if let Some(n) = id.strip_prefix("pull:") {
        (Some(ProxyKind::Pull), n.parse::<u64>().ok())
    } else if let Some(n) = id.strip_prefix("push:") {
        (Some(ProxyKind::Push), n.parse::<u64>().ok())
    } else {
        (None, id.parse::<u64>().ok())
    };
    let Some(pid) = pid else {
        respond_json(socket, 404, &problem(404, "Not Found", "task not found")).await?;
        return Ok(true);
    };
    let mut cfg = {
        let list = proxies().lock().unwrap_or_else(|e| e.into_inner());
        list.get(&pid)
            .filter(|p| kind.is_none_or(|k| p.kind == k))
            .cloned()
    };
    let Some(p) = cfg.as_mut() else {
        respond_json(socket, 404, &problem(404, "Not Found", "task not found")).await?;
        return Ok(true);
    };
    if action == "stop" {
        let stopped = proxy_stop(state, p);
        let p = p.clone();
        proxies()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(pid, p);
        respond_json(
            socket,
            if stopped { 200 } else { 404 },
            &json!({"code":if stopped {0} else {404},"id":id,"stopped":stopped}),
        )
        .await?;
    } else {
        proxy_stop(state, p);
        p.enabled = true;
        let restarted = proxy_start(state, p);
        let p = p.clone();
        proxies()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(pid, p);
        respond_json(
            socket,
            if restarted { 200 } else { 500 },
            &json!({"code":if restarted {0} else {500},"id":id,"restarted":restarted}),
        )
        .await?;
    }
    Ok(true)
}

/// Handle `/v6/api/*`; returns `false` when the path should fall through to the
/// legacy `/v6/api` -> `/api` alias.
pub async fn handle<S>(
    socket: &mut S,
    state: &AppState,
    rest: &str,
    method: &str,
    target: &str,
    body: &str,
    role: &str,
) -> Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
    let rest = rest.split('?').next().unwrap_or(rest);

    if rest == "streams" && method == "GET" {
        let page = arg(query, "page")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        let per_page = arg(query, "per_page")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(20)
            .clamp(1, 200);
        let all: Vec<Value> = state
            .streams
            .list()
            .iter()
            .filter_map(|s| s["key"].as_str())
            .filter_map(|k| stream_by_key(state, k))
            .map(|s| v6_stream(&s))
            .collect();
        let total = all.len();
        let data: Vec<Value> = all
            .into_iter()
            .skip(page.saturating_sub(1).saturating_mul(per_page))
            .take(per_page)
            .collect();
        respond_json(
            socket,
            200,
            &json!({"data":data,"meta":{"page":page,"per_page":per_page,"total":total}}),
        )
        .await?;
        return Ok(true);
    }

    if rest == "streams/secret" && method == "GET" {
        let stream_path = arg(query, "stream_path").unwrap_or("live/test");
        let kind = arg(query, "type").unwrap_or("publish");
        let plugin = arg(query, "plugin").unwrap_or("global");
        let now = crate::time::now_ms() as u64 / 1000;
        let expire = arg(query, "expire")
            .and_then(|v| u64::from_str_radix(v, 16).ok())
            .unwrap_or(now + 1800);
        let key = match kind {
            "subscribe" => crate::signed_auth::subscribe_key().unwrap_or_default(),
            _ => crate::signed_auth::publish_key().unwrap_or_default(),
        };
        let secret = crate::signed_auth::sign(&key, stream_path, expire);
        respond_json(
            socket,
            200,
            &json!({
                "secret_type": kind,
                "plugin": plugin,
                "stream_path": stream_path,
                "expire": format!("{expire:x}"),
                "secret": secret,
            }),
        )
        .await?;
        return Ok(true);
    }

    if let Some(p) = rest.strip_prefix("streams/") {
        let decoded = percent_decode(p);
        if let Some((sp, _)) = decoded.rsplit_once("/subscribers") {
            if method != "GET" {
                respond_json(socket, 405, &problem(405, "Method Not Allowed", "use GET")).await?;
                return Ok(true);
            }
            let sessions: Vec<Value> = stream_by_key(state, sp)
                .map(|s| {
                    let started = s.started_ms();
                    s.sessions_json()
                        .into_iter()
                        .map(|x| {
                            json!({
                                "id": x["id"].to_string().trim_matches('"'),
                                "start_time": started,
                                "plugin_name": "flv",
                                "subscriber_type": "flv",
                                "buffer_time": "0ms",
                                "meta": "subscriber",
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let total = sessions.len();
            respond_json(
                socket,
                200,
                &json!({"data":sessions,"meta":{"page":1,"per_page":20,"total":total}}),
            )
            .await?;
            return Ok(true);
        }
        if let Some((sp, track)) = decoded.rsplit_once("/tracks/") {
            if method != "GET" {
                respond_json(socket, 405, &problem(405, "Method Not Allowed", "use GET")).await?;
                return Ok(true);
            }
            let Some(stream) = stream_by_key(state, sp) else {
                respond_json(socket, 404, &problem(404, "Not Found", "stream not found")).await?;
                return Ok(true);
            };
            let val = match track {
                "video" => {
                    let codec = stream.video_codec().to_ascii_uppercase();
                    json!({"codec":codec,"width":0,"height":0,"bps":0,"fps":0,"gop":0,"is_ready":!codec.is_empty()})
                }
                "audio" => {
                    let codec = stream.audio_codec().to_ascii_uppercase();
                    json!({"codec":codec,"sample_rate":0,"channels":0,"bps":0,"is_ready":!codec.is_empty()})
                }
                _ => {
                    respond_json(
                        socket,
                        404,
                        &problem(404, "Not Found", "track must be video or audio"),
                    )
                    .await?;
                    return Ok(true);
                }
            };
            respond_json(socket, 200, &val).await?;
            return Ok(true);
        }
        // Single stream resource.
        let Some((app, name)) = decoded.split_once('/') else {
            respond_json(
                socket,
                400,
                &problem(400, "Bad Request", "stream path is required"),
            )
            .await?;
            return Ok(true);
        };
        let Some(stream) = state.streams.get(app, name) else {
            respond_json(socket, 404, &problem(404, "Not Found", "stream not found")).await?;
            return Ok(true);
        };
        match method {
            "GET" => {
                respond_json(socket, 200, &v6_stream(&stream)).await?;
                return Ok(true);
            }
            "DELETE" => {
                if role != "admin" && role != "api-token" {
                    respond_json(socket, 403, &problem(403, "Forbidden", "admin only")).await?;
                    return Ok(true);
                }
                state.streams.remove(app, name);
                empty_204(socket).await?;
                return Ok(true);
            }
            _ => {
                respond_json(
                    socket,
                    405,
                    &problem(405, "Method Not Allowed", "use GET/DELETE"),
                )
                .await?;
                return Ok(true);
            }
        }
    }

    if rest == "aliases" || rest.starts_with("aliases/") {
        if rest == "aliases" && method == "GET" {
            let list = state.streams.aliases();
            let total = list.len();
            respond_json(socket, 200, &json!({"data":list,"meta":{"total":total}})).await?;
            return Ok(true);
        }
        if rest == "aliases" && method == "PUT" {
            if role != "admin" && role != "api-token" {
                respond_json(socket, 403, &problem(403, "Forbidden", "admin only")).await?;
                return Ok(true);
            }
            let v: Value = serde_json::from_str(body).unwrap_or_default();
            let alias = v["alias"].as_str().unwrap_or("");
            let stream_path = v["stream_path"].as_str().unwrap_or("");
            if alias.is_empty() || stream_path.is_empty() {
                respond_json(
                    socket,
                    400,
                    &problem(400, "Bad Request", "alias and stream_path are required"),
                )
                .await?;
                return Ok(true);
            }
            let ok = state.streams.set_alias(stream_path, alias);
            respond_json(
                socket,
                if ok { 200 } else { 404 },
                &json!({"code":if ok {0} else {404},"alias":alias,"stream_path":stream_path}),
            )
            .await?;
            return Ok(true);
        }
        if let Some(alias) = rest.strip_prefix("aliases/") {
            let (alias_raw, action) = match alias.rsplit_once('/') {
                Some((a, act)) if act == "enable" || act == "disable" => (a, Some(act)),
                _ => (alias, None),
            };
            let alias = percent_decode(alias_raw);
            if let Some(action) = action {
                if method != "POST" {
                    respond_json(socket, 405, &problem(405, "Method Not Allowed", "use POST"))
                        .await?;
                    return Ok(true);
                }
                if role != "admin" && role != "api-token" {
                    respond_json(socket, 403, &problem(403, "Forbidden", "admin only")).await?;
                    return Ok(true);
                }
                if action == "disable" {
                    let path = state
                        .streams
                        .aliases()
                        .into_iter()
                        .find(|a| a["alias"].as_str() == Some(alias.as_str()))
                        .and_then(|a| a["streamPath"].as_str().map(str::to_string));
                    let Some(path) = path else {
                        respond_json(socket, 404, &problem(404, "Not Found", "alias not found"))
                            .await?;
                        return Ok(true);
                    };
                    state.streams.remove_alias(&alias);
                    disabled_aliases()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(alias.clone(), path);
                    respond_json(
                        socket,
                        200,
                        &json!({"code":0,"alias":alias,"enabled":false}),
                    )
                    .await?;
                } else {
                    let path = disabled_aliases()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&alias);
                    let enabled = path
                        .as_deref()
                        .is_some_and(|p| state.streams.set_alias(p, &alias));
                    respond_json(
                        socket,
                        if enabled { 200 } else { 404 },
                        &json!({"code":if enabled {0} else {404},"alias":alias,"enabled":enabled}),
                    )
                    .await?;
                }
                return Ok(true);
            }
            if method == "DELETE" {
                if role != "admin" && role != "api-token" {
                    respond_json(socket, 403, &problem(403, "Forbidden", "admin only")).await?;
                    return Ok(true);
                }
                let ok = state.streams.remove_alias(&alias);
                respond_json(
                    socket,
                    if ok { 200 } else { 404 },
                    &json!({"code":if ok {0} else {404},"alias":alias}),
                )
                .await?;
                return Ok(true);
            }
        }
    }

    if rest == "plugins" && method == "GET" {
        let raw = crate::plugins::list();
        let plugins: Vec<Value> = raw["plugins"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                json!({
                    "name": p["name"],
                    "version": env!("CARGO_PKG_VERSION"),
                    "description": p["description"],
                    "disabled": p["status"] == "disabled",
                    "pushAddr": [],
                    "playAddr": [],
                })
            })
            .collect();
        respond_json(socket, 200, &json!({"plugins":plugins})).await?;
        return Ok(true);
    }

    if rest == "system/info" && method == "GET" {
        respond_json(
            socket,
            200,
            &json!({
                "name": "m7s-rs",
                "version": env!("CARGO_PKG_VERSION"),
                "monibuca_compat": "v6",
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "pid": std::process::id(),
            }),
        )
        .await?;
        return Ok(true);
    }
    if rest == "system/summary" && method == "GET" {
        let cfg = crate::config_value();
        let bind = cfg
            .pointer("/server/http_bind")
            .and_then(|v| v.as_str())
            .unwrap_or("0.0.0.0:8180");
        let streams = state.streams.list();
        respond_json(
            socket,
            200,
            &json!({
                "address": bind,
                "pushCount": streams.len(),
                "streamCount": streams.len(),
                "subscribeCount": state.streams.subscriber_count(),
                "pullCount": 0,
                "recordCount": 0,
                "transformCount": 0,
                "cpuUsage": crate::proc_stats::cpu_percent().unwrap_or(0.0),
                "memory": {
                    "used": (crate::proc_stats::rss_mb().unwrap_or(0.0) * 1024.0 * 1024.0) as u64,
                    "free": 0,
                    "total": 0,
                    "usage": 0.0,
                },
                "netWork": [],
            }),
        )
        .await?;
        return Ok(true);
    }
    if (rest == "system/health" || rest == "health") && method == "GET" {
        respond_json(
            socket,
            200,
            &json!({"status":"ok","streams":state.streams.count(),"subscribers":state.streams.subscriber_count()}),
        )
        .await?;
        return Ok(true);
    }

    if rest == "proxies/pull" || rest == "proxies/push" {
        let kind = if rest.ends_with("pull") {
            ProxyKind::Pull
        } else {
            ProxyKind::Push
        };
        if method == "GET" {
            let list = proxy_list(kind);
            let total = list.len();
            respond_json(
                socket,
                200,
                &json!({"data":list,"meta":{"page":1,"per_page":total.max(20),"total":total}}),
            )
            .await?;
            return Ok(true);
        }
        if method == "POST" {
            if role != "admin" && role != "api-token" {
                respond_json(socket, 403, &problem(403, "Forbidden", "admin only")).await?;
                return Ok(true);
            }
            let mut p = match parse_proxy_body(kind, body, None) {
                Ok(p) => p,
                Err(e) => {
                    respond_json(socket, 400, &problem(400, "Bad Request", &e)).await?;
                    return Ok(true);
                }
            };
            if p.enabled && p.on_start {
                proxy_start(state, &mut p);
            }
            let val = proxy_json(&p);
            proxies()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(p.id, p);
            respond_json(socket, 200, &json!({"code":0,"data":val})).await?;
            return Ok(true);
        }
        respond_json(
            socket,
            405,
            &problem(405, "Method Not Allowed", "use GET/POST"),
        )
        .await?;
        return Ok(true);
    }
    if let Some(sub) = rest.strip_prefix("proxies/pull/") {
        return handle_proxy_item(socket, state, ProxyKind::Pull, sub, method, body, role).await;
    }
    if let Some(sub) = rest.strip_prefix("proxies/push/") {
        return handle_proxy_item(socket, state, ProxyKind::Push, sub, method, body, role).await;
    }

    if rest == "tasks/tree" && method == "GET" {
        let mut tasks: Vec<Value> = Vec::new();
        for s in state.streams.list() {
            let key = s["key"].as_str().unwrap_or("").to_string();
            tasks.push(json!({
                "id": format!("stream:{key}"),
                "type": "stream",
                "name": key,
                "path": key,
                "state": "running",
                "subscribers": s["subscribers"],
            }));
        }
        let pull = proxy_list(ProxyKind::Pull);
        let push = proxy_list(ProxyKind::Push);
        for p in &pull {
            tasks.push(json!({
                "id": format!("pull:{}", p["id"]),
                "type": "pull_proxy",
                "name": p["name"],
                "stream_path": p["stream_path"],
                "url": p["pull_url"],
                "status": p["status"],
            }));
        }
        for p in &push {
            tasks.push(json!({
                "id": format!("push:{}", p["id"]),
                "type": "push_proxy",
                "name": p["name"],
                "stream_path": p["stream_path"],
                "url": p["push_url"],
                "status": p["status"],
            }));
        }
        respond_json(
            socket,
            200,
            &json!({"code":0,"data":{
                "streams": state.streams.list(),
                "proxies": {"pull": pull, "push": push},
                "tasks": tasks,
                "transcodes": crate::transcode::list(),
                "stress": crate::stress_api::status()["data"],
            }}),
        )
        .await?;
        return Ok(true);
    }
    if let Some(sub) = rest.strip_prefix("tasks/") {
        return handle_task(socket, state, sub, method, role).await;
    }

    Ok(false)
}

/// Handle `/config/*` config framework (read/list/schema/validate/debug + PUT/reset).
pub async fn handle_config<S>(
    socket: &mut S,
    state: &AppState,
    path: &str,
    method: &str,
    body: &str,
    role: &str,
) -> Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if path != "/config" && path != "/config/" && !path.starts_with("/config/") {
        return Ok(false);
    }
    let rest = path.strip_prefix("/config").unwrap_or("");
    let rest = rest.trim_start_matches('/');
    let cfg = crate::config_value();
    let names = plugin_names(&cfg);

    if method == "GET" {
        if rest.is_empty() {
            respond_json(
                socket,
                200,
                &json!({"code":0,"message":"success","data":{
                    "count": names.len(),
                    "plugins": names,
                    "global": cfg.get("server").cloned().unwrap_or(Value::Null),
                }}),
            )
            .await?;
            return Ok(true);
        }
        if rest == "global" {
            respond_json(
                socket,
                200,
                &json!({"code":0,"message":"success","data":{
                    "config": cfg, "sources": {}, "inherited": {}
                }}),
            )
            .await?;
            return Ok(true);
        }
        if rest == "page" || rest.starts_with("page/") {
            let selected = rest
                .strip_prefix("page/")
                .filter(|p| !p.is_empty())
                .unwrap_or("global");
            let section = match plugin_key(selected) {
                Some(key) => cfg.get(key).cloned().unwrap_or(Value::Null),
                None if selected == "global" => cfg.clone(),
                None => Value::Null,
            };
            let body = serde_json::to_string_pretty(&section).unwrap_or_else(|_| "{}".into());
            let nav: String = names
                .iter()
                .map(|n| format!("<li><a href=\"/config/page/{n}\">{n}</a></li>"))
                .collect();
            let html = format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>m7s-rs config - {selected}</title>\
                 <style>body{{font-family:system-ui;margin:24px;display:flex;gap:24px}}nav ul{{list-style:none;padding:0}}\
                 pre{{background:#f4f4f4;padding:12px;overflow:auto;max-width:70vw}}</style></head><body>\
                 <nav><h2>配置节</h2><ul>{nav}</ul><p><a href=\"/admin\">Admin</a></p></nav>\
                 <main><h1>{selected}</h1><p>只读视图；修改请用 <code>PUT /config/{selected}</code>。</p>\
                 <pre>{}</pre></main></body></html>",
                html_escape(&body)
            );
            respond_text(socket, 200, "text/html; charset=utf-8", &html).await?;
            return Ok(true);
        }
        if let Some(plugin) = rest.strip_prefix("schema/") {
            let plugin = percent_decode(plugin);
            let schema = crate::config::schema();
            let Some(key) = plugin_key(&plugin) else {
                respond_json(
                    socket,
                    404,
                    &json!({"code":404,"message":format!("unknown plugin: {plugin}")}),
                )
                .await?;
                return Ok(true);
            };
            let data = schema
                .get("properties")
                .and_then(|p| p.get(key))
                .cloned()
                .unwrap_or(Value::Null);
            respond_json(socket, 200, &json!({"code":0,"data":data})).await?;
            return Ok(true);
        }
        if rest == "debug" {
            respond_json(
                socket,
                200,
                &json!({"code":0,"data":{"plugins":names,"sources":{}}}),
            )
            .await?;
            return Ok(true);
        }
        if let Some(plugin) = rest.strip_prefix("debug/") {
            respond_json(
                socket,
                200,
                &json!({"code":0,"data":{"plugin":plugin,"sources":{}}}),
            )
            .await?;
            return Ok(true);
        }
        // GET /config/{plugin}
        let Some(key) = plugin_key(rest) else {
            respond_json(
                socket,
                404,
                &json!({"code":404,"message":format!("unknown plugin: {rest}")}),
            )
            .await?;
            return Ok(true);
        };
        let section = cfg.get(key).cloned().unwrap_or(Value::Null);
        respond_json(
            socket,
            200,
            &json!({"code":0,"data":{"config":section,"sources":{},"inherited":{}}}),
        )
        .await?;
        return Ok(true);
    }

    if method == "POST" {
        if rest == "validate" {
            let v: Value = serde_json::from_str(body).unwrap_or_default();
            let valid = v.get("config").is_some_and(|c| c.is_object());
            let errors: Vec<String> = if valid {
                Vec::new()
            } else {
                vec!["config must be a JSON object".to_string()]
            };
            respond_json(
                socket,
                200,
                &json!({"code":0,"message":if valid {"Validation passed"} else {"Validation failed"},
                        "data":{"valid":valid,"errors":errors}}),
            )
            .await?;
            return Ok(true);
        }
        if let Some(plugin) = rest.strip_prefix("reset/") {
            if role != "admin" && role != "api-token" {
                respond_json(socket, 403, &json!({"code":403,"message":"admin only"})).await?;
                return Ok(true);
            }
            let Some(key) = plugin_key(plugin) else {
                respond_json(
                    socket,
                    404,
                    &json!({"code":404,"message":format!("unknown plugin: {plugin}")}),
                )
                .await?;
                return Ok(true);
            };
            let Some(mut cfg) = crate::current_config().or_else(|| crate::config::reload().ok())
            else {
                respond_json(
                    socket,
                    500,
                    &json!({"code":500,"message":"no active config"}),
                )
                .await?;
                return Ok(true);
            };
            let defaults =
                serde_json::to_value(crate::config::Config::default()).unwrap_or_default();
            let mut cur = serde_json::to_value(&cfg).unwrap_or_default();
            if let (Some(obj), Some(d)) = (cur.as_object_mut(), defaults.get(key)) {
                obj.insert(key.to_string(), d.clone());
            }
            if let Ok(next) = serde_json::from_value::<crate::config::Config>(cur) {
                if crate::config::save(&next).is_ok() {
                    cfg = next;
                    state.hls.reload(cfg.hls.clone());
                    crate::replace_config(cfg.clone());
                }
            }
            let section = serde_json::to_value(&cfg)
                .ok()
                .and_then(|v| v.get(key).cloned())
                .unwrap_or(Value::Null);
            respond_json(
                socket,
                200,
                &json!({"code":0,"data":{"config":section,"applied":true,"requires_restart":true}}),
            )
            .await?;
            return Ok(true);
        }
        return Ok(false);
    }

    if method == "PUT" {
        if role != "admin" && role != "api-token" {
            respond_json(socket, 403, &json!({"code":403,"message":"admin only"})).await?;
            return Ok(true);
        }
        let Some(key) = plugin_key(rest) else {
            respond_json(
                socket,
                404,
                &json!({"code":404,"message":format!("unknown plugin: {rest}")}),
            )
            .await?;
            return Ok(true);
        };
        let patch: Value = match serde_json::from_str::<Value>(body) {
            Ok(v) if v.is_object() => v,
            _ => {
                respond_json(
                    socket,
                    400,
                    &json!({"code":400,"message":"body must be a JSON object"}),
                )
                .await?;
                return Ok(true);
            }
        };
        let Some(cur) = crate::current_config().or_else(|| crate::config::reload().ok()) else {
            respond_json(
                socket,
                500,
                &json!({"code":500,"message":"no active config"}),
            )
            .await?;
            return Ok(true);
        };
        let mut root = serde_json::to_value(&cur).unwrap_or_default();
        let Some(section) = root.get_mut(key).and_then(|v| v.as_object_mut()) else {
            respond_json(
                socket,
                500,
                &json!({"code":500,"message":"config section missing"}),
            )
            .await?;
            return Ok(true);
        };
        // Accept either a flat object for the plugin or a wrapped {"config":{...}}.
        let patch_obj = patch
            .get("config")
            .and_then(|v| v.as_object())
            .cloned()
            .or_else(|| patch.as_object().cloned())
            .unwrap_or_default();
        for (k, v) in patch_obj {
            section.insert(k, v);
        }
        let next: crate::config::Config = match serde_json::from_value(root) {
            Ok(c) => c,
            Err(e) => {
                respond_json(
                    socket,
                    400,
                    &json!({"code":400,"message":format!("invalid config: {e}")}),
                )
                .await?;
                return Ok(true);
            }
        };
        if let Err(e) = next.validate() {
            respond_json(socket, 400, &json!({"code":400,"message":e.to_string()})).await?;
            return Ok(true);
        }
        if let Err(e) = crate::config::save(&next) {
            respond_json(
                socket,
                400,
                &json!({"code":400,"message":format!("save failed: {e}")}),
            )
            .await?;
            return Ok(true);
        }
        state.hls.reload(next.hls.clone());
        let section = serde_json::to_value(&next)
            .ok()
            .and_then(|v| v.get(key).cloned())
            .unwrap_or(Value::Null);
        crate::replace_config(next);
        crate::audit::log("config-framework", role, "config.put", rest, true);
        respond_json(
            socket,
            200,
            &json!({"code":0,"message":"Configuration updated successfully","data":{
                "config":section,"applied":true,"requires_restart":false
            }}),
        )
        .await?;
        return Ok(true);
    }

    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decode_and_plugin_mapping() {
        assert_eq!(percent_decode("live%2Fdemo"), "live/demo");
        assert_eq!(percent_decode("live/demo"), "live/demo");
        assert_eq!(plugin_key("mp4"), Some("record"));
        assert_eq!(plugin_key("global"), Some("server"));
        assert_eq!(plugin_key("unknown"), None);
    }
}
