use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn req(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: t\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(request.as_bytes()).await.unwrap();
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
fn record_plan_http_api() {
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
                node_id: "plan".to_string(),
                api_token: String::new(),
            };
            tokio::spawn(http_run(listener, state));
            let plan = "0".repeat(167) + "1";
            let path = format!("/plan/api/add?name=night&plan={plan}&enable=1");
            let (status, body) = req(port, "POST", &path, "").await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("\"code\":0"), "{body}");
            let (status, body) = req(port, "GET", "/plan/api/list", "").await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("night"), "{body}");
            let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["data"][0]["id"]
                .as_u64()
                .unwrap();
            let path = format!(
                "/planstream/api/add?planId={id}&streamPath=live/cam&recordType=mp4&enable=1"
            );
            let (status, body) = req(port, "POST", &path, "").await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("live/cam"), "{body}");
            let (status, body) = req(port, "GET", "/planstream/api/list", "").await;
            assert_eq!(status, 200, "{body}");
            assert!(body.contains("live/cam"), "{body}");
        });
}
