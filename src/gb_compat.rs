//! In-memory GB28181 management compatibility models (platforms, groups,
//! presets, alarms, channel overrides) used by the Apifox v5 API aliases.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};

#[derive(Default)]
struct State {
    platforms: HashMap<String, Value>,
    groups: HashMap<u64, Value>,
    presets: HashMap<String, Vec<Value>>,
    alarms: HashMap<String, Vec<Value>>,
    channels: HashMap<String, Value>,
    next_group: u64,
    next_id: u64,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::default()))
}

fn next_id(s: &mut State) -> u64 {
    s.next_id += 1;
    s.next_id
}

pub fn platforms() -> Vec<Value> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    let mut list: Vec<Value> = s.platforms.values().cloned().collect();
    list.sort_by_key(|v| v["id"].as_str().unwrap_or("").to_string());
    list
}

pub fn add_platform(mut v: Value) -> Value {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let id = v["id"].as_str().unwrap_or("").to_string();
    let id = if id.is_empty() {
        next_id(&mut s).to_string()
    } else {
        id
    };
    v["id"] = json!(id);
    s.platforms.insert(id.clone(), v.clone());
    v
}

pub fn update_platform(v: Value) -> Option<Value> {
    let id = v["id"].as_str().unwrap_or("").to_string();
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    if !s.platforms.contains_key(&id) {
        return None;
    }
    s.platforms.insert(id, v.clone());
    Some(v)
}

pub fn add_platform_channel(platform: &str, mut v: Value) -> Value {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let id = v["id"].as_str().unwrap_or("").to_string();
    let id = if id.is_empty() {
        next_id(&mut s).to_string()
    } else {
        id
    };
    let key = format!("{platform}/channels");
    let list = s
        .platforms
        .entry(platform.to_string())
        .or_insert_with(|| json!({"id":platform,"channels":[]}));
    if !list["channels"].is_array() {
        list["channels"] = json!([]);
    }
    v["id"] = json!(id);
    if let Some(arr) = list["channels"].as_array_mut() {
        arr.push(v.clone());
    }
    let _ = key;
    v
}

pub fn platform_channels(platform: &str) -> Vec<Value> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.platforms
        .get(platform)
        .and_then(|v| v["channels"].as_array())
        .cloned()
        .unwrap_or_default()
}

pub fn groups(parent: Option<u64>) -> Vec<Value> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    let mut list: Vec<Value> = s
        .groups
        .values()
        .filter(|v| parent.is_none_or(|p| v["parentId"].as_u64() == Some(p)))
        .cloned()
        .collect();
    list.sort_by_key(|v| v["id"].as_u64().unwrap_or(0));
    list
}

pub fn add_group(v: Value) -> Value {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.next_group += 1;
    let id = s.next_group;
    let mut out = v;
    out["id"] = json!(id);
    if !out["channels"].is_array() {
        out["channels"] = json!([]);
    }
    s.groups.insert(id, out.clone());
    out
}

pub fn update_group(v: Value) -> Option<Value> {
    let id = v["id"].as_u64().unwrap_or(0);
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let g = s.groups.get_mut(&id)?;
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            g[k] = val.clone();
        }
    }
    Some(g.clone())
}

pub fn delete_group(id: u64) -> bool {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.groups.remove(&id).is_some()
}

pub fn group_channels(id: u64) -> Vec<Value> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.groups
        .get(&id)
        .and_then(|v| v["channels"].as_array())
        .cloned()
        .unwrap_or_default()
}

pub fn add_group_channel(id: u64, v: Value) -> bool {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(g) = s.groups.get_mut(&id) else {
        return false;
    };
    if !g["channels"].is_array() {
        g["channels"] = json!([]);
    }
    if let Some(arr) = g["channels"].as_array_mut() {
        arr.push(v);
    }
    true
}

fn preset_key(device: &str, channel: &str) -> String {
    format!("{device}/{channel}")
}

pub fn presets(device: &str, channel: &str) -> Vec<Value> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.presets
        .get(&preset_key(device, channel))
        .cloned()
        .unwrap_or_default()
}

pub fn add_preset(device: &str, channel: &str, mut v: Value) -> Value {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let key = preset_key(device, channel);
    let list = s.presets.entry(key).or_default();
    let index = v["presetId"]
        .as_u64()
        .or_else(|| v["index"].as_u64())
        .unwrap_or(1);
    v["presetId"] = json!(index);
    if let Some(existing) = list
        .iter_mut()
        .find(|p| p["presetId"].as_u64() == Some(index))
    {
        *existing = v.clone();
    } else {
        list.push(v.clone());
    }
    v
}

pub fn delete_preset(device: &str, channel: &str, index: u64) -> bool {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let Some(list) = s.presets.get_mut(&preset_key(device, channel)) else {
        return false;
    };
    let before = list.len();
    list.retain(|p| p["presetId"].as_u64() != Some(index));
    list.len() != before
}

pub fn add_alarm(device: &str, v: Value) -> Value {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let list = s.alarms.entry(device.to_string()).or_default();
    list.push(v.clone());
    v
}

pub fn alarms(device: &str) -> Vec<Value> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.alarms.get(device).cloned().unwrap_or_default()
}

pub fn channels() -> Vec<Value> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    let mut list: Vec<Value> = s.channels.values().cloned().collect();
    list.sort_by_key(|v| v["id"].as_str().unwrap_or("").to_string());
    list
}

pub fn channel(id: &str) -> Option<Value> {
    let s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.channels.get(id).cloned()
}

pub fn upsert_channel(mut v: Value) -> Value {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    let id = v["id"].as_str().unwrap_or("").to_string();
    let id = if id.is_empty() {
        next_id(&mut s).to_string()
    } else {
        id
    };
    v["id"] = json!(id);
    s.channels.insert(id, v.clone());
    v
}

pub fn delete_channel(id: &str) -> bool {
    let mut s = state().lock().unwrap_or_else(|e| e.into_inner());
    s.channels.remove(id).is_some()
}
