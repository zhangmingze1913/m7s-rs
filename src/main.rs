use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::TcpListener;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::Config;
use m7s_rs::flv::FlvTag;
use m7s_rs::gb28181;
use m7s_rs::grpc;
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run, run_tls};
use m7s_rs::onvif;
use m7s_rs::quic_cluster;
use m7s_rs::record::RecordManager;
use m7s_rs::rtmp;
use m7s_rs::rtsp;
use m7s_rs::srt;
use m7s_rs::stream::StreamManager;
use m7s_rs::tls;
use m7s_rs::webrtc;
use m7s_rs::webtransport;
use m7s_rs::whip;

/// Optional jemalloc global allocator (Linux): `--features jemalloc` links the
/// system `libjemalloc` (apk add jemalloc jemalloc-dev). No extra crates and a
/// no-op on non-Linux targets; default builds keep the system/musl allocator.
#[cfg(all(feature = "jemalloc", target_os = "linux"))]
mod jemalloc_alloc {
    use std::alloc::{GlobalAlloc, Layout};

    #[link(name = "jemalloc")]
    unsafe extern "C" {
        fn malloc(size: usize) -> *mut u8;
        fn calloc(n: usize, size: usize) -> *mut u8;
        fn realloc(ptr: *mut u8, size: usize) -> *mut u8;
        fn free(ptr: *mut u8);
        fn posix_memalign(memptr: *mut *mut u8, align: usize, size: usize) -> i32;
    }

    pub struct Jemalloc;

    unsafe impl GlobalAlloc for Jemalloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let size = layout.size().max(1);
            if layout.align() <= 8 {
                return unsafe { malloc(size) };
            }
            let align = layout.align().max(std::mem::size_of::<*mut u8>());
            let mut p: *mut u8 = std::ptr::null_mut();
            if unsafe { posix_memalign(&mut p, align, size) } == 0 {
                p
            } else {
                std::ptr::null_mut()
            }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            let size = layout.size().max(1);
            if layout.align() <= 8 {
                return unsafe { calloc(1, size) };
            }
            let p = unsafe { self.alloc(layout) };
            if !p.is_null() {
                unsafe { std::ptr::write_bytes(p, 0, size) };
            }
            p
        }
        unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
            unsafe { free(ptr) };
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            if layout.align() <= 8 {
                return unsafe { realloc(ptr, new_size.max(1)) };
            }
            let np = unsafe {
                self.alloc(Layout::from_size_align_unchecked(
                    new_size.max(1),
                    layout.align(),
                ))
            };
            if !np.is_null() {
                unsafe {
                    std::ptr::copy_nonoverlapping(ptr, np, layout.size().min(new_size));
                    free(ptr);
                }
            }
            np
        }
    }
}

#[cfg(all(feature = "jemalloc", target_os = "linux"))]
#[global_allocator]
static GLOBAL_ALLOC: jemalloc_alloc::Jemalloc = jemalloc_alloc::Jemalloc;

#[derive(Debug, Parser)]
#[command(
    name = "m7s-rs",
    version,
    about = "Rust RTMP/HTTP-FLV server with Origin/Edge cluster"
)]
struct Cli {
    #[arg(short, long, default_value = "config/server.toml")]
    config: PathBuf,
    #[arg(long)]
    duration: Option<u64>,
    /// Push a synthetic H.264/AAC stream to live/test for load tests.
    #[arg(long)]
    demo: bool,
}

struct CtxEvents;

