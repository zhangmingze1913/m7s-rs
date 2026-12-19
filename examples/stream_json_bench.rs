// Apples-to-apples CPU microbenchmark: old Value-based `/api/streams` body vs
// the direct byte serializer (same 8K streams, same process, same build).
use m7s_rs::flv::FlvTag;
use m7s_rs::stream::StreamManager;
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;

fn old_full(mgr: &StreamManager) -> Vec<u8> {
    let v = mgr.list();
    serde_json::to_vec(&json!({"code":0,"data":{"streams":v}})).unwrap()
}

fn old_brief(mgr: &StreamManager) -> Vec<u8> {
    let v = mgr.brief_list();
    serde_json::to_vec(&json!({"code":0,"data":{"streams":v,"brief":true}})).unwrap()
}

fn bench(name: &str, rounds: usize, f: impl Fn() -> Vec<u8>) -> (f64, usize, Vec<u8>) {
    let _ = f(); // warm-up
    let mut best = f64::MAX;
    let mut out = Vec::new();
    for _ in 0..rounds {
        let t = Instant::now();
        out = f();
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!("{name:20} best_ms={best:.2} bytes={}", out.len());
    (best, out.len(), out)
}

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(8000);
    let mgr = StreamManager::new(256);
    for i in 0..n {
        let s = mgr.get_or_create("bench", &format!("stream-{i:05}"));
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
    let rounds = 5;
    let (old_f_ms, _, old_f) = bench("old full", rounds, || old_full(&mgr));
    let (new_f_ms, _, new_f) = bench("new full", rounds, || mgr.streams_json(false));
    assert_eq!(old_f, new_f, "full body must be byte-identical");
    let (old_b_ms, _, old_b) = bench("old brief", rounds, || old_brief(&mgr));
    let (new_b_ms, _, new_b) = bench("new brief", rounds, || mgr.streams_json(true));
    assert_eq!(old_b, new_b, "brief body must be byte-identical");
    println!(
        "full: old {old_f_ms:.2} ms -> new {new_f_ms:.2} ms ({:+.1}%), bytes {}",
        (new_f_ms - old_f_ms) / old_f_ms * 100.0,
        new_f.len()
    );
    println!(
        "brief: old {old_b_ms:.2} ms -> new {new_b_ms:.2} ms ({:+.1}%), bytes {}",
        (new_b_ms - old_b_ms) / old_b_ms * 100.0,
        new_b.len()
    );
}
