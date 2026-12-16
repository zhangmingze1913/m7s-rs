use std::time::Duration;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, Config, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn dummy_webrtc(port: u16) -> tokio::task::JoinHandle<String> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 4096];
        let n = s.read(&mut buf).await.unwrap();
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let _ = s
            .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await;
        req
    })
}

async fn post(port: u16, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: t\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut out)).await;
    let text = String::from_utf8_lossy(&out).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(0);
    (status, text)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v6_whip_whep_http_routes() {
    m7s_rs::set_config(Config::default());
    let streams = StreamManager::new(32);
    let state = AppState {
        streams: streams.clone(),
        cluster: Cluster::new(
            ClusterConfig {
                enabled: false,
                ..ClusterConfig::default()
            },
            StreamManager::new(4),
        ),
        hls: HlsManager::new(streams.clone(), HlsConfig::default()),
        node_id: "webrtc-compat".to_string(),
        api_token: String::new(),
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(http_run(listener, state));

    // v6 quickstart form: POST /webrtc/whip?app=live&stream=test -> upstream /whip/live/test.
    let whip = dummy_webrtc(8082).await;
    let (st, resp) = post(port, "/webrtc/whip?app=live&stream=test", "v=0\r\n").await;
    assert_eq!(st, 201, "{resp}");
    let req = whip.await.unwrap();
    assert!(req.starts_with("POST /whip/live/test HTTP/1.1"), "{req}");

    // Path form for WHEP: /webrtc/whep/live/test -> upstream /whep/live/test.
    let whep = dummy_webrtc(8081).await;
    let (st, resp) = post(port, "/webrtc/whep/live/test", "v=0\r\n").await;
    assert_eq!(st, 201, "{resp}");
    let req = whep.await.unwrap();
    assert!(req.starts_with("POST /whep/live/test HTTP/1.1"), "{req}");

    // Missing app/stream returns 400 without touching the upstream.
    let (st, resp) = post(port, "/webrtc/whep", "v=0\r\n").await;
    assert_eq!(st, 400, "{resp}");
}
