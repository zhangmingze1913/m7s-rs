use std::sync::Arc;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::flv::FlvTag;
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[test]
fn ws_flv_upgrade_serves_flv_stream() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let streams = StreamManager::new(10);
            let stream = streams.get_or_create("live", "ws");
            stream.push(Arc::new(FlvTag::new(
                9,
                0,
                vec![
                    0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e, 1,
                    0, 4, 0x68, 1, 2, 3,
                ],
            )));
            stream.push(Arc::new(FlvTag::new(
                9,
                0,
                vec![0x17, 1, 0, 0, 0, 0, 0, 0, 0x65, 1, 2],
            )));
            let state = AppState {
                streams: streams.clone(),
                cluster: Cluster::new(
                    ClusterConfig {
                        enabled: false,
                        ..ClusterConfig::default()
                    },
                    StreamManager::new(10),
                ),
                hls: HlsManager::new(streams.clone(), HlsConfig::default()),
                node_id: "ws".to_string(),
                api_token: String::new(),
            };
            tokio::spawn(http_run(listener, state));

            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(
                b"GET /flv/live/ws.flv HTTP/1.1\r\nHost: t\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            )
            .await
            .unwrap();
            let mut buf = Vec::new();
            tokio::time::timeout(
                std::time::Duration::from_secs(5),
                async {
                    loop {
                        let mut chunk = [0u8; 1024];
                        let n = s.read(&mut chunk).await?;
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(3).any(|w| w == b"FLV") {
                            break;
                        }
                    }
                    Ok::<(), std::io::Error>(())
                },
            )
            .await
            .expect("ws-flv response timed out")
            .expect("read");
            let text = String::from_utf8_lossy(&buf);
            assert!(text.starts_with("HTTP/1.1 101"), "{text}");
            assert!(
                buf.windows(3).any(|w| w == b"FLV"),
                "FLV header missing: {text}"
            );
        });
}
