use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[test]
fn gb28181_ws_sends_connected() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let streams = StreamManager::new(10);
            let state = AppState {
                streams: streams.clone(),
                cluster: Cluster::new(
                    ClusterConfig {
                        enabled: false,
                        ..ClusterConfig::default()
                    },
                    StreamManager::new(10),
                ),
                hls: HlsManager::new(streams, HlsConfig::default()),
                node_id: "ws".to_string(),
                api_token: String::new(),
            };
            tokio::spawn(http_run(listener, state));
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(
                b"GET /gb28181/ws HTTP/1.1\r\nHost: t\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            )
            .await
            .unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            for _ in 0..10 {
                let n = tokio::time::timeout(
                    std::time::Duration::from_secs(3),
                    s.read(&mut chunk),
                )
                .await
                .expect("gb ws timeout")
                .unwrap();
                buf.extend_from_slice(&chunk[..n]);
                if n == 0 || String::from_utf8_lossy(&buf).contains("connected") {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&buf);
            assert!(text.starts_with("HTTP/1.1 101"), "{text}");
            assert!(text.contains("connected"), "{text}");
        });
}
