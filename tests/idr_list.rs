// Independent IDR/keyframe index maintained by Stream::push.
use m7s_rs::flv::FlvTag;
use m7s_rs::stream::StreamManager;
use std::sync::Arc;

fn key(ts: u32) -> Arc<FlvTag> {
    Arc::new(FlvTag::new(9, ts, vec![0x17, 1, 0, 0, 0, 0x65]))
}
fn inter(ts: u32) -> Arc<FlvTag> {
    Arc::new(FlvTag::new(9, ts, vec![0x27, 1, 0, 0, 0, 0x41]))
}

#[test]
fn idr_index_tracks_keyframes_only() {
    let streams = StreamManager::new(16);
    let s = streams.get_or_create("live", "idr");
    let _ = inter(0);
    s.push(inter(0));
    s.push(inter(40));
    assert_eq!(s.idr_count(), 0);
    assert_eq!(s.latest_idr_ts(), None);
    assert!(s.idr_list().is_empty());
    s.push(key(80));
    s.push(inter(120));
    s.push(key(160));
    assert_eq!(s.idr_count(), 2);
    assert_eq!(s.latest_idr_ts(), Some(160));
    let list = s.idr_list();
    assert_eq!(list.len(), 2);
    assert_eq!(list.iter().map(|e| e.0).collect::<Vec<_>>(), vec![80, 160]);
    assert!(list[0].1 < list[1].1, "cumulative bytes should grow");
    // Status views expose the index.
    let full = s.json();
    assert_eq!(full["idr_count"], 2);
    assert_eq!(full["last_idr_ms"], 160);
    let brief = s.brief_json();
    assert_eq!(brief["idr_count"], 2);
}

#[test]
fn idr_index_is_bounded_to_64() {
    let streams = StreamManager::new(16);
    let s = streams.get_or_create("live", "idr-cap");
    for i in 0..70u32 {
        s.push(key(i * 40));
    }
    assert_eq!(s.idr_count(), 70);
    let list = s.idr_list();
    assert_eq!(list.len(), 64);
    assert_eq!(list.first().unwrap().0, 6 * 40);
    assert_eq!(list.last().unwrap().0, 69 * 40);
    assert_eq!(s.latest_idr_ts(), Some(69 * 40));
    // Snapshot still starts at (or after) a keyframe.
    let snap = s.cache_snapshot();
    assert!(snap.iter().any(|t| t.is_video_keyframe()));
}
