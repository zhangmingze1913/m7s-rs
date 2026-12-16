use std::path::Path;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: ServerConfig,
    pub tls: TlsConfig,
    pub hls: HlsConfig,
    pub rtmp: RtmpConfig,
    pub rtsp: RtspConfig,
    pub srt: SrtConfig,
    pub webrtc: WebrtcConfig,
    pub webtransport: WebtransportConfig,
    pub gb28181: Gb28181Config,
    pub record: RecordConfig,
    pub cluster: ClusterConfig,
    pub auth: AuthConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RtmpConfig {
    pub enabled: bool,
    /// Outgoing/ingest chunk size advertised after connect (1-65536).
    pub chunk_size: usize,
}

impl Default for RtmpConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            chunk_size: 4096,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SrtConfig {
    pub enabled: bool,
    pub listen: String,
    /// AES passphrase (10-79 chars); empty disables encryption.
    pub passphrase: String,
    /// SRT receive latency in milliseconds.
    pub latency_ms: u32,
}

impl Default for SrtConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            listen: "0.0.0.0:6000".to_string(),
            passphrase: String::new(),
            latency_ms: 120,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebrtcConfig {
    pub enabled: bool,
    pub whep_bind: String,
    pub whip_bind: String,
    /// `udp:MIN-MAX` ICE port range; empty keeps ephemeral defaults.
    pub port_range: String,
    /// Public IP written into server candidates; empty keeps loopback.
    pub public_ip: String,
    /// CORS origin for WHEP/WHIP; first entry used.
    pub cors_origins: Vec<String>,
    /// TURN/STUN server (comma separated URLs) and credentials.
    pub turn_url: String,
    pub turn_user: String,
    pub turn_pass: String,
    /// NACK retransmission buffer; rounded up to a power of two (64..32768).
    pub nack_buffer_size: usize,
    /// Server-initiated PLI keyframe request interval in seconds; 0 disables.
    pub pli_interval: u64,
}

impl Default for WebrtcConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            whep_bind: "0.0.0.0:8081".to_string(),
            whip_bind: "0.0.0.0:8082".to_string(),
            port_range: "udp:9000-9100".to_string(),
            public_ip: String::new(),
            cors_origins: vec!["*".to_string()],
            turn_url: String::new(),
            turn_user: String::new(),
            turn_pass: String::new(),
            nack_buffer_size: 200,
            pli_interval: 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebtransportConfig {
    pub enabled: bool,
    pub listen: String,
    /// Empty falls back to the plugin's default test certificate.
    pub cert_file: String,
    pub key_file: String,
    /// Maximum concurrent bidirectional streams per session.
    pub max_streams: u32,
    /// Session idle timeout in seconds; 0 disables.
    pub idle_timeout: u64,
    /// Reserved for origin checks when upstream exposes headers.
    pub allowed_origins: Vec<String>,
}

