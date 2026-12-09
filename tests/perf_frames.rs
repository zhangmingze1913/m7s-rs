//! Manual microbenchmarks for the hot path. Ignored by default:
//! `cargo test --release --test perf_frames -- --ignored --nocapture`
use std::sync::Arc;
use std::time::Instant;

use m7s_rs::dispatcher::Dispatcher;
use m7s_rs::flv::FlvTag;

#[test]
#[ignore]
fn frame_write_ns() {
    let n = 1_000_000u64;
    let dispatcher = Dispatcher::new(1024);
    let mut reader = dispatcher.subscribe(Vec::new());
    let tag = Arc::new(FlvTag::new(9, 0, vec![0u8; 64]));

    let start = Instant::now();
    for _ in 0..n {
        dispatcher.push(tag.clone());
        assert!(reader.try_next().is_some());
    }
    let dispatch_ns = start.elapsed().as_nanos() as f64 / n as f64;

    let start = Instant::now();
    for i in 0..n {
        let t = FlvTag::new(9, i as u32, vec![0u8; 64]);
        std::hint::black_box(t.to_bytes());
    }
    let serialize_ns = start.elapsed().as_nanos() as f64 / n as f64;

    let tag2 = FlvTag::new(9, 0, vec![0u8; 64]);
    let mut reuse = Vec::with_capacity(4096);
    let start = Instant::now();
    for _ in 0..n {
        reuse.clear();
        tag2.write_to(&mut reuse);
        std::hint::black_box(&reuse);
    }
    let write_to_ns = start.elapsed().as_nanos() as f64 / n as f64;

    println!(
        "frame_dispatch_ns={dispatch_ns:.2} frame_serialize_ns={serialize_ns:.2} frame_write_to_ns={write_to_ns:.2}"
    );
}
