//! ONVIF device registry and operations exposed through the admin API.

use serde::Serialize;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Serialize)]
pub struct OnvifDevice {
    pub endpoint: String,
    pub user: String,
    #[serde(skip)]
    pub password: String,
    pub added: u64,
}

static DEVICES: OnceLock<Mutex<Vec<OnvifDevice>>> = OnceLock::new();

fn store() -> &'static Mutex<Vec<OnvifDevice>> {
    DEVICES.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn add(endpoint: &str, user: &str, password: &str) -> bool {
    if endpoint.is_empty() {
        return false;
    }
    let mut list = store().lock().unwrap_or_else(|e| e.into_inner());
    if list.iter().any(|d| d.endpoint == endpoint) {
        return false;
    }
    if let Some(db) = crate::meta_db::global() {
        let _ = db.upsert_onvif(endpoint, user, &crate::secret::encrypt(password));
    }
    list.push(OnvifDevice {
        endpoint: endpoint.to_string(),
        user: user.to_string(),
        password: password.to_string(),
        added: crate::time::now_ms() as u64,
    });
    true
}

pub fn remove(endpoint: &str) -> bool {
    let mut list = store().lock().unwrap_or_else(|e| e.into_inner());
    let n = list.len();
    list.retain(|d| d.endpoint != endpoint);
    if let Some(db) = crate::meta_db::global() {
        let _ = db.delete_onvif(endpoint);
    }
    n != list.len()
}

pub fn list() -> Vec<OnvifDevice> {
    store().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn parse_profiles(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for chunk in xml.split("<trt:Profiles").skip(1) {
        let token = chunk
            .split_once("token=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(t, _)| t.to_string())
            .unwrap_or_default();
        if token.is_empty() {
            continue;
        }
        let name = chunk
            .split_once("<tt:Name>")
            .and_then(|(_, rest)| rest.split_once("</tt:Name>"))
            .map(|(n, _)| n.trim().to_string())
            .unwrap_or_else(|| token.clone());
        out.push((token, name));
    }
    out
}

pub fn client(endpoint: &str) -> Option<m7s_plugin_onvif::client::OnvifClient> {
    let list = store().lock().unwrap_or_else(|e| e.into_inner());
    let d = list.iter().find(|d| d.endpoint == endpoint)?;
    Some(m7s_plugin_onvif::client::OnvifClient::new(endpoint).with_auth(&d.user, &d.password))
}
pub fn restore() {
    let Some(db) = crate::meta_db::global() else {
        return;
    };
    let Ok(rows) = db.list_onvif() else {
        return;
    };
    let mut list = store().lock().unwrap_or_else(|e| e.into_inner());
    for (endpoint, user, password) in rows {
        if list.iter().any(|d| d.endpoint == endpoint) {
            continue;
        }
        list.push(OnvifDevice {
            endpoint,
            user,
            password: crate::secret::decrypt(&password),
            added: crate::time::now_ms() as u64,
        });
    }
}
