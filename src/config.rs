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
            listen: "0.0.0.0:9000".to_string(),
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
    pub bind: String,
    pub domain: String,
    pub password: String,
    pub media_port: u16,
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
            bind: "0.0.0.0:5060".to_string(),
            domain: "3402000000".to_string(),
            password: String::new(),
            media_port: 30000,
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
            gop_cache: 500,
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

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let cfg: Config = m7s_config::load(path)?;
        cfg.validate()?;
        Ok(cfg)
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
