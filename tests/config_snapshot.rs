// Regression: late-joining HTTP-FLV viewers must receive both the H.264
// sequence header and the AAC AudioSpecificConfig. A fresh hub seeds its
// config batch from Stream::config_snapshot(); when a new video config arrives
// mid-stream the hub rebuilds that batch from the snapshot, so the audio
// config must survive a video-config refresh (and vice versa).
use m7s_rs::flv::FlvTag;
use m7s_rs::stream::StreamManager;
use std::sync::Arc;

fn video_cfg(payload: u8) -> Arc<FlvTag> {
    Arc::new(FlvTag::new(9, 0, vec![0x17, 0, 0, 0, 0, payload, 0x42]))
}
fn audio_cfg() -> Arc<FlvTag> {
    // FLV AAC sequence header, AudioSpecificConfig = AAC-LC, 48 kHz, stereo.
    Arc::new(FlvTag::new(8, 0, vec![0xAF, 0x00, 0x11, 0x90]))
}
fn video_keyframe(ts: u32) -> Arc<FlvTag> {
    Arc::new(FlvTag::new(9, ts, vec![0x17, 1, 0, 0, 0, 0x65, 0x88]))
}
fn audio_frame(ts: u32) -> Arc<FlvTag> {
    Arc::new(FlvTag::new(8, ts, vec![0xAF, 0x01, 0x21, 0x18, 0xD3]))
}

#[test]
fn config_snapshot_contains_audio_and_video_sequence_headers() {
    let streams = StreamManager::new(16);
    let s = streams.get_or_create("live", "cfg-snap");
    assert!(s.config_snapshot().is_empty());
    s.push(video_cfg(1));
    s.push(audio_cfg());
    s.push(video_keyframe(40));
    s.push(audio_frame(40));
    let snap = s.config_snapshot();
    let video = snap.iter().find(|t| t.tag_type == 9).expect("video config");
    let audio = snap.iter().find(|t| t.tag_type == 8).expect("audio config");
    assert_eq!(video.data[1], 0);
    assert_eq!(&audio.data[..], &[0xAF, 0x00, 0x11, 0x90]);
    // Non-config frames are not part of the config snapshot.
    assert_eq!(snap.len(), 2);
}

#[test]
fn video_config_refresh_preserves_audio_config() {
    let streams = StreamManager::new(16);
    let s = streams.get_or_create("live", "cfg-refresh");
    s.push(video_cfg(1));
    s.push(audio_cfg());
    s.push(video_keyframe(40));
    // Upstream re-sends an AVC sequence header with the next keyframe; the
    // stream's configs retain the AAC ASC for late joiners.
    s.push(video_cfg(2));
    s.push(video_keyframe(1000));
    s.push(audio_frame(1000));
    let snap = s.config_snapshot();
    assert_eq!(snap.len(), 2, "one config per media type");
    let video = snap.iter().find(|t| t.tag_type == 9).unwrap();
    let audio = snap.iter().find(|t| t.tag_type == 8).unwrap();
    assert_eq!(video.data[5], 2, "latest video config wins");
    assert_eq!(
        &audio.data[..],
        &[0xAF, 0x00, 0x11, 0x90],
        "audio ASC retained"
    );
    assert_eq!(s.audio_codec(), "aac");
    assert_eq!(s.video_codec(), "h264");
}