impl Default for WebtransportConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            listen: "0.0.0.0:4443".to_string(),
            cert_file: String::new(),
            key_file: String::new(),
            max_streams: 100,
            idle_timeout: 30,
            allowed_origins: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TlsConfig {
    pub enabled: bool,
    pub rtmp: bool,
    /// Serve gRPC over TLS when `tls.enabled` is also true.
    pub grpc: bool,
    pub cert: String,
    pub key: String,
    pub require_client_cert: bool,
    pub client_ca: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HlsConfig {
    pub enabled: bool,
    pub segment_secs: u64,
    pub max_segments: usize,
    pub encrypt: bool,
    pub key: String,
    /// Write TS segments to disk; required for DVR.
    pub write_to_disk: bool,
    pub output_dir: String,
    /// Extra seconds retained beyond the live tail for `_HLS_rewind=YES`.
    pub dvr_window: u64,
    /// LL-HLS part target in milliseconds (used by `_HLS_msn` playlists).
    pub ll_part_ms: u64,
    /// Configured multivariant masters (`master` = "app/stream").
    pub abr: Vec<AbrConfig>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AbrConfig {
    pub master: String,
    pub renditions: Vec<AbrRendition>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AbrRendition {
    pub path: String,
    pub bandwidth: u32,
    pub resolution: String,
    pub codecs: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RecordConfig {
    pub enabled: bool,
    pub dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    pub http_bind: String,
    pub rtmp_bind: String,
    /// Optional separate RTMPS listener; empty keeps RTMP/RTMPS on `rtmp_bind`.
    pub rtmps_bind: String,
    /// Maximum cached FLV tags per stream (GOP cache).
    pub gop_cache: usize,
    /// Remove streams with no subscribers after this many seconds; 0 disables.
    pub idle_timeout: u64,
    /// Subscribe-before-publish wait (Monibuca WaitQueue semantics): HTTP-FLV /
    /// WS-FLV / HLS requests for a missing stream wait up to this many seconds
    /// for a publisher to appear before returning 404/redirect. 0 disables.
    pub wait_timeout: u64,
    /// Sharded dispatcher workers; 0 = auto (one per CPU core, capped at 16),
    /// N = exact worker count (1 = single-threaded fan-out).
    pub dispatcher_workers: usize,
    pub backlog: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClusterConfig {
    pub enabled: bool,
    pub node_id: String,
    /// HTTP control-plane address advertised to peers.
    pub advertise: String,
    pub seeds: Vec<String>,
    /// Redirect missing FLV/HLS streams to their shard owner.
    pub shard_redirect: bool,
    pub heartbeat_secs: u64,
    pub relay_timeout_secs: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthConfig {
    /// Empty = accept all publishers. Otherwise `?key=` or `stream?key=`.
    pub publish_key: String,
    /// Empty = no token required for `/api/*` and `/cluster/api/*`.
    pub api_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RtspConfig {
    pub enabled: bool,
    pub bind: String,
    pub udp_port_min: u16,
    pub udp_port_max: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gb28181Config {
    pub enabled: bool,
    /// udp (default) or tcp (inbound SIP only).
    pub transport: String,
    pub bind: String,
    pub domain: String,
    pub password: String,
    pub media_port: u16,
    /// Optional media port range such as `30000-30100`; empty keeps one port.
    pub media_port_range: String,
    /// Upper-level platforms this server registers to as a subordinate.
    pub platforms: Vec<GbPlatformConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GbPlatformConfig {
    pub id: String,
    pub ip: String,
    pub port: u16,
    pub domain: String,
    pub username: String,
    pub password: String,
    pub expires: u64,
}

impl Default for GbPlatformConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            ip: String::new(),
            port: 5060,
            domain: String::new(),
            username: String::new(),
            password: String::new(),
            expires: 3600,
        }
    }
}

impl Default for Gb28181Config {
    fn default() -> Self {
        Self {
            enabled: false,
            transport: "udp".to_string(),
            bind: "0.0.0.0:5060".to_string(),
            domain: "3402000000".to_string(),
            password: String::new(),
            media_port: 30000,
            media_port_range: String::new(),
            platforms: Vec::new(),
        }
    }
}

impl Default for RtspConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            bind: "0.0.0.0:8554".to_string(),
            udp_port_min: 10_000,
            udp_port_max: 20_000,
        }
    }
}

impl Default for HlsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            segment_secs: 4,
            max_segments: 6,
            encrypt: false,
            key: String::new(),
            write_to_disk: false,
            output_dir: "./hls".to_string(),
            dvr_window: 0,
            ll_part_ms: 500,
            abr: Vec::new(),
        }
    }
}

impl Default for TlsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            rtmp: false,
            grpc: false,
            cert: "config/cert.pem".to_string(),
            key: "config/key.pem".to_string(),
            require_client_cert: false,
            client_ca: "config/client-ca.pem".to_string(),
        }
    }
}