impl m7s_sdk::EventSink for CtxEvents {
    fn emit(&self, topic: &str, payload: &str) {
        m7s_rs::events::publish(topic, payload);
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(4)
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(cli.config, cli.duration, cli.demo)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("server error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

struct PlanRecorder {
    streams: std::sync::Arc<StreamManager>,
    hls: std::sync::Arc<HlsManager>,
}

impl m7s_plugin_crontab::Recorder for PlanRecorder {
    fn start(&self, stream_path: &str, record_type: &str, _file_path: &str) -> Option<u64> {
        let (app, name) = stream_path.split_once('/')?;
        Some(match record_type {
            "flv" => {
                m7s_rs::mp4::start_flv(self.streams.clone(), app.to_string(), name.to_string(), 60)
            }
            "hls" => m7s_rs::mp4::start_hls(self.hls.clone(), app.to_string(), name.to_string()),
            "mp4" => m7s_rs::mp4::start_mp4box(
                self.streams.clone(),
                app.to_string(),
                name.to_string(),
                60,
            ),
            _ => m7s_rs::mp4::start_fmp4(
                self.streams.clone(),
                app.to_string(),
                name.to_string(),
                60,
                true,
            ),
        })
    }

    fn stop(&self, id: u64) -> bool {
        m7s_rs::mp4::stop_job(id) || m7s_rs::mp4::stop_hls(id)
    }
}

async fn run(path: PathBuf, duration: Option<u64>, demo: bool) -> Result<()> {
    let cfg = Config::load(&path)?;
    m7s_rs::config::set_reload_path(path.clone());
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp_millis()
        .try_init()
        .ok();
    let workers = cfg.server.dispatcher_workers;
    m7s_rs::dispatcher::init_pool(workers);
    if let Ok(v) = std::env::var("M7S_WASM_HOT_RELOAD") {
        m7s_rs::wasm_plugin::start_watcher(v.parse().unwrap_or(5));
    }
    m7s_rs::webhook::start();
    m7s_rs::set_config(cfg.clone());
    m7s_rs::onvif_api::restore();
    let streams = StreamManager::new(cfg.server.gop_cache);
    m7s_rs::pull_proxy::restore(&streams);
    m7s_rs::push_proxy::restore(&streams);
    m7s_rs::alarms::restore();
    m7s_rs::tenant::restore();
    streams.restore_aliases();
    m7s_rs::alarms::spawn_rules(streams.clone());
    if cfg.server.idle_timeout > 0 {
        let idle_streams = streams.clone();
        let timeout_ms = cfg.server.idle_timeout.saturating_mul(1000);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(5));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                let removed = idle_streams.remove_idle(timeout_ms);
                if removed > 0 {
                    log::info!("removed {removed} idle stream(s)");
                }
            }
        });
    }
    let cluster = Cluster::new(cfg.cluster.clone(), streams.clone());
    let hls = HlsManager::new(streams.clone(), cfg.hls.clone());
    let recorder = RecordManager::new(streams.clone(), cfg.record.clone());
    m7s_rs::record::set_global(recorder.clone());
    let state = AppState {
        streams: streams.clone(),
        cluster,
        hls,
        node_id: cfg.cluster.node_id.clone(),
        api_token: cfg.auth.api_token.clone(),
    };
    m7s_plugin_crontab::set_recorder(std::sync::Arc::new(PlanRecorder {
        streams: state.streams.clone(),
        hls: state.hls.clone(),
    }));
    m7s_plugin_crontab::restore();
    tokio::spawn(m7s_plugin_crontab::scheduler_loop());
    let http_listener = bind_listener(&cfg.server.http_bind, cfg.server.backlog)?;
    let rtmp_listener = bind_listener(&cfg.server.rtmp_bind, cfg.server.backlog)?;
    let rtsp_listener = if cfg.rtsp.enabled {
        Some(bind_listener(&cfg.rtsp.bind, cfg.server.backlog)?)
    } else {
        None
    };
    let http_addr = http_listener.local_addr()?;
    let rtmp_addr = rtmp_listener.local_addr()?;
    let scheme = if cfg.tls.enabled { "https" } else { "http" };
    println!("HTTP/FLV : {scheme}://{http_addr}/flv/live/test.flv");
    println!("RTMP      : rtmp://{rtmp_addr}/live/test");
    println!("API       : {scheme}://{http_addr}/api/streams");
    if cfg.rtsp.enabled {
        println!("RTSP      : rtsp://{}/live/test", cfg.rtsp.bind);
    }
    println!(
        "cluster   : node={} advertise={}",
        cfg.cluster.node_id, cfg.cluster.advertise
    );

    let cfg_rtmp = cfg.clone();
    let tls_acceptor = if cfg.tls.enabled {
        Some(if cfg.tls.require_client_cert {
            tls::load_server_with_client_auth(
                std::path::Path::new(&cfg.tls.cert),
                std::path::Path::new(&cfg.tls.key),
                std::path::Path::new(&cfg.tls.client_ca),
            )?
        } else {
            tls::load_server(
                std::path::Path::new(&cfg.tls.cert),
                std::path::Path::new(&cfg.tls.key),
            )?
        })
    } else {
        None
    };
    if demo {
        let demo_streams = streams.clone();
        tokio::spawn(demo_source(demo_streams));
    }
    let rtmp_tls = if cfg.tls.rtmp {
        tls_acceptor.clone()
    } else {
        None
    };
    let rtmps_listener = if cfg.tls.enabled && cfg.tls.rtmp && !cfg.server.rtmps_bind.is_empty() {
        Some(bind_listener(&cfg.server.rtmps_bind, cfg.server.backlog)?)
    } else {
        None
    };
    if let Some(rtmps_listener) = rtmps_listener {
        println!(
            "RTMPS     : rtmps://{}/live/test",
            rtmps_listener.local_addr()?
        );
        let rtmps_acceptor = rtmp_tls.clone().context("RTMPS acceptor missing")?;
        let plain_streams = streams.clone();
        let plain_cfg = cfg_rtmp.clone();
        let plain_recorder = recorder.clone();
        m7s_rs::plugin_lifecycle::spawn("rtmp", async move {
            if let Err(e) = rtmp::run(rtmp_listener, plain_streams, plain_cfg, plain_recorder).await
            {
                log::error!("RTMP server stopped: {e:#}");
            }
        });
        m7s_rs::plugin_lifecycle::spawn("rtmp", async move {
            if let Err(e) =
                rtmp::run_tls(rtmps_listener, streams, cfg_rtmp, recorder, rtmps_acceptor).await
            {
                log::error!("RTMPS server stopped: {e:#}");
            }
        });
    } else {
        m7s_rs::plugin_lifecycle::spawn("rtmp", async move {
            let result = if let Some(acceptor) = rtmp_tls {
                rtmp::run_tls(rtmp_listener, streams, cfg_rtmp, recorder, acceptor).await
            } else {
                rtmp::run(rtmp_listener, streams, cfg_rtmp, recorder).await
            };
            if let Err(e) = result {
                log::error!("RTMP server stopped: {e:#}");
            }
        });
    }
    let mut ctx = m7s_sdk::EngineContext::new(
        &cfg.cluster.node_id,
        &format!("http://{}", cfg.server.http_bind),
        &format!("rtsp://{}", cfg.rtsp.bind),
    )
    .with_streams(state.streams.clone())
    .with_events(std::sync::Arc::new(CtxEvents))
    .with_http(std::sync::Arc::new(m7s_rs::http_client::HttpClientImpl));
    if let Some(db) = m7s_rs::meta_db::global() {
        ctx = ctx.with_meta(db.clone());
    }
    if cfg.gb28181.enabled {
        let state = gb28181::GbState::with_context(
            &cfg.gb28181.domain,
            &cfg.gb28181.password,
            cfg.gb28181.media_port,
            ctx.clone(),
        );
        state.set_media_range(&cfg.gb28181.media_port_range);
        m7s_rs::set_gb_state(state.clone());
        if cfg.gb28181.transport.eq_ignore_ascii_case("tls") {
            let acceptor = tls_acceptor
                .clone()
                .ok_or_else(|| anyhow::anyhow!("gb28181 TLS requires tls.enabled and cert/key"))?;
            let listener = tokio::net::TcpListener::bind(&cfg.gb28181.bind).await?;
            println!("GB28181 SIP/TLS: {}", listener.local_addr()?);
            let sip_state = state.clone();
            m7s_rs::plugin_lifecycle::spawn("gb28181", async move {
                loop {
                    let Ok((stream, peer)) = listener.accept().await else {
                        break;
                    };
                    let acceptor = acceptor.clone();
                    let sip_state = sip_state.clone();
                    tokio::spawn(async move {
                        match acceptor.accept(stream).await {
                            Ok(tls) => {
                                if let Err(e) = gb28181::handle_stream(tls, sip_state).await {
                                    log::warn!("GB28181 SIP/TLS {peer}: {e:#}");
                                }
                            }
                            Err(e) => log::warn!("GB28181 TLS handshake {peer}: {e}"),
                        }
                    });
                }
            });
        } else if cfg.gb28181.transport.eq_ignore_ascii_case("tcp") {
            let listener = tokio::net::TcpListener::bind(&cfg.gb28181.bind).await?;
            println!("GB28181 SIP/TCP: {}", listener.local_addr()?);
            let sip_state = state.clone();
            m7s_rs::plugin_lifecycle::spawn("gb28181", async move {
                if let Err(e) = gb28181::run_tcp(listener, sip_state).await {
                    log::error!("GB28181 SIP/TCP stopped: {e:#}");
                }
            });
        } else {
            let socket = tokio::net::UdpSocket::bind(&cfg.gb28181.bind).await?;
            println!("GB28181 SIP: {}", socket.local_addr()?);
            let sip_state = state.clone();
            m7s_rs::plugin_lifecycle::spawn("gb28181", async move {
                if let Err(e) = gb28181::run(socket, sip_state).await {
                    log::error!("GB28181 stopped: {e:#}");
                }
            });
        }
        let media =
            tokio::net::UdpSocket::bind(format!("0.0.0.0:{}", cfg.gb28181.media_port)).await?;
        let media_state = state.clone();
        m7s_rs::plugin_lifecycle::spawn("gb28181", async move {
            if let Err(e) = gb28181::run_media(media, media_state).await {
                log::error!("GB28181 media stopped: {e:#}");
            }
        });
        for platform in &cfg.gb28181.platforms {
            if platform.id.is_empty() || platform.ip.is_empty() {
                continue;
            }
            let params = gb28181::platform::PlatformParams {
                id: platform.id.clone(),
                ip: platform.ip.clone(),
                port: platform.port,
                domain: if platform.domain.is_empty() {
                    cfg.gb28181.domain.clone()
                } else {
                    platform.domain.clone()
                },
                username: if platform.username.is_empty() {
                    platform.id.clone()
                } else {
                    platform.username.clone()
                },
                password: if platform.password.is_empty() {
                    cfg.gb28181.password.clone()
                } else {
                    platform.password.clone()
                },
                expires: platform.expires.max(60),
            };
            tokio::spawn(gb28181::platform::run(params));
        }
    }
    if let Some(listener) = rtsp_listener {
        if cfg.rtsp.enabled {
            // SAFETY: startup is still single-threaded; the RTSP server reads
            // these when SETUP allocates UDP ports.
            unsafe {
                std::env::set_var("M7S_RTSP_UDP_PORT_MIN", cfg.rtsp.udp_port_min.to_string());
                std::env::set_var("M7S_RTSP_UDP_PORT_MAX", cfg.rtsp.udp_port_max.to_string());
            }
        }
        let rtsp_ctx = ctx.clone();
        m7s_rs::plugin_lifecycle::spawn("rtsp", async move {
            if let Err(e) = rtsp::run_with_context(listener, rtsp_ctx).await {
                log::error!("RTSP server stopped: {e:#}");
            }
        });
    }
    let whep_listener = bind_listener(&cfg.webrtc.whep_bind, cfg.server.backlog)?;

    if cfg.webrtc.enabled
        && m7s_rs::plugins::enabled("webrtc-whep")
        && m7s_rs::license::premium_allowed()
    {
        if !cfg.webrtc.public_ip.is_empty() {
            // SAFETY: startup is still single-threaded here; this is set before
            // any WHEP request task can read it.
            unsafe { std::env::set_var("M7S_WEBRTC_PUBLIC_IP", &cfg.webrtc.public_ip) };
        }
        if !cfg.webrtc.cors_origins.is_empty() {
            // SAFETY: startup-only environment setup.
            unsafe { std::env::set_var("M7S_WEBRTC_CORS_ORIGIN", &cfg.webrtc.cors_origins[0]) };
        }
        if !cfg.webrtc.turn_url.is_empty() {
            // SAFETY: startup-only environment setup.
            unsafe {
                std::env::set_var("M7S_TURN_URL", &cfg.webrtc.turn_url);
                std::env::set_var("M7S_TURN_USER", &cfg.webrtc.turn_user);
                std::env::set_var("M7S_TURN_PASS", &cfg.webrtc.turn_pass);
            }
        }
        // SAFETY: startup-only environment setup.
        unsafe {
            std::env::set_var(
                "M7S_WEBRTC_NACK_BUFFER",
                cfg.webrtc.nack_buffer_size.to_string(),
            );
            std::env::set_var(
                "M7S_WEBRTC_PLI_INTERVAL",
                cfg.webrtc.pli_interval.to_string(),
            );
        }
        if let Some(rest) = cfg.webrtc.port_range.strip_prefix("udp:")
            && let Some((min, max)) = rest.split_once('-')
            && let (Ok(min), Ok(max)) = (min.trim().parse::<u16>(), max.trim().parse::<u16>())
        {
            // SAFETY: same startup-only environment setup as above.
            unsafe {
                std::env::set_var("M7S_WEBRTC_UDP_PORT_MIN", min.to_string());
                std::env::set_var("M7S_WEBRTC_UDP_PORT_MAX", max.to_string());
            }
        }
        let whep_ctx = ctx.clone();
        m7s_rs::plugin_lifecycle::spawn("webrtc", async move {
            if let Err(e) = webrtc::run_with_context(whep_listener, whep_ctx).await {
                log::error!("WHEP server stopped: {e:#}");
            }
        });
    } else {
        drop(whep_listener);
    }
    let whip_listener = bind_listener(&cfg.webrtc.whip_bind, cfg.server.backlog)?;

    if cfg.webrtc.enabled
        && m7s_rs::plugins::enabled("webrtc-whip")
        && m7s_rs::license::premium_allowed()
    {
        let whip_ctx = ctx.clone();
        m7s_rs::plugin_lifecycle::spawn("webrtc", async move {
            if let Err(e) = whip::run_with_context(whip_listener, whip_ctx).await {
                log::error!("WHIP server stopped: {e:#}");
            }
        });
    } else {
        drop(whip_listener);
    }
    let onvif_listener = bind_listener("0.0.0.0:8083", cfg.server.backlog)?;
    if m7s_rs::plugins::enabled("onvif") && m7s_rs::license::premium_allowed() {
        m7s_rs::plugin_lifecycle::spawn("onvif", async move {
            if let Err(e) = onvif::run(onvif_listener).await {
                log::error!("ONVIF server stopped: {e:#}");
            }
        });
        m7s_rs::plugin_lifecycle::spawn("onvif", async move {
            if let Err(e) = onvif::discovery().await {
                log::error!("ONVIF discovery stopped: {e:#}");
            }
        });
    } else {
        drop(onvif_listener);
    }
    let quic_streams = state.streams.clone();
    let quic_advertise = cfg.cluster.advertise.clone();
    if m7s_rs::plugins::enabled("cluster-quic") && m7s_rs::license::cluster_allowed() {
        m7s_rs::plugin_lifecycle::spawn("cluster", async move {
            if let Err(e) = quic_cluster::run(quic_streams, quic_advertise).await {
                log::error!("QUIC cluster stopped: {e:#}");
            }
        });
    }
    if cfg.webtransport.enabled
        && m7s_rs::plugins::enabled("webtransport")
        && m7s_rs::license::premium_allowed()
    {
        if !cfg.webtransport.cert_file.is_empty() {
            // SAFETY: startup is still single-threaded; tasks read these later.
            unsafe { std::env::set_var("M7S_WEBTRANSPORT_CERT", &cfg.webtransport.cert_file) };
        }
        if !cfg.webtransport.key_file.is_empty() {
            // SAFETY: same as above.
            unsafe { std::env::set_var("M7S_WEBTRANSPORT_KEY", &cfg.webtransport.key_file) };
        }
        // SAFETY: startup-only environment setup.
        unsafe {
            std::env::set_var(
                "M7S_WEBTRANSPORT_MAX_STREAMS",
                cfg.webtransport.max_streams.to_string(),
            );
            std::env::set_var(
                "M7S_WEBTRANSPORT_IDLE_TIMEOUT",
                cfg.webtransport.idle_timeout.to_string(),
            );
        }
        let wt_addr = cfg.webtransport.listen.clone();
        let wt_ctx = ctx.clone();
        m7s_rs::plugin_lifecycle::spawn("webtransport", async move {
            if let Err(e) = webtransport::run_with_context(&wt_addr, wt_ctx).await {
                log::error!("WebTransport stopped: {e:#}");
            }
        });
    }
    if cfg.srt.enabled && m7s_rs::plugins::enabled("srt") && m7s_rs::license::premium_allowed() {
        if !cfg.srt.passphrase.is_empty() {
            // SAFETY: startup is still single-threaded; the SRT listener reads
            // this before accepting connections.
            unsafe { std::env::set_var("M7S_SRT_PASSPHRASE", &cfg.srt.passphrase) };
        }
        // SAFETY: startup-only environment setup.
        unsafe {
            std::env::set_var("M7S_SRT_LATENCY_MS", cfg.srt.latency_ms.to_string());
        }
        let srt_addr = cfg.srt.listen.clone();
        let srt_ctx = ctx.clone();
        m7s_rs::plugin_lifecycle::spawn("srt", async move {
            if let Err(e) = srt::run_with_context(&srt_addr, srt_ctx).await {
                log::error!("SRT server stopped: {e:#}");
            }
        });
    }
    if m7s_rs::plugins::enabled("grpc") {
        let grpc_listener = bind_listener("0.0.0.0:50051", cfg.server.backlog)?;
        let grpc_ctx = ctx.clone();
        let grpc_tls = if cfg.tls.enabled && cfg.tls.grpc {
            tls_acceptor.clone()
        } else {
            None
        };
        m7s_rs::plugin_lifecycle::spawn("grpc", async move {
            let result = if let Some(acceptor) = grpc_tls {
                grpc::run_tls_with_context(grpc_listener, grpc_ctx, acceptor).await
            } else {
                grpc::run_with_context(grpc_listener, grpc_ctx).await
            };
            if let Err(e) = result {
                log::error!("gRPC stopped: {e:#}");
            }
        });
    }
    let state_http = state.clone();
    m7s_rs::plugin_lifecycle::spawn("http", async move {
        let result = match tls_acceptor {
            Some(acceptor) => run_tls(http_listener, state_http, acceptor).await,
            None => http_run(http_listener, state_http).await,
        };
        if let Err(e) = result {
            log::error!("HTTP server stopped: {e:#}");
        }
    });

    let started = tokio::time::Instant::now();
    let deadline = duration.map(|s| started + Duration::from_secs(s));
    loop {
        if let Some(deadline) = deadline {
            if tokio::time::Instant::now() >= deadline {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    m7s_rs::transcode::cleanup();
    m7s_rs::rtp_forward::cleanup();
    m7s_rs::rtp_ps::stop_all();
    m7s_rs::stress_api::stop_all();
    println!("m7s-rs stopped");
    let _ = state.streams.count();
    Ok(())
}

fn bind_listener(addr: &str, backlog: u32) -> Result<TcpListener> {
    let sa: std::net::SocketAddr = addr.parse()?;
    let socket = Socket::new(Domain::for_address(sa), Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&sa.into())?;
    socket.listen(backlog.min(i32::MAX as u32) as i32)?;
    socket.set_nonblocking(true)?;
    Ok(TcpListener::from_std(socket.into())?)
}

async fn demo_source(streams: Arc<StreamManager>) {
    let stream = streams.get_or_create("live", "test");
    let config = vec![
        0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e, 0x01, 0x00, 0x03,
        0x68, 0xce, 0x06, 0xe2,
    ];
    let mut seq = vec![0x17, 0, 0, 0, 0];
    seq.extend_from_slice(&config);
    stream.push(Arc::new(FlvTag::new(9, 0, seq)));
    stream.push(Arc::new(FlvTag::new(8, 0, vec![0xaf, 0, 0x12, 0x10])));
    let mut ts = 0u32;
    let mut frame = 0u32;
    loop {
        let key = frame % 25 == 0;
        let payload = vec![if key { 0x65 } else { 0x41 }, 1, 2, 3];
        let mut data = vec![if key { 0x17 } else { 0x27 }, 1, 0, 0, 0, 0, 0, 0, 0x04];
        data.extend_from_slice(&payload);
        stream.push(Arc::new(FlvTag::new(9, ts, data)));
        stream.push(Arc::new(FlvTag::new(8, ts, vec![0xaf, 1, 1, 2, 3])));
        ts = ts.wrapping_add(40);
        frame = frame.wrapping_add(1);
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}
