//! Built-in plugin registry.
//!
//! Monibuca-style plugins are compile-time modules in this build. The list
//! below is the 26-plugin P6 scope; each entry maps to a real module.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Default)]
struct Lifecycle {
    enabled: bool,
    started_at: i64,
    stopped_at: i64,
    restarts: u64,
}

fn lifecycle_map() -> &'static Mutex<HashMap<String, Lifecycle>> {
    static MAP: OnceLock<Mutex<HashMap<String, Lifecycle>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lifecycle_of(name: &str, enabled: bool) -> Lifecycle {
    let mut map = lifecycle_map().lock().unwrap_or_else(|e| e.into_inner());
    map.entry(name.to_string())
        .or_insert_with(|| Lifecycle {
            enabled,
            started_at: if enabled { now_ms() } else { 0 },
            stopped_at: 0,
            restarts: 0,
        })
        .clone()
}

fn touch(name: &str, enabled: bool) {
    let mut map = lifecycle_map().lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.entry(name.to_string()).or_default();
    if entry.enabled == enabled {
        return;
    }
    if enabled {
        entry.started_at = now_ms();
        entry.restarts = entry.restarts.saturating_add(1);
    } else {
        entry.stopped_at = now_ms();
    }
    entry.enabled = enabled;
}

fn lifecycle_json(name: &str, enabled: bool) -> Value {
    let state = lifecycle_of(name, enabled);
    json!({
        "state": if state.enabled { "running" } else { "stopped" },
        "started_at": state.started_at,
        "stopped_at": state.stopped_at,
        "restarts": state.restarts,
    })
}

fn config_path() -> std::path::PathBuf {
    std::env::var("M7S_PLUGIN_CONFIG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("data/plugins.json"))
}

fn load_disabled(path: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
}

fn save_disabled(path: &std::path::Path, list: &[String]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(list).unwrap_or_default())
}

pub fn enabled(name: &str) -> bool {
    // ONVIF has no TOML section; allow the environment to switch its listener
    // off for minimal deployments and benchmark runs.
    if name.eq_ignore_ascii_case("onvif") {
        if let Ok(v) = std::env::var("M7S_ONVIF_ENABLED") {
            if v == "0" || v.eq_ignore_ascii_case("false") {
                return false;
            }
        }
    }
    let disabled = std::env::var("M7S_PLUGINS_DISABLED").unwrap_or_default();
    if load_disabled(&config_path())
        .iter()
        .any(|n| n.eq_ignore_ascii_case(name))
    {
        return false;
    }
    !disabled
        .split(',')
        .map(str::trim)
        .any(|n| !n.is_empty() && n.eq_ignore_ascii_case(name))
}

pub fn set_enabled(name: &str, enabled: bool) -> Result<Vec<String>, String> {
    let path = config_path();
    let mut list = load_disabled(&path);
    list.retain(|n| !n.eq_ignore_ascii_case(name));
    if !enabled {
        list.push(name.to_string());
    }
    save_disabled(&path, &list).map_err(|e| e.to_string())?;
    if !enabled {
        crate::plugin_lifecycle::stop(name);
    }
    touch(name, enabled);
    Ok(list)
}

