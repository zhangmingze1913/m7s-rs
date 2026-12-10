use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn request(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: t\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8_lossy(&buf).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    (status, body)
}

#[test]
fn customer_service_http_flow() {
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
                node_id: "cs".to_string(),
                api_token: String::new(),
            };
            tokio::spawn(http_run(listener, state));
            let (status, body) = request(
                port,
                "POST",
                "/customer-service/agents/register",
                r#"{"agent_id":"a1"}"#,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("\"state\":\"Ready\""), "{body}");
            let (status, body) = request(
                port,
                "POST",
                "/customer-service/sessions",
                r#"{"title":"t","customer_id":"c1"}"#,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            let sid = serde_json::from_str::<serde_json::Value>(&body).unwrap()["session_id"]
                .as_str()
                .unwrap()
                .to_string();
            let (status, body) = request(
                port,
                "POST",
                &format!("/customer-service/sessions/{sid}/rate"),
                r#"{"rating":5}"#,
            )
            .await;
            assert_eq!(status, 200, "{body}");
            let (status, body) = request(port, "GET", "/customer-service/stats", "").await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("\"ratings\""), "{body}");
        });
}
