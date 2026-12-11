//! ONVIF device registry and operations exposed through the admin API.

use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Serialize)]
pub struct OnvifDevice {
    pub endpoint: String,
    pub user: String,
    #[serde(skip)]
    pub password: String,
    pub added: u64,
}

static DEVICES: OnceLock<Mutex<Vec<OnvifDevice>>> = OnceLock::new();
static STATUS: OnceLock<Mutex<HashMap<String, (String, u64)>>> = OnceLock::new();

fn store() -> &'static Mutex<Vec<OnvifDevice>> {
    DEVICES.get_or_init(|| Mutex::new(Vec::new()))
}

fn status_store() -> &'static Mutex<HashMap<String, (String, u64)>> {
    STATUS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn record_status(endpoint: &str, status: &str) {
    let now = crate::time::now_ms().max(0) as u64;
    status_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(endpoint.to_string(), (status.to_string(), now));
    if let Some(db) = crate::meta_db::global() {
        let _ = db.upsert_onvif_status(endpoint, status, now);
    }
}

pub fn statuses() -> HashMap<String, (String, u64)> {
    status_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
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
    capability_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(endpoint);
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

/// Raw ONVIF PTZ SOAP call (V6-compatible preset endpoints).
pub async fn ptz_soap(endpoint: &str, body: &str) -> Result<String, String> {
    let Some(client) = client(endpoint) else {
        return Err("device not registered".to_string());
    };
    client
        .call(&m7s_plugin_onvif::client::envelope(body))
        .await
        .map_err(|e| e.to_string())
}

pub fn ptz_presets_body(profile: &str) -> String {
    format!("<tptz:GetPresets><tptz:ProfileToken>{profile}</tptz:ProfileToken></tptz:GetPresets>")
}

pub fn ptz_goto_body(profile: &str, preset: &str) -> String {
    format!(
        "<tptz:GotoPreset><tptz:ProfileToken>{profile}</tptz:ProfileToken><tptz:PresetToken>{preset}</tptz:PresetToken></tptz:GotoPreset>"
    )
}

pub fn ptz_remove_body(profile: &str, preset: &str) -> String {
    format!(
        "<tptz:RemovePreset><tptz:ProfileToken>{profile}</tptz:ProfileToken><tptz:PresetToken>{preset}</tptz:PresetToken></tptz:RemovePreset>"
    )
}

pub fn ptz_set_body(profile: &str, name: &str) -> String {
    format!(
        "<tptz:SetPreset><tptz:ProfileToken>{profile}</tptz:ProfileToken><tptz:PresetName>{name}</tptz:PresetName></tptz:SetPreset>"
    )
}

fn capability_cache() -> &'static Mutex<HashMap<String, (Instant, String)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, String)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn capability_ttl() -> Duration {
    let secs = std::env::var("M7S_ONVIF_CACHE_TTL")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60);
    Duration::from_secs(secs)
}

/// Cached ONVIF capabilities (default TTL 60 s, `M7S_ONVIF_CACHE_TTL`).
pub async fn capability(endpoint: &str) -> Result<String, String> {
    {
        let cache = capability_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, xml)) = cache.get(endpoint)
            && at.elapsed() < capability_ttl()
        {
            return Ok(xml.clone());
        }
    }
    let xml = ptz_soap(endpoint, "<tds:GetCapabilities/>").await?;
    capability_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(endpoint.to_string(), (Instant::now(), xml.clone()));
    Ok(xml)
}

