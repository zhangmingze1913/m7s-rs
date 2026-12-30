// The fast `/api/streams` serializer must be byte-identical to the previous
// Value-based `json!` response for both the full and brief variants.
use m7s_rs::flv::FlvTag;
use m7s_rs::stream::StreamManager;
use serde_json::json;
use std::sync::Arc;

#[test]
fn streams_json_empty_matches_value_serialization() {
    let mgr = StreamManager::new(64);
    assert_eq!(
        mgr.streams_json(false),
        serde_json::to_vec(&json!({"code":0,"data":{"streams":[]}})).unwrap()
    );
    assert_eq!(
        mgr.streams_json(true),
        serde_json::to_vec(&json!({"code":0,"data":{"brief":true,"streams":[]}})).unwrap()
    );
}

#[test]
fn streams_json_matches_value_serialization_for_full_and_brief() {
    let mgr = StreamManager::new(64);
    for (app, name) in [
        ("live", "b-stream"),
        ("app2", "a-stream"),
        ("live", "名\"<&>"),
        ("live", "line\nbreak\\tab\t\x01"),
    ] {
        let s = mgr.get_or_create(app, name);
        s.push(Arc::new(FlvTag::new(9, 0, vec![0x17, 0, 0, 0, 0, 1, 2, 3])));
        s.push(Arc::new(FlvTag::new(8, 0, vec![0xAF, 0x00, 0x11, 0x90])));
        s.push(Arc::new(FlvTag::new(
            9,
            40,
            vec![0x17, 1, 0, 0, 0, 0x65, 1, 2],
        )));
        s.push(Arc::new(FlvTag::new(
            9,
            80,
            vec![0x27, 1, 0, 0, 0, 0x41, 3, 4],
        )));
        s.push(Arc::new(FlvTag::new(8, 80, vec![0xAF, 0x01, 1, 2, 3])));
        s.record_latency(1234);
        s.record_latency(98765);
    }
    // Large byte count exercises multi-digit integer append (> 65535).
    mgr.get_or_create("live", "b-stream")
        .push(Arc::new(FlvTag::new(9, 120, vec![0u8; 70_001])));
    let expected_full =
        serde_json::to_vec(&json!({"code":0,"data":{"streams":mgr.list()}})).unwrap();
    assert_eq!(mgr.streams_json(false), expected_full);
    let expected_brief =
        serde_json::to_vec(&json!({"code":0,"data":{"streams":mgr.brief_list(),"brief":true}}))
            .unwrap();
    assert_eq!(mgr.streams_json(true), expected_brief);
    // Reusing a dirty buffer must produce identical bytes and keep capacity.
    let mut reused = vec![b'x'; 3_000_000];
    let cap = reused.capacity();
    mgr.streams_json_into(false, &mut reused);
    assert_eq!(reused, expected_full);
    assert_eq!(reused.capacity(), cap);
    mgr.streams_json_into(true, &mut reused);
    assert_eq!(reused, expected_brief);
}
