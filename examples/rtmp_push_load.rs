//! Local RTMP push load generator for WSL/Linux profiling.
//!
//! Usage: rtmp_push_load <url-pattern-with-%d> <count> <seconds>

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use m7s_sdk::{SharedTag, Tag, TagReader, TagSink, TagStream};

struct QueueReader {
    queue: Arc<Mutex<VecDeque<Tag>>>,
}

impl TagReader for QueueReader {
    fn try_next(&mut self) -> Option<Tag> {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
    }
}

struct Synthetic {
    queue: Arc<Mutex<VecDeque<Tag>>>,
    snapshot: Vec<Tag>,
}

impl TagSink for Synthetic {
    fn push_tag(&self, tag_type: u8, timestamp: u32, data: Vec<u8>) {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(Tag {
                tag_type,
                timestamp,
                data,
            });
    }
    fn leave(&self) {}
}

impl TagStream for Synthetic {
    fn tag_reader(&self) -> Box<dyn TagReader> {
        Box::new(QueueReader {
            queue: self.queue.clone(),
        })
    }
    fn snapshot(&self) -> Vec<Tag> {
        self.snapshot.clone()
    }
    fn tap(&self) -> tokio::sync::broadcast::Receiver<SharedTag> {
        tokio::sync::broadcast::channel(4).1
    }
}

fn config_tag() -> Tag {
    let mut data = vec![
        0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e,
    ];
    data.extend_from_slice(&[1, 0, 4, 0x68, 1, 2, 3]);
    Tag {
        tag_type: 9,
        timestamp: 0,
        data,
    }
}

fn frame_tag(ts: u32, key: bool, frame_bytes: usize) -> Tag {
    let mut data = vec![if key { 0x17 } else { 0x27 }, 1, 0, 0, 0];
    let mut payload = vec![0u8; frame_bytes.max(5)];
    payload[0] = if key { 0x17 } else { 0x27 };
    payload[1] = 1;
    payload[1..4].copy_from_slice(&[0x88, 0x84, 0]);
    data.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    data.extend_from_slice(&payload);
    Tag {
        tag_type: 9,
        timestamp: ts,
        data,
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pattern = args
        .get(1)
        .cloned()
        .unwrap_or_else(|| "rtmp://127.0.0.1:1935/live/load_%d".to_string());
    let count: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(100);
    let secs: u64 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(20);
    let frame_bytes: usize = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(30);
    let interval: u64 = args.get(5).and_then(|v| v.parse().ok()).unwrap_or(40);
    let gop_ms: u32 = args.get(6).and_then(|v| v.parse().ok()).unwrap_or(1000);
    let stop = Arc::new(AtomicBool::new(false));
    let mut tasks = Vec::new();
    for i in 0..count {
        let url = pattern.replace("%d", &i.to_string());
        let stop = stop.clone();
        tasks.push(tokio::spawn(async move {
            let snapshot = vec![config_tag(), frame_tag(0, true, frame_bytes)];
            let queue = Arc::new(Mutex::new(VecDeque::new()));
            let stream = Arc::new(Synthetic {
                queue: queue.clone(),
                snapshot: snapshot.clone(),
            });
            let generator = {
                let stream = stream.clone();
                let stop = stop.clone();
                tokio::spawn(async move {
                    let mut ts = 0u32;
                    while !stop.load(Ordering::Relaxed) {
                        stream.push_tag(
                            9,
                            ts,
                            frame_tag(ts, gop_ms > 0 && ts % gop_ms == 0, frame_bytes).data,
                        );
                        ts += interval as u32;
                        tokio::time::sleep(Duration::from_millis(interval)).await;
                    }
                })
            };
            let job_stop = Arc::new(AtomicBool::new(false));
            let result = m7s_plugin_rtmp::push::run(stream, &url, job_stop, u64::MAX).await;
            generator.abort();
            result
        }));
    }
    tokio::time::sleep(Duration::from_secs(secs)).await;
    stop.store(true, Ordering::Relaxed);
    for task in &tasks {
        task.abort();
    }
    println!("push_clients={count} ran={secs}s (aborted at end)");
}
