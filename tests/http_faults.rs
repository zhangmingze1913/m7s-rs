use std::time::Duration;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn request(port: u16, raw: &[u8]) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(raw).await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut out)).await;
    String::from_utf8_lossy(&out).to_string()
}

#[test]
fn server_survives_malformed_requests() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let streams = StreamManager::new(5);
            let state = AppState {
                streams: streams.clone(),
                cluster: Cluster::new(
                    ClusterConfig {
                        enabled: false,
                        ..ClusterConfig::default()
                    },
                    StreamManager::new(5),
                ),
                hls: HlsManager::new(streams, HlsConfig::default()),
                node_id: "http-faults".to_string(),
                api_token: String::new(),
            };
            tokio::spawn(http_run(listener, state));

            // Unsupported method: server must answer 405, not drop the process.
            let bad = request(port, b"BAD / HTTP/1.1\r\nHost: t\r\n\r\n").await;
            assert!(bad.starts_with("HTTP/1.1 405"), "{bad}");

            // Partial request followed by EOF: connection handling must recover.
            let _ = request(port, b"GET /api/summary HTTP/1.1\r\nHost: t\r\n").await;

            // A malformed API body should not take the listener down.
            let _ = request(
                port,
                b"POST /api/config/file/update HTTP/1.1\r\nHost: t\r\nContent-Length: 2\r\n\r\n{}",
            )
            .await;

            let ok = request(
                port,
                b"GET /api/summary HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
            )
            .await;
            assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
            assert!(ok.contains("\"code\":0"), "{ok}");
        });
}
