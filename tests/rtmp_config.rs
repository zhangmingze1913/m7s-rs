use m7s_rs::config::Config;

#[test]
fn rtmp_config_defaults_and_chunk_bounds() {
    let cfg = Config::default();
    assert!(cfg.rtmp.enabled);
    assert_eq!(cfg.rtmp.chunk_size, 4096);
    assert!(cfg.server.rtmps_bind.is_empty());
    assert_eq!(cfg.server.gop_cache, 256);
    assert_eq!(cfg.server.idle_timeout, 30);
    assert_eq!(cfg.server.dispatcher_workers, 0);

    assert_eq!(m7s_plugin_rtmp::server::chunk_size(), 4096);
    m7s_plugin_rtmp::server::set_chunk_size(0);
    assert_eq!(m7s_plugin_rtmp::server::chunk_size(), 1);
    m7s_plugin_rtmp::server::set_chunk_size(usize::MAX);
    assert_eq!(m7s_plugin_rtmp::server::chunk_size(), 65536);
    m7s_plugin_rtmp::server::set_chunk_size(2048);
    assert_eq!(m7s_plugin_rtmp::server::chunk_size(), 2048);

    assert_eq!(cfg.srt.listen, "0.0.0.0:6000");
    assert!(cfg.srt.passphrase.is_empty());
    assert_eq!(cfg.srt.latency_ms, 120);
    assert_eq!(cfg.webrtc.whep_bind, "0.0.0.0:8081");
    assert_eq!(cfg.webrtc.whip_bind, "0.0.0.0:8082");
    assert_eq!(cfg.webrtc.port_range, "udp:9000-9100");
    assert_eq!(cfg.webrtc.cors_origins, vec!["*".to_string()]);
    assert!(cfg.webrtc.turn_url.is_empty());
    assert_eq!(cfg.webrtc.nack_buffer_size, 200);
    assert_eq!(cfg.webrtc.pli_interval, 2);
    assert_eq!(cfg.webtransport.listen, "0.0.0.0:4443");
    assert_eq!(cfg.webtransport.max_streams, 100);
    assert_eq!(cfg.webtransport.idle_timeout, 30);
    assert_eq!(cfg.rtsp.udp_port_min, 10_000);
    assert_eq!(cfg.rtsp.udp_port_max, 20_000);
    assert!(cfg.hls.abr.is_empty());
}
