//! Unified Room API: a `RoomApi` trait plus adapters over live, meeting and
//! customer-service registries.

use serde_json::{Value, json};

/// One room of one kind, as exposed by the unified API.
pub struct UnifiedRoom {
    pub kind: &'static str,
    pub name: String,
    pub title: String,
    pub members: usize,
    pub extra: Value,
}

/// Adapter contract implemented by each room subsystem.
pub trait RoomApi: Send + Sync {
    fn kind(&self) -> &'static str;
    fn list(&self) -> Vec<UnifiedRoom>;
    fn get(&self, name: &str) -> Option<Value>;
    fn action(&self, name: &str, action: &str, body: &Value) -> Result<Value, (u16, String)>;
}

pub struct LiveRooms;
pub struct MeetingRooms;
pub struct CustomerRooms;

fn room_value(room: &UnifiedRoom) -> Value {
    let mut v = json!({
        "kind": room.kind,
        "name": room.name,
        "title": room.title,
        "members": room.members,
    });
    if let Some(obj) = room.extra.as_object() {
        for (k, val) in obj {
            v[k] = val.clone();
        }
    }
    v
}

fn require_user(body: &Value) -> Result<&str, (u16, String)> {
    let user = body["user"].as_str().unwrap_or("");
    if user.is_empty() {
        Err((400, "user required".to_string()))
    } else {
        Ok(user)
    }
}

impl RoomApi for LiveRooms {
    fn kind(&self) -> &'static str {
        "live"
    }

    fn list(&self) -> Vec<UnifiedRoom> {
        m7s_plugin_live::room_infos_list()
            .into_iter()
            .map(|info| UnifiedRoom {
                kind: "live",
                members: m7s_plugin_live::members(&info.name),
                extra: json!({
                    "closed": info.closed,
                    "seats": m7s_plugin_live::seats(&info.name),
                }),
                name: info.name,
                title: info.title,
            })
            .collect()
    }

    fn get(&self, name: &str) -> Option<Value> {
        let info = m7s_plugin_live::room_infos_list()
            .into_iter()
            .find(|r| r.name == name)?;
        Some(json!({
            "kind": "live",
            "name": info.name,
            "title": info.title,
            "closed": info.closed,
            "members": m7s_plugin_live::members(name),
            "seats": m7s_plugin_live::seats(name),
            "robots": m7s_plugin_live::robots(name),
            "gifts": m7s_plugin_live::gift_total(name),
        }))
    }

    fn action(&self, name: &str, action: &str, body: &Value) -> Result<Value, (u16, String)> {
        match action {
            "join" => {
                let user = require_user(body)?;
                if !m7s_plugin_live::join_room(name, user) {
                    return Err((409, "room full".to_string()));
                }
                Ok(json!({"kind":"live","name":name,"joined":user}))
            }
            "leave" => {
                let user = require_user(body)?;
                m7s_plugin_live::leave_room(name, user);
                Ok(json!({"kind":"live","name":name,"left":user}))
            }
            "chat" => {
                let user = require_user(body)?;
                let text = body["text"].as_str().unwrap_or("");
                let msg = m7s_plugin_live::send_chat(name, user, text)
                    .map_err(|e| (400, e.to_string()))?;
                Ok(json!({"kind":"live","name":name,"user":msg.user,"text":msg.text,"ts":msg.ts}))
            }
            "gift" => {
                let user = require_user(body)?;
                let gift = body["gift"].as_u64().unwrap_or(0) as u32;
                let count = body["count"].as_u64().unwrap_or(1) as u32;
                let total = m7s_plugin_live::send_gift(name, user, gift, count);
                Ok(json!({"kind":"live","name":name,"total":total}))
            }
            "seat" => {
                let user = require_user(body)?;
                let index = body["index"].as_u64().unwrap_or(0) as usize;
                let taken = m7s_plugin_live::take_seat(name, user, index);
                Ok(json!({"kind":"live","name":name,"taken":taken}))
            }
            "mute" => {
                let user = require_user(body)?;
                let muted = body["muted"].as_bool().unwrap_or(true);
                m7s_plugin_live::set_muted(name, user, muted);
                Ok(json!({"kind":"live","name":name,"muted":muted}))
            }
            "kick" => {
                let user = require_user(body)?;
                let removed = m7s_plugin_live::kick(name, user);
                Ok(json!({"kind":"live","name":name,"kicked":removed}))
            }
            _ => Err((404, "unknown live action".to_string())),
        }
    }
}

