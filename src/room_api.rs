//! Unified Room API over the live, meeting and customer-service registries.

use serde_json::{Value, json};

pub fn list() -> Value {
    let mut rooms = Vec::new();
    for info in m7s_plugin_live::room_infos_list() {
        rooms.push(json!({
            "kind": "live",
            "name": info.name,
            "title": info.title,
            "closed": info.closed,
            "members": m7s_plugin_live::members(&info.name),
            "seats": m7s_plugin_live::seats(&info.name),
        }));
    }
    for name in m7s_plugin_meeting::room_names() {
        rooms.push(json!({
            "kind": "meeting",
            "name": name,
            "members": m7s_plugin_meeting::members(&name),
            "publishers": m7s_plugin_meeting::publishers(&name),
            "stream": m7s_plugin_meeting::stream_for(&name),
        }));
    }
    let customer = crate::customer_service::list_sessions();
    json!({"rooms": rooms, "count": rooms.len(), "customer_sessions": customer["count"]})
}

pub fn get(kind: &str, name: &str) -> Option<Value> {
    match kind {
        "live" => {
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
        "meeting" => Some(json!({
            "kind": "meeting",
            "name": name,
            "members": m7s_plugin_meeting::members(name),
            "publishers": m7s_plugin_meeting::publishers(name),
            "stream": m7s_plugin_meeting::stream_for(name),
        })),
        "customer" => crate::customer_service::get_session(name),
        _ => None,
    }
}

pub fn action(kind: &str, name: &str, action: &str, body: &Value) -> Result<Value, (u16, String)> {
    match (kind, action) {
        ("live", "join") => {
            let user = body["user"].as_str().unwrap_or("");
            if user.is_empty() {
                return Err((400, "user required".to_string()));
            }
            if !m7s_plugin_live::join_room(name, user) {
                return Err((409, "room full".to_string()));
            }
            Ok(json!({"kind": kind, "name": name, "joined": user}))
        }
        ("live", "leave") => {
            let user = body["user"].as_str().unwrap_or("");
            m7s_plugin_live::leave_room(name, user);
            Ok(json!({"kind": kind, "name": name, "left": user}))
        }
        ("live", "chat") => {
            let user = body["user"].as_str().unwrap_or("");
            let text = body["text"].as_str().unwrap_or("");
            let msg =
                m7s_plugin_live::send_chat(name, user, text).map_err(|e| (400, e.to_string()))?;
            Ok(
                json!({"kind": kind, "name": name, "user": msg.user, "text": msg.text, "ts": msg.ts}),
            )
        }
        ("live", "gift") => {
            let user = body["user"].as_str().unwrap_or("");
            let gift = body["gift"].as_u64().unwrap_or(0) as u32;
            let count = body["count"].as_u64().unwrap_or(1) as u32;
            let total = m7s_plugin_live::send_gift(name, user, gift, count);
            Ok(json!({"kind": kind, "name": name, "total": total}))
        }
        ("live", "seat") => {
            let user = body["user"].as_str().unwrap_or("");
            let index = body["index"].as_u64().unwrap_or(0) as usize;
            let taken = m7s_plugin_live::take_seat(name, user, index);
            Ok(json!({"kind": kind, "name": name, "taken": taken}))
        }
        ("live", "mute") => {
            let user = body["user"].as_str().unwrap_or("");
            let muted = body["muted"].as_bool().unwrap_or(true);
            m7s_plugin_live::set_muted(name, user, muted);
            Ok(json!({"kind": kind, "name": name, "muted": muted}))
        }
        ("live", "kick") => {
            let user = body["user"].as_str().unwrap_or("");
            let removed = m7s_plugin_live::kick(name, user);
            Ok(json!({"kind": kind, "name": name, "kicked": removed}))
        }
        ("meeting", "join") => {
            let user = body["user"].as_str().unwrap_or("");
            m7s_plugin_meeting::join_room(name, user);
            Ok(json!({"kind": kind, "name": name, "joined": user}))
        }
        ("meeting", "leave") => {
            let user = body["user"].as_str().unwrap_or("");
            m7s_plugin_meeting::leave_room(name, user);
            Ok(json!({"kind": kind, "name": name, "left": user}))
        }
        ("meeting", "mute") => {
            let user = body["user"].as_str().unwrap_or("");
            let muted = body["muted"].as_bool().unwrap_or(true);
            m7s_plugin_meeting::set_muted(name, user, muted);
            Ok(json!({"kind": kind, "name": name, "muted": muted}))
        }
        ("meeting", "hand") => {
            let user = body["user"].as_str().unwrap_or("");
            let up = body["up"].as_bool().unwrap_or(true);
            m7s_plugin_meeting::raise_hand(name, user, up);
            Ok(json!({"kind": kind, "name": name, "up": up}))
        }
        ("meeting", "kick") => {
            let user = body["user"].as_str().unwrap_or("");
            m7s_plugin_meeting::kick(name, user);
            Ok(json!({"kind": kind, "name": name, "kicked": user}))
        }
        ("customer", "accept") => {
            let agent = body["agent_id"].as_str().unwrap_or("");
            crate::customer_service::accept(agent).map(|v| json!({"kind": kind, "data": v}))
        }
        ("customer", "reject") => {
            let agent = body["agent_id"].as_str().unwrap_or("");
            crate::customer_service::reject(agent).map(|v| json!({"kind": kind, "data": v}))
        }
        ("customer", "rate") => {
            let rating = body["rating"].as_u64().unwrap_or(0) as u8;
            let comment = body["comment"].as_str();
            crate::customer_service::rate(name, rating, comment)
                .map(|v| json!({"kind": kind, "data": v}))
        }
        (_, _) => Err((404, "unknown room action".to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_room_actions_flow_through_room_api() {
        m7s_plugin_live::create_room("room-api-test", "t");
        action("live", "room-api-test", "join", &json!({"user":"u1"})).unwrap();
        let info = get("live", "room-api-test").unwrap();
        assert_eq!(info["members"], 1);
        action(
            "live",
            "room-api-test",
            "chat",
            &json!({"user":"u1","text":"hi"}),
        )
        .unwrap();
        let list = list();
        assert!(list["count"].as_u64().unwrap() >= 1);
    }
}