impl Default for RecordConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            dir: "../data/record".to_string(),
        }
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            http_bind: "0.0.0.0:8180".to_string(),
            rtmp_bind: "0.0.0.0:1935".to_string(),
            rtmps_bind: String::new(),
            gop_cache: 256,
            idle_timeout: 30,
            wait_timeout: 0,
            dispatcher_workers: 0,
            backlog: 4096,
        }
    }
}

impl Default for ClusterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            node_id: "node-1".to_string(),
            advertise: "127.0.0.1:8180".to_string(),
            seeds: Vec::new(),
            shard_redirect: false,
            heartbeat_secs: 5,
            relay_timeout_secs: 10,
        }
    }
}

/// Minimal Formily-compatible JSON schema for the admin config editor.
pub fn schema() -> serde_json::Value {
    fn field<T: Into<serde_json::Value> + serde::Serialize>(
        kind: &str,
        default: T,
    ) -> serde_json::Value {
        serde_json::json!({"type": kind, "default": default})
    }
    serde_json::json!({
        "type": "object",
        "properties": {
            "server": {
                "type": "object",
                "properties": {
                    "http_bind": field("string", "0.0.0.0:8180"),
                    "rtmp_bind": field("string", "0.0.0.0:1935"),
                    "rtmps_bind": field("string", "0.0.0.0:1936"),
                    "backlog": field("number", 1024),
                    "gop_cache": field("number", 256),
                "idle_timeout": field("number", 30),
                "wait_timeout": field("number", 0),
                "dispatcher_workers": field("number", 0)
                }
            },
            "rtmp": {"type": "object", "properties": {
                "enabled": field("boolean", true),
                "chunk_size": field("number", 4096)
            }},
            "rtsp": {"type": "object", "properties": {
                "enabled": field("boolean", true),
                "bind": field("string", "0.0.0.0:8554")
            }},
            "srt": {"type": "object", "properties": {
                "enabled": field("boolean", true),
                "listen": field("string", "0.0.0.0:6000"),
                "latency_ms": field("number", 120)
            }},
            "webrtc": {"type": "object", "properties": {
                "public_ip": field("string", "127.0.0.1"),
                "port_range": field("string", ""),
                "nack_buffer_size": field("number", 512),
                "pli_interval": field("number", 2)
            }},
            "hls": {"type": "object", "properties": {
                "output_dir": field("string", "data/hls"),
                "segment_secs": field("number", 2),
                "write_to_disk": field("boolean", true),
                "dvr_window": field("number", 6)
            }},
            "record": {"type": "object", "properties": {
                "enabled": field("boolean", false),
                "dir": field("string", "data/record")
            }},
            "cluster": {"type": "object", "properties": {
                "enabled": field("boolean", false),
                "node_id": field("string", "origin-1"),
                "advertise": field("string", "127.0.0.1:8180")
            }},
            "gb28181": {"type": "object", "properties": {
                "enabled": field("boolean", false),
                "transport": field("string", "udp"),
                "bind": field("string", "0.0.0.0:5060"),
                "domain": field("string", "3402000000"),
                "media_port": field("number", 30000),
                "media_port_range": field("string", "")
            }}
        }
    })
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let mut cfg: Config = m7s_config::load(path)?;
        cfg.apply_env();
        cfg.validate()?;
        Ok(cfg)
    }

    /// Environment overrides (Monibuca-style layered config subset).
    /// Explicit env vars win over the TOML file.
    pub fn apply_env(&mut self) {
        fn s(name: &str) -> Option<String> {
            std::env::var(name).ok().filter(|v| !v.is_empty())
        }
        fn b(name: &str) -> Option<bool> {
            s(name).map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        }
        fn n<T: std::str::FromStr>(name: &str) -> Option<T> {
            s(name).and_then(|v| v.parse().ok())
        }
        if let Some(v) = s("M7S_HTTP_BIND") {
            self.server.http_bind = v;
        }
        if let Some(v) = s("M7S_RTMP_BIND") {
            self.server.rtmp_bind = v;
        }
        if let Some(v) = s("M7S_IDLE_TIMEOUT").and_then(|v| v.parse().ok()) {
            self.server.idle_timeout = v;
        }
        if let Some(v) = n("M7S_WAIT_TIMEOUT") {
            self.server.wait_timeout = v;
        }
        if let Some(v) = n("M7S_DISPATCHER_WORKERS") {
            self.server.dispatcher_workers = v;
        }
        if let Some(v) = s("M7S_RTMPS_BIND") {
            self.server.rtmps_bind = v;
        }
        if let Some(v) = n("M7S_BACKLOG") {
            self.server.backlog = v;
        }
        if let Some(v) = s("M7S_GB_MEDIA_PORTS") {
            self.gb28181.media_port_range = v;
        }
        if let Some(v) = b("M7S_GB28181_ENABLED") {
            self.gb28181.enabled = v;
        }
        if let Some(v) = n("M7S_GOP_CACHE") {
            self.server.gop_cache = v;
        }
        if let Some(v) = b("M7S_RTMP_ENABLED") {
            self.rtmp.enabled = v;
        }
        if let Some(v) = n("M7S_RTMP_CHUNK_SIZE") {
            self.rtmp.chunk_size = v;
        }
        if let Some(v) = b("M7S_RTSP_ENABLED") {
            self.rtsp.enabled = v;
        }
        if let Some(v) = s("M7S_RTSP_BIND") {
            self.rtsp.bind = v;
        }
        if let Some(v) = b("M7S_SRT_ENABLED") {
            self.srt.enabled = v;
        }
        if let Some(v) = s("M7S_SRT_LISTEN") {
            self.srt.listen = v;
        }
        if let Some(v) = s("M7S_SRT_PASSPHRASE") {
            self.srt.passphrase = v;
        }
        if let Some(v) = n("M7S_SRT_LATENCY_MS") {
            self.srt.latency_ms = v;
        }
        if let Some(v) = s("M7S_WEBRTC_PUBLIC_IP") {
            self.webrtc.public_ip = v;
        }
        if let Some(v) = s("M7S_WEBRTC_PORT_RANGE") {
            self.webrtc.port_range = v;
        }
        if let Some(v) = n("M7S_WEBRTC_NACK_BUFFER") {
            self.webrtc.nack_buffer_size = v;
        }
        if let Some(v) = n("M7S_WEBRTC_PLI_INTERVAL") {
            self.webrtc.pli_interval = v;
        }
        if let Some(v) = s("M7S_HLS_OUTPUT_DIR") {
            self.hls.output_dir = v;
        }
        if let Some(v) = n("M7S_HLS_SEGMENT_SECS") {
            self.hls.segment_secs = v;
        }
        if let Some(v) = b("M7S_HLS_WRITE_TO_DISK") {
            self.hls.write_to_disk = v;
        }
        if let Some(v) = n("M7S_HLS_DVR_WINDOW") {
            self.hls.dvr_window = v;
        }
        if let Some(v) = b("M7S_RECORD_ENABLED") {
            self.record.enabled = v;
        }
        if let Some(v) = s("M7S_RECORD_DIR") {
            self.record.dir = v;
        }
        if let Some(v) = b("M7S_CLUSTER_ENABLED") {
            self.cluster.enabled = v;
        }
        if let Some(v) = s("M7S_NODE_ID") {
            self.cluster.node_id = v;
        }
        if let Some(v) = s("M7S_CLUSTER_ADVERTISE") {
            self.cluster.advertise = v;
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self
            .server
            .http_bind
            .parse::<std::net::SocketAddr>()
            .is_err()
        {
            bail!("server.http_bind must be host:port");
        }
        if self
            .server
            .rtmp_bind
            .parse::<std::net::SocketAddr>()
            .is_err()
        {
            bail!("server.rtmp_bind must be host:port");
        }
        if self.server.gop_cache == 0 {
            bail!("server.gop_cache must be > 0");
        }
        if self.cluster.enabled {
            if self.cluster.node_id.trim().is_empty() {
                bail!("cluster.node_id is required");
            }
            if self
                .cluster
                .advertise
                .parse::<std::net::SocketAddr>()
                .is_err()
            {
                bail!("cluster.advertise must be host:port");
            }
            if self.cluster.heartbeat_secs == 0 {
                bail!("cluster.heartbeat_secs must be > 0");
            }
        }
        Ok(())
    }
}

