//! Monibuca v6 compatible REST API (`/v6/api/*`) and config framework (`/config/*`).
//!
//! The legacy `/v6/api/*` -> `/api/*` alias in `http.rs` remains as a fallback
//! for paths not implemented here. Implementing the v6 shapes lets v6 clients
//! and dashboards talk to m7s-rs directly.

use anyhow::Result;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

use crate::http::{AppState, respond_json};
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
            let alias = percent_decode(alias);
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
