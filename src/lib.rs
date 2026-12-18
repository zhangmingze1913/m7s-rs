pub mod alarms;
pub mod alerts;
pub mod audit;
pub mod auth;
pub mod batchv2;
pub mod cluster;
pub mod config;
pub mod customer_service;
pub mod dispatcher;
pub mod dynamic;
pub mod events;
pub mod flv;
pub mod fmp4;
pub mod gb28181;
pub mod gb_compat;
pub mod grpc;
pub mod hls;
pub mod http;
pub mod http_client;
pub mod http_flv;
pub mod http_v6;
pub mod license;
pub mod license_server;
pub mod media;
pub mod meta_db;
pub mod mp4;
pub mod mp4_demux;
pub mod mysql_users;
pub mod onvif;
pub mod onvif_api;
pub mod onvif_pull;
pub mod plugin_lifecycle;
pub mod plugin_market;
pub mod plugins;
pub mod proc_stats;
pub mod pull_proxy;
pub mod push_proxy;
pub mod quic_cluster;
pub mod record;
pub mod recording;
pub mod ring;
pub mod room_api;
pub mod room_mix;
pub mod room_ws;
pub mod rtmp;
pub mod rtp_forward;
pub mod rtp_ps;
pub mod rtp_replay;
pub mod rtsp;
pub mod rtsp_pull;
pub mod secret;
pub mod signed_auth;
pub mod snap;
pub mod srt;
pub mod srt_proxy;
pub mod stream;
pub mod stress_api;
pub mod webhook;

static CONFIG: std::sync::OnceLock<std::sync::RwLock<Option<crate::config::Config>>> =
    std::sync::OnceLock::new();

pub fn set_config(cfg: crate::config::Config) {
    let lock = CONFIG.get_or_init(|| std::sync::RwLock::new(None));
    *lock.write().unwrap_or_else(|e| e.into_inner()) = Some(cfg);
}

pub fn replace_config(cfg: crate::config::Config) {
    let lock = CONFIG.get_or_init(|| std::sync::RwLock::new(None));
    *lock.write().unwrap_or_else(|e| e.into_inner()) = Some(cfg);
}

/// Clone of the currently active configuration (if initialized).
pub fn current_config() -> Option<crate::config::Config> {
    CONFIG
        .get()
        .and_then(|l| l.read().unwrap_or_else(|e| e.into_inner()).clone())
}

pub fn config_value() -> serde_json::Value {
    let mut v = CONFIG
        .get()
        .and_then(|l| l.read().unwrap_or_else(|e| e.into_inner()).clone())
        .and_then(|c| serde_json::to_value(c).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    for path in [
        ["auth", "api_token"],
        ["auth", "publish_key"],
        ["gb28181", "password"],
        ["hls", "key"],
    ] {
        if let Some(obj) = v.get_mut(path[0]).and_then(|v| v.as_object_mut()) {
            if obj
                .get(path[1])
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty())
            {
                obj.insert(path[1].to_string(), serde_json::json!("***"));
            }
        }
    }
    v
}

pub fn config_yaml() -> String {
    serde_yaml::to_string(&config_value()).unwrap_or_default()
}

static GB_STATE: std::sync::OnceLock<std::sync::Arc<gb28181::GbState>> = std::sync::OnceLock::new();

pub fn set_gb_state(state: std::sync::Arc<gb28181::GbState>) {
    let _ = GB_STATE.set(state);
}

pub fn gb_state() -> Option<&'static std::sync::Arc<gb28181::GbState>> {
    GB_STATE.get()
}
pub mod tcpdump;
pub mod tenant;
pub mod time;
pub mod tls;
pub mod transcode;
pub mod ts;
pub mod users;
pub mod wasm_plugin;
pub mod webrtc;
pub mod webtransport;
pub mod whip;

pub use config::Config;
pub use flv::FlvTag;
pub use stream::StreamManager;