/// Parse `GetServices` XML into `(namespace, xaddr)` pairs.
pub fn parse_services(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<tds:Service>") {
        rest = &rest[pos + "<tds:Service>".len()..];
        let Some(end) = rest.find("</tds:Service>") else {
            break;
        };
        let block = &rest[..end];
        let ns = block
            .split_once("<tds:Namespace>")
            .and_then(|(_, r)| r.split_once("</tds:Namespace>"))
            .map(|(v, _)| v.trim().to_string())
            .unwrap_or_default();
        let addr = block
            .split_once("<tds:XAddr>")
            .and_then(|(_, r)| r.split_once("</tds:XAddr>"))
            .map(|(v, _)| v.trim().to_string())
            .unwrap_or_default();
        if !addr.is_empty() {
            out.push((ns, addr));
        }
        rest = &rest[end + "</tds:Service>".len()..];
    }
    out
}

pub async fn services(endpoint: &str) -> Result<String, String> {
    ptz_soap(endpoint, "<tds:GetServices/>").await
}

/// Derive the ONVIF imaging service URL from the device service URL.
pub fn imaging_service_url(endpoint: &str) -> String {
    match endpoint.rsplit_once('/') {
        Some((base, _)) => format!("{base}/imaging_service"),
        None => format!("{endpoint}/onvif/imaging_service"),
    }
}

pub async fn imaging_get(endpoint: &str, service_url: &str, token: &str) -> Result<String, String> {
    let Some(client) = client(endpoint) else {
        return Err("device not registered".to_string());
    };
    let body = format!(
        "<timg:GetImagingSettings><timg:VideoSourceToken>{token}</timg:VideoSourceToken></timg:GetImagingSettings>"
    );
    client
        .call_to(
            service_url,
            &m7s_plugin_onvif::client::imaging_envelope(&body),
        )
        .await
        .map_err(|e| e.to_string())
}

pub async fn imaging_set(
    endpoint: &str,
    service_url: &str,
    token: &str,
    settings_xml: &str,
) -> Result<String, String> {
    let Some(client) = client(endpoint) else {
        return Err("device not registered".to_string());
    };
    let body = format!(
        "<timg:SetImagingSettings><timg:VideoSourceToken>{token}</timg:VideoSourceToken><timg:ImagingSettings>{settings_xml}</timg:ImagingSettings></timg:SetImagingSettings>"
    );
    client
        .call_to(
            service_url,
            &m7s_plugin_onvif::client::imaging_envelope(&body),
        )
        .await
        .map_err(|e| e.to_string())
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
    if let Ok(rows) = db.list_onvif_status() {
        let mut status = status_store().lock().unwrap_or_else(|e| e.into_inner());
        for (endpoint, value, last_seen) in rows {
            status.insert(endpoint, (value, last_seen));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_cache_ttl() {
        capability_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert("cam1".to_string(), (Instant::now(), "<xml/>".to_string()));
        {
            let cache = capability_cache().lock().unwrap_or_else(|e| e.into_inner());
            let (at, xml) = cache.get("cam1").unwrap();
            assert!(at.elapsed() < capability_ttl());
            assert_eq!(xml, "<xml/>");
        }
        capability_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove("cam1");
    }

    #[test]
    fn status_recording() {
        record_status("http://status-test", "online");
        assert_eq!(
            statuses().get("http://status-test").map(|v| v.0.as_str()),
            Some("online")
        );
    }

    #[test]
    fn imaging_url_derivation() {
        assert_eq!(
            imaging_service_url("http://cam/onvif/device_service"),
            "http://cam/onvif/imaging_service"
        );
    }

    #[test]
    fn parses_services_xml() {
        let xml = "<tds:GetServicesResponse><tds:Service><tds:Namespace>http://www.onvif.org/ver10/media/wsdl</tds:Namespace><tds:XAddr>http://cam/onvif/media_service</tds:XAddr></tds:Service><tds:Service><tds:Namespace>http://www.onvif.org/ver20/imaging/wsdl</tds:Namespace><tds:XAddr>http://cam/onvif/imaging_service</tds:XAddr></tds:Service></tds:GetServicesResponse>";
        let list = parse_services(xml);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].0, "http://www.onvif.org/ver10/media/wsdl");
        assert_eq!(list[1].1, "http://cam/onvif/imaging_service");
    }
}