pub fn list() -> Value {
    let disabled = std::env::var("M7S_PLUGINS_DISABLED").unwrap_or_default();
    let file_disabled = load_disabled(&config_path());
    let is_disabled = |name: &str| {
        file_disabled.iter().any(|n| {
            n.eq_ignore_ascii_case(name)
                || (name.starts_with("onvif") && n.eq_ignore_ascii_case("onvif"))
        }) || disabled.split(',').map(str::trim).any(|n| {
            !n.is_empty()
                && (n.eq_ignore_ascii_case(name)
                    || (name.starts_with("onvif") && n.eq_ignore_ascii_case("onvif")))
        })
    };
    let plugins = [
        ("alsa", "ALSA audio capture", "m7s-plugin-alsa"),
        ("cluster", "Origin/Edge cluster relay", "m7s-plugin-cluster"),
        ("crontab", "Interval/scheduled tasks", "m7s-plugin-crontab"),
        ("crypto", "AES/HMAC media helpers", "m7s-plugin-crypto"),
        (
            "debug",
            "Process and stream debug snapshots",
            "m7s-plugin-debug",
        ),
        ("flv", "FLV mux/demux", "m7s-plugin-flv"),
        ("gb28181", "GB28181 SIP and PS/RTP", "m7s-plugin-gb28181"),
        ("hls", "HLS segmenter and playlist", "m7s-plugin-hls"),
        ("homekit", "HomeKit accessory bridge", "m7s-plugin-homekit"),
        ("live", "Live rooms and seats", "m7s-plugin-live"),
        ("logrotate", "Log rotation", "m7s-plugin-logrotate"),
        (
            "meeting",
            "Meeting rooms and playback",
            "m7s-plugin-meeting",
        ),
        ("mix", "Stream mixing", "m7s-plugin-mix"),
        ("mp4", "MP4 recording and muxing", "m7s-plugin-mp4"),
        ("onvif", "ONVIF device/media/discovery", "m7s-plugin-onvif"),
        ("report", "Usage and health reporting", "m7s-plugin-report"),
        ("rtmp", "RTMP ingest and chunk/AMF0", "m7s-plugin-rtmp"),
        ("rtsp", "RTSP/RTP/RTCP", "m7s-plugin-rtsp"),
        ("sei", "SEI metadata", "m7s-plugin-sei"),
        ("snap", "JPEG snapshots", "m7s-plugin-snap"),
        ("srt", "SRT listener and TS demux", "m7s-plugin-srt"),
        ("test", "Test pattern source", "m7s-plugin-test"),
        ("transcode", "Transcoding bridge", "m7s-plugin-transcode"),
        ("v4l2", "V4L2 camera capture", "m7s-plugin-v4l2"),
        ("webrtc", "WebRTC WHIP/WHEP", "m7s-plugin-webrtc"),
        (
            "webtransport",
            "WebTransport QUIC/HTTP3",
            "m7s-plugin-webtransport",
        ),
    ];
    let mut registry = m7s_sdk::Registry::new();
    for (name, desc, module) in plugins {
        let mut spec = m7s_sdk::PluginSpec::new(name, desc, module);
        spec.enabled = !is_disabled(name);
        registry.register(spec);
    }
    let helpers = [
        "alsa",
        "crontab",
        "crypto",
        "debug",
        "flv",
        "homekit",
        "logrotate",
        "mp4",
        "report",
        "test",
        "v4l2",
    ];
    let plugins: Vec<Value> = registry
        .list()
        .iter()
        .map(|spec| {
            json!({
                "name": spec.name,
                "description": spec.description,
                "module": spec.module,
                "status": if spec.enabled { "enabled" } else { "disabled" },
                "capability": if helpers.iter().any(|h| *h == spec.name) { "helper" } else { "full" },
                "lifecycle": lifecycle_json(&spec.name, spec.enabled),
            })
        })
        .collect();
    json!({ "count": plugins.len(), "plugins": plugins })
}

#[cfg(test)]
mod tests {
    #[test]
    fn registry_has_26() {
        let value = super::list();
        assert_eq!(value["count"], 26);
        assert_eq!(value["plugins"].as_array().unwrap().len(), 26);
        assert_eq!(value["plugins"][0]["lifecycle"]["state"], "running");
    }

    #[test]
    fn config_roundtrip() {
        let path =
            std::path::PathBuf::from(format!("target/m7s-plugins-{}.json", std::process::id()));
        super::save_disabled(&path, &["srt".to_string()]).unwrap();
        assert_eq!(super::load_disabled(&path), vec!["srt".to_string()]);
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod enabled_file_tests {
    use super::*;

    #[test]
    fn toggle_affects_enabled() {
        let path =
            std::env::temp_dir().join(format!("m7s-plugin-enabled-{}.json", std::process::id()));
        unsafe { std::env::set_var("M7S_PLUGIN_CONFIG", &path) };
        set_enabled("hls", false).unwrap();
        assert!(!enabled("hls"));
        set_enabled("hls", true).unwrap();
        assert!(enabled("hls"));
        unsafe { std::env::remove_var("M7S_PLUGIN_CONFIG") };
        let _ = std::fs::remove_file(path);
    }
}