impl RoomApi for MeetingRooms {
    fn kind(&self) -> &'static str {
        "meeting"
    }

    fn list(&self) -> Vec<UnifiedRoom> {
        m7s_plugin_meeting::room_names()
            .into_iter()
            .map(|name| UnifiedRoom {
                kind: "meeting",
                members: m7s_plugin_meeting::members(&name),
                extra: json!({
                    "publishers": m7s_plugin_meeting::publishers(&name),
                    "stream": m7s_plugin_meeting::stream_for(&name),
                }),
                title: name.clone(),
                name,
            })
            .collect()
    }

    fn get(&self, name: &str) -> Option<Value> {
        Some(json!({
            "kind": "meeting",
            "name": name,
            "members": m7s_plugin_meeting::members(name),
            "publishers": m7s_plugin_meeting::publishers(name),
            "stream": m7s_plugin_meeting::stream_for(name),
        }))
    }

    fn action(&self, name: &str, action: &str, body: &Value) -> Result<Value, (u16, String)> {
        match action {
            "join" => {
                let user = require_user(body)?;
                m7s_plugin_meeting::join_room(name, user);
                Ok(json!({"kind":"meeting","name":name,"joined":user}))
            }
            "leave" => {
                let user = require_user(body)?;
                m7s_plugin_meeting::leave_room(name, user);
                Ok(json!({"kind":"meeting","name":name,"left":user}))
            }
            "mute" => {
                let user = require_user(body)?;
                let muted = body["muted"].as_bool().unwrap_or(true);
                m7s_plugin_meeting::set_muted(name, user, muted);
                Ok(json!({"kind":"meeting","name":name,"muted":muted}))
            }
            "hand" => {
                let user = require_user(body)?;
                let up = body["up"].as_bool().unwrap_or(true);
                m7s_plugin_meeting::raise_hand(name, user, up);
                Ok(json!({"kind":"meeting","name":name,"up":up}))
            }
            "kick" => {
                let user = require_user(body)?;
                m7s_plugin_meeting::kick(name, user);
                Ok(json!({"kind":"meeting","name":name,"kicked":user}))
            }
            _ => Err((404, "unknown meeting action".to_string())),
        }
    }
}

