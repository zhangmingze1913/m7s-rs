use m7s_rs::config::Config;

#[test]
fn rtmp_config_defaults_and_chunk_bounds() {
    let cfg = Config::default();
    assert!(cfg.rtmp.enabled);
    assert_eq!(cfg.rtmp.chunk_size, 4096);

    assert_eq!(m7s_plugin_rtmp::server::chunk_size(), 4096);
    m7s_plugin_rtmp::server::set_chunk_size(0);
    assert_eq!(m7s_plugin_rtmp::server::chunk_size(), 1);
    m7s_plugin_rtmp::server::set_chunk_size(usize::MAX);
    assert_eq!(m7s_plugin_rtmp::server::chunk_size(), 65536);
    m7s_plugin_rtmp::server::set_chunk_size(2048);
    assert_eq!(m7s_plugin_rtmp::server::chunk_size(), 2048);
}