static RELOAD_PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Remember the loaded config path so the admin API can hot-reload it.
pub fn set_reload_path(path: impl Into<std::path::PathBuf>) {
    let _ = RELOAD_PATH.set(path.into());
}

/// Re-read and validate the startup config file.
pub fn reload() -> Result<Config> {
    let path = RELOAD_PATH
        .get()
        .ok_or_else(|| anyhow::anyhow!("config path not registered"))?;
    Config::load(path)
}

/// Path registered at startup, used by the admin config update API.
pub fn reload_path() -> Option<std::path::PathBuf> {
    RELOAD_PATH.get().cloned()
}

/// Persist the current config back to the startup path.
pub fn save(cfg: &Config) -> Result<()> {
    let path = RELOAD_PATH
        .get()
        .ok_or_else(|| anyhow::anyhow!("config path not registered"))?;
    let text = toml::to_string(cfg)?;
    std::fs::write(path, text)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_valid() {
        Config::default().validate().unwrap();
    }

    #[test]
    fn env_overrides_win() {
        unsafe {
            std::env::set_var("M7S_HTTP_BIND", "127.0.0.1:18888");
            std::env::set_var("M7S_RTMP_CHUNK_SIZE", "8192");
            std::env::set_var("M7S_RECORD_ENABLED", "true");
            std::env::set_var("M7S_HLS_SEGMENT_SECS", "6");
            std::env::set_var("M7S_CLUSTER_ENABLED", "true");
            std::env::set_var("M7S_NODE_ID", "env-node");
            std::env::set_var("M7S_CLUSTER_ADVERTISE", "127.0.0.1:18888");
        }
        let mut cfg = Config::default();
        cfg.apply_env();
        unsafe {
            std::env::remove_var("M7S_HTTP_BIND");
            std::env::remove_var("M7S_RTMP_CHUNK_SIZE");
            std::env::remove_var("M7S_RECORD_ENABLED");
            std::env::remove_var("M7S_HLS_SEGMENT_SECS");
            std::env::remove_var("M7S_CLUSTER_ENABLED");
            std::env::remove_var("M7S_NODE_ID");
            std::env::remove_var("M7S_CLUSTER_ADVERTISE");
        }
        assert_eq!(cfg.server.http_bind, "127.0.0.1:18888");
        assert_eq!(cfg.rtmp.chunk_size, 8192);
        assert!(cfg.record.enabled);
        assert_eq!(cfg.hls.segment_secs, 6);
        assert!(cfg.cluster.enabled);
        assert_eq!(cfg.cluster.node_id, "env-node");
        assert_eq!(cfg.cluster.advertise, "127.0.0.1:18888");
        cfg.validate().unwrap();
    }

    #[test]
    fn schema_covers_main_sections() {
        let schema = schema();
        for section in [
            "server", "rtmp", "rtsp", "srt", "webrtc", "hls", "record", "gb28181",
        ] {
            assert!(
                schema["properties"][section]["properties"].is_object(),
                "missing {section}"
            );
        }
        assert_eq!(
            schema["properties"]["rtmp"]["properties"]["chunk_size"]["type"],
            "number"
        );
    }

    #[test]
    fn bad_bind() {
        let cfg = Config {
            server: ServerConfig {
                http_bind: "bad".to_string(),
                ..ServerConfig::default()
            },
            ..Config::default()
        };
        assert!(cfg.validate().is_err());
    }
}