impl RoomApi for CustomerRooms {
    fn kind(&self) -> &'static str {
        "customer"
    }

    fn list(&self) -> Vec<UnifiedRoom> {
        let value = crate::customer_service::list_sessions();
        value["sessions"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|v| UnifiedRoom {
                        kind: "customer",
                        name: v["session_id"].as_str().unwrap_or("").to_string(),
                        title: v["title"].as_str().unwrap_or("").to_string(),
                        members: 1 + usize::from(v["agent_id"].is_string()),
                        extra: json!({
                            "status": v["status"],
                            "agent_id": v["agent_id"],
                            "rating": v["rating"],
                        }),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn get(&self, name: &str) -> Option<Value> {
        crate::customer_service::get_session(name)
    }

    fn action(&self, name: &str, action: &str, body: &Value) -> Result<Value, (u16, String)> {
        let inner = match action {
            "accept" => crate::customer_service::accept(body["agent_id"].as_str().unwrap_or("")),
            "reject" => crate::customer_service::reject(body["agent_id"].as_str().unwrap_or("")),
            "rate" => crate::customer_service::rate(
                name,
                body["rating"].as_u64().unwrap_or(0) as u8,
                body["comment"].as_str(),
            ),
            _ => return Err((404, "unknown customer action".to_string())),
        }?;
        Ok(json!({"kind":"customer","data":inner}))
    }
}

fn adapters() -> Vec<Box<dyn RoomApi>> {
    vec![
        Box::new(LiveRooms),
        Box::new(MeetingRooms),
        Box::new(CustomerRooms),
    ]
}

fn events() -> &'static tokio::sync::broadcast::Sender<String> {
    static EVENTS: std::sync::OnceLock<tokio::sync::broadcast::Sender<String>> =
        std::sync::OnceLock::new();
    EVENTS.get_or_init(|| tokio::sync::broadcast::channel(256).0)
}

/// Callback invoked for every successful room action.
pub type RoomCallback = std::sync::Arc<dyn Fn(&str, &str, &str, &Value) + Send + Sync>;

fn callbacks() -> &'static std::sync::Mutex<Vec<RoomCallback>> {
    static CALLBACKS: std::sync::OnceLock<std::sync::Mutex<Vec<RoomCallback>>> =
        std::sync::OnceLock::new();
    CALLBACKS.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// Register a process-wide room callback (idempotent for identical callers is
/// not attempted; the caller owns deduplication).
pub fn register_callback(callback: RoomCallback) {
    callbacks()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(callback);
}

pub fn callback_count() -> usize {
    callbacks().lock().unwrap_or_else(|e| e.into_inner()).len()
}

fn emit(event: Value) {
    let _ = events().send(event.to_string());
}

fn notify(kind: &str, name: &str, action: &str, data: &Value) {
    let list = callbacks().lock().unwrap_or_else(|e| e.into_inner());
    for callback in list.iter() {
        callback(kind, name, action, data);
    }
    drop(list);
}

fn webhooks() -> Vec<String> {
    std::env::var("M7S_ROOM_WEBHOOKS")
        .map(|v| {
            v.split([',', ';', ' '])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

async fn post_json(url: &str, body: &str) -> std::io::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let rest = url.strip_prefix("http://").unwrap_or(url);
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let mut stream = tokio::net::TcpStream::connect(authority).await?;
    let request = format!(
        "POST /{path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await?;
    stream.flush().await?;
    let mut buf = [0u8; 256];
    let _ = stream.read(&mut buf).await;
    Ok(())
}

fn forward_event(event: &Value) {
    let urls = webhooks();
    if urls.is_empty() {
        return;
    }
    let body = event.to_string();
    for url in urls {
        let body = body.clone();
        tokio::spawn(async move {
            let _ = post_json(&url, &body).await;
        });
    }
}

/// Re-publish an event received from a peer node into local Room WS clients.
pub fn publish_external(event: Value) {
    forward_event(&event);
    emit(event);
}

fn dispatch_event(kind: &str, name: &str, action: &str, data: &Value) {
    notify(kind, name, action, data);
    let event = json!({
        "type": "room_action",
        "kind": kind,
        "name": name,
        "action": action,
        "data": data,
    });
    forward_event(&event);
    emit(event);
}

/// Subscribe to unified room events for `/room/api/ws`.
pub fn subscribe() -> tokio::sync::broadcast::Receiver<String> {
    events().subscribe()
}

pub fn list() -> Value {
    let mut rooms = Vec::new();
    for adapter in adapters() {
        for room in adapter.list() {
            rooms.push(room_value(&room));
        }
    }
    json!({"rooms": rooms, "count": rooms.len()})
}

pub fn get(kind: &str, name: &str) -> Option<Value> {
    adapters()
        .into_iter()
        .find(|a| a.kind() == kind)
        .and_then(|a| a.get(name))
}

pub fn action(kind: &str, name: &str, action: &str, body: &Value) -> Result<Value, (u16, String)> {
    let result = adapters()
        .into_iter()
        .find(|a| a.kind() == kind)
        .ok_or((404, "unknown room kind".to_string()))?
        .action(name, action, body);
    if let Ok(value) = &result {
        dispatch_event(kind, name, action, value);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_event_broadcast() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut rx = subscribe();
            publish_external(json!({"type":"peer_event","kind":"live","name":"x"}));
            let msg = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
                .await
                .unwrap()
                .unwrap();
            assert!(msg.contains("peer_event"), "{msg}");
        });
    }

    #[test]
    fn adapters_dispatch_live_and_customer() {
        m7s_plugin_live::create_room("room-api-test", "t");
        let seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = seen.clone();
        register_callback(std::sync::Arc::new(move |_, _, _, _| {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        action("live", "room-api-test", "join", &json!({"user":"u1"})).unwrap();
        assert!(seen.load(std::sync::atomic::Ordering::SeqCst) >= 1);
        assert!(callback_count() >= 1);
        let info = get("live", "room-api-test").unwrap();
        assert_eq!(info["members"], 1);
        action(
            "live",
            "room-api-test",
            "chat",
            &json!({"user":"u1","text":"hi"}),
        )
        .unwrap();
        assert!(list()["count"].as_u64().unwrap() >= 1);
        let created =
            crate::customer_service::create_session(&json!({"title":"t","customer_id":"c-room"}))
                .unwrap();
        let id = created["session_id"].as_str().unwrap();
        assert!(get("customer", id).is_some());
    }
}
