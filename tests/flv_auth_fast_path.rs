use std::sync::Arc;
use std::time::Duration;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::flv::FlvTag;
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn av(stream: &Arc<m7s_rs::stream::Stream>) {
    let mut vcfg = vec![0x17, 0, 0, 0, 0];
    vcfg.extend_from_slice(&[
        0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e,
    ]);
    stream.push(Arc::new(FlvTag::new(9, 0, vcfg)));
    stream.push(Arc::new(FlvTag::new(
        9,
        40,
        vec![0x17, 1, 0, 0, 0, 1, 2, 3],
    )));
    stream.push(Arc::new(FlvTag::new(8, 0, vec![0xaf, 0, 0x12, 0x10])));
}

async fn status(port: u16, path: &str, headers: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(
        format!("GET {path} HTTP/1.1\r\nHost: t\r\n{headers}Connection: close\r\n\r\n").as_bytes(),
    )
    .await
    .unwrap();
    let mut out = Vec::new();
    let mut buf = [0u8; 2048];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(left, s.read(&mut buf)).await {
            Ok(Ok(0)) | Err(_) => break,
            Ok(Ok(n)) => {
                out.extend_from_slice(&buf[..n]);
                if out.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Ok(Err(_)) => break,
        }
    }
    let text = String::from_utf8_lossy(&out).to_string();
    let code = text
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    (code, text)
}

async fn start(api_token: &str) -> (u16, Arc<StreamManager>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let streams = StreamManager::new(64);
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
        node_id: "authfast".into(),
        api_token: api_token.into(),
    };
    tokio::spawn(http_run(listener, state));
    (port, streams)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flv_token_fast_path_streams() {
    let (port, streams) = start("secret-token").await;
    let stream = streams.get_or_create("live", "authed");
    av(&stream);
    let (code, head) = status(port, "/flv/live/authed.flv?token=secret-token", "").await;
    assert_eq!(code, 200, "{head}");
    assert!(head.contains("video/x-flv"), "{head}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flv_tenant_quota_and_isolation_fast_path() {
    let (port, streams) = start("secret-token").await;
    let admin = "X-API-Token: secret-token\r\n";
    let (code, body) = status(
        port,
        "/api/tenants/create?name=fastq&token=fastq-token&max_viewers=1",
        admin,
    )
    .await;
    assert_eq!(code, 200, "{body}");
    let stream = streams.get_or_create("fastq", "x");
    av(&stream);
    // Quota: max_viewers=1. Keep the first viewer connected, then the second
    // request must be rejected with 429 before attaching.
    let mut first = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    first
        .write_all(
            b"GET /flv/fastq/x.flv HTTP/1.1\r\nHost: t\r\nX-API-Token: fastq-token\r\nConnection: close\r\n\r\n",
        )
        .await
        .unwrap();
    let mut head = [0u8; 512];
    let n = first.read(&mut head).await.unwrap();
    assert!(String::from_utf8_lossy(&head[..n]).contains("200 OK"));
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (code, body) = status(port, "/flv/fastq/x.flv", "X-API-Token: fastq-token\r\n").await;
    assert_eq!(code, 429, "{body}");
    assert!(body.contains("tenant viewer quota"), "{body}");
    drop(first);
    // Isolation: a tenant may only watch its own app namespace.
    let (code, body) = status(port, "/flv/other/x.flv", "X-API-Token: fastq-token\r\n").await;
    assert_eq!(code, 403, "{body}");
    assert!(body.contains("tenant stream isolation"), "{body}");
    let (code, _) = status(port, "/api/tenants/delete?name=fastq", admin).await;
    assert_eq!(code, 200);
}
