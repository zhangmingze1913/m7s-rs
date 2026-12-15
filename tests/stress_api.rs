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

fn body(resp: &str) -> serde_json::Value {
    serde_json::from_str(resp.split("\r\n\r\n").nth(1).unwrap_or("{}")).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stress_api_push_pull_and_stop() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let streams = StreamManager::new(128);
    let state = AppState {
        streams: streams.clone(),
        cluster: Cluster::new(
            ClusterConfig {
                enabled: false,
                ..ClusterConfig::default()
            },
            StreamManager::new(8),
        ),
        hls: HlsManager::new(streams.clone(), HlsConfig::default()),
        node_id: "stress-test".to_string(),
        api_token: String::new(),
    };
    tokio::spawn(http_run(listener, state));

    // Push 2 synthetic streams under live/api_*.
    let resp = request(
        port,
        b"GET /stress/api/push/rtmp/2?prefix=live/api_ HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
    let j = body(&resp);
    assert_eq!(j["started"], 2, "{j}");
    assert_eq!(j["counts"]["push"], 2, "{j}");

    let mut pushed = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if streams.get("live", "api_0").is_some() && streams.get("live", "api_1").is_some() {
            pushed = true;
            break;
        }
    }
    assert!(pushed, "synthetic push streams must exist");

    // Pull 3 clients from the local HTTP-FLV endpoint.
    let url = format!("http://127.0.0.1:{port}/flv/live/api_0.flv");
    let resp = request(
        port,
        format!(
            "GET /stress/api/pull/flv/3?url={url} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await;
    assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
    let j = body(&resp);
    assert_eq!(j["started"], 3, "{j}");
    assert_eq!(j["counts"]["pull"], 3, "{j}");

    let mut pulled_bytes = 0u64;
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let st = request(
            port,
            b"GET /stress/api/status HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
        )
        .await;
        let j = body(&st);
        pulled_bytes = j["data"]["pull"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v["bytes"].as_u64()).sum())
            .unwrap_or(0);
        if pulled_bytes > 10_000 {
            break;
        }
    }
    assert!(pulled_bytes > 0, "pull clients must receive FLV bytes");

    let resp = request(
        port,
        b"GET /stress/api/stop/pull HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
    )
    .await;
    let j = body(&resp);
    assert_eq!(j["stopped"], 3, "{j}");
    assert_eq!(j["counts"]["pull"], 0, "{j}");

    let resp = request(
        port,
        b"GET /stress/api/stop/push HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
    )
    .await;
    let j = body(&resp);
    assert_eq!(j["stopped"], 2, "{j}");
    assert_eq!(j["counts"]["push"], 0, "{j}");

    let mut removed = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if streams.get("live", "api_0").is_none() && streams.get("live", "api_1").is_none() {
            removed = true;
            break;
        }
    }
    assert!(removed, "push stop must remove synthetic streams");
}
