use m7s_rs::stream::StreamManager;

#[test]
fn replay_ps_publishes_stream() {
    let sps = [0x67, 0x42, 0x00, 0x1e, 0xaa, 0xbb];
    let pps = [0x68, 0xce, 0x3c, 0x80];
    let idr = [0x65, 1, 2, 3, 4];
    let mut video = vec![0, 0, 1];
    video.extend_from_slice(&sps);
    video.extend_from_slice(&[0, 0, 1]);
    video.extend_from_slice(&pps);
    video.extend_from_slice(&[0, 0, 1]);
    video.extend_from_slice(&idr);
    let ps = m7s_plugin_gb28181::ps::PsMuxer::default().pack(9000, &video, None, None);
    let path = std::env::temp_dir().join(format!("m7s_replay_{}.ps", std::process::id()));
    std::fs::write(&path, &ps).unwrap();
    let streams = StreamManager::new(10);
    let (tags, bytes) = m7s_rs::rtp_replay::replay_ps(&streams, "replay/test", &path).unwrap();
    assert!(tags > 0);
    assert!(bytes > 0);
    assert!(streams.get("replay", "test").is_some());
    let _ = std::fs::remove_file(path);
}
