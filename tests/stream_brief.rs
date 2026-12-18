// Lightweight monitoring view used by GET /api/streams?brief=1.
use m7s_rs::stream::StreamManager;

#[test]
fn brief_list_is_sorted_and_compact() {
    let streams = StreamManager::new(16);
    streams.get_or_create("live", "b");
    streams.get_or_create("live", "a");
    streams.get_or_create("other", "c");
    let list = streams.brief_list();
    assert_eq!(list.len(), 3);
    // Sorted by key for stable monitoring output.
    let keys: Vec<&str> = list.iter().map(|s| s["key"].as_str().unwrap()).collect();
    assert_eq!(keys, vec!["live/a", "live/b", "other/c"]);
    // Compact view: identity, counters and codec fields only.
    for s in &list {
        for f in [
            "key",
            "app",
            "name",
            "subscribers",
            "bytes",
            "video_codec",
            "audio_codec",
            "cached_tags",
        ] {
            assert!(s.get(f).is_some(), "missing field {f}: {s}");
        }
        assert!(
            s.get("latency_p99_us").is_none(),
            "brief must skip latency sampling"
        );
        assert!(s.get("latency_samples").is_none());
        assert!(s.get("started").is_none());
    }
}

#[test]
fn brief_view_identity_and_empty_counters() {
    let streams = StreamManager::new(16);
    let s = streams.get_or_create("live", "counters");
    let brief = s.brief_json();
    assert_eq!(brief["app"], "live");
    assert_eq!(brief["name"], "counters");
    assert_eq!(brief["key"], "live/counters");
    assert_eq!(brief["subscribers"], 0);
    assert_eq!(brief["bytes"], 0);
    assert_eq!(brief["cached_tags"], 0);
}

#[test]
fn stats_and_subscriber_count_match_stream_table() {
    let streams = StreamManager::new(16);
    assert_eq!(streams.stats(), (0, 0, 0));
    streams.get_or_create("live", "a");
    streams.get_or_create("live", "b");
    streams.get_or_create("live", "c");
    let (count, subscribers, bytes) = streams.stats();
    assert_eq!(count, 3);
    assert_eq!(subscribers, 0);
    assert_eq!(bytes, 0);
    assert_eq!(streams.subscriber_count(), 0);
    // brief_list and list expose the same stream set / ordering.
    let (full, brief): (Vec<String>, Vec<String>) = (
        streams
            .list()
            .iter()
            .map(|s| s["key"].as_str().unwrap().to_string())
            .collect(),
        streams
            .brief_list()
            .iter()
            .map(|s| s["key"].as_str().unwrap().to_string())
            .collect(),
    );
    assert_eq!(full, brief);
}
