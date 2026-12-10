use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use m7s_plugin_rtmp::server;

use m7s_rs::stream::StreamManager;
use tokio::net::TcpListener;

#[test]
fn rtmp_push_out_publishes_remote_stream() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let streams = StreamManager::new(10);
            let api: Arc<dyn m7s_sdk::StreamApi> = streams.clone();
            tokio::spawn(server::run(
                listener,
                api,
                m7s_plugin_rtmp::server::RtmpConfig {
                    publish_key: String::new(),
                    chunk_size: 4096,
                },
                None,
            ));

            let source = streams.get_or_create("live", "push-src");
            source.push(Arc::new(m7s_rs::flv::FlvTag::new(
                9,
                0,
                vec![
                    0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e, 1,
                    0, 4, 0x68, 1, 2, 3,
                ],
            )));
            source.push(Arc::new(m7s_rs::flv::FlvTag::new(
                8,
                0,
                vec![0xAF, 0x00, 0x12, 0x10],
            )));

            let stop = Arc::new(AtomicBool::new(false));
            let url = format!("rtmp://127.0.0.1:{port}/live/push-dst");
            let source2 = source.clone();
            let stop2 = stop.clone();
            let push = tokio::spawn(async move {
                let _ = m7s_plugin_rtmp::push::run(source2, &url, stop2, 0).await;
            });

            tokio::time::sleep(Duration::from_millis(300)).await;
            for ts in (40u32..4000).step_by(40) {
                source.push(Arc::new(m7s_rs::flv::FlvTag::new(
                    9,
                    ts,
                    vec![0x17, 1, 0, 0, 0, 0, 0, 0, 4, 0x65, 1, 2, 3],
                )));
                tokio::time::sleep(Duration::from_millis(20)).await;
            }

            let mut found = false;
            for _ in 0..50 {
                if streams.get("live", "push-dst").is_some() {
                    found = true;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            stop.store(true, Ordering::SeqCst);
            push.abort();
            assert!(found, "push-out did not create live/push-dst");
        });
}
