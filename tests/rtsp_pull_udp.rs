use std::sync::Arc;

use m7s_rs::flv::FlvTag;
use m7s_rs::stream::StreamManager;
use tokio::net::TcpListener;
use tokio::time::Duration;

#[test]
fn rtsp_pull_udp_smoke() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            // RTSP server allocates media ports from this range.
            // SAFETY: test process sets this before starting the server task.
            unsafe {
                std::env::set_var("M7S_RTSP_UDP_PORT_MIN", "31000");
                std::env::set_var("M7S_RTSP_UDP_PORT_MAX", "32000");
            }
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let src = StreamManager::new(10);
            let stream = src.get_or_create("live", "src");
            let config = vec![
                0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e, 0x01, 0x00,
                0x03, 0x68, 0xce, 0x06, 0xe2,
            ];
            let mut seq = vec![0x17, 0, 0, 0, 0];
            seq.extend_from_slice(&config);
            stream.push(Arc::new(FlvTag::new(9, 0, seq)));
            for (ts, payload) in [(0u32, vec![0x65, 1, 2, 3]), (1500, vec![0x65, 4, 5, 6])] {
                let mut data = vec![0x17, 1, 0, 0, 0, 0, 0, 0, 0x04];
                data.extend_from_slice(&payload);
                stream.push(Arc::new(FlvTag::new(9, ts, data)));
            }
            let source_streams: Arc<dyn m7s_sdk::StreamApi> = src.clone();
            tokio::spawn(async move {
                let _ = m7s_rs::rtsp::run(listener, source_streams).await;
            });

            let dst = StreamManager::new(10);
            let url = format!("rtsp://127.0.0.1:{port}/live/src?transport=udp");
            let pull_dst = dst.clone();
            let pull = tokio::spawn(async move {
                m7s_rs::rtsp_pull::pull_with_retry(&url, pull_dst, "live", "dst", 0).await
            });
            let mut got = false;
            for _ in 0..40 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if let Some(s) = dst.get("live", "dst") {
                    if s.cache_snapshot_all()
                        .iter()
                        .any(|t| t.tag_type == 9 && t.data.len() > 5)
                    {
                        got = true;
                        break;
                    }
                }
            }
            pull.abort();
            assert!(got, "no video tag pulled over RTSP UDP");
        });
}
