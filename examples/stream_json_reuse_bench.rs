// A/B microbenchmark: fresh `streams_json` allocation vs reusing a caller buffer
// via `streams_json_into` (same 8K stream table/process; output must be equal).
use m7s_rs::flv::FlvTag;
use m7s_rs::stream::StreamManager;
use std::sync::Arc;
use std::time::Instant;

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
    for brief in [false, true] {
        let mut fresh_best = f64::MAX;
        let mut reuse_best = f64::MAX;
        let mut out = Vec::new();
        let mut scratch = Vec::new();
        for r in 0..5 {
            let t = Instant::now();
            let fresh = mgr.streams_json(brief);
            fresh_best = fresh_best.min(t.elapsed().as_secs_f64() * 1000.0);
            let t = Instant::now();
            mgr.streams_json_into(brief, &mut scratch);
            reuse_best = reuse_best.min(t.elapsed().as_secs_f64() * 1000.0);
            if r == 0 {
                out = fresh;
                assert_eq!(out, scratch);
            }
        }
        assert_eq!(out, scratch);
        println!(
            "brief={brief:<5} fresh_best_ms={fresh_best:.2} reuse_best_ms={reuse_best:.2} delta={:+.1}% bytes={}",
            (reuse_best - fresh_best) / fresh_best * 100.0,
            out.len()
        );
    }
}
