use std::sync::Arc;
use std::time::{Duration, Instant};

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, Config, HlsConfig};
use m7s_rs::flv::FlvTag;
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn get_headers(port: u16, path: &str, timeout: Duration) -> (u16, String, Duration) {
    let start = Instant::now();
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut out = Vec::new();
    let mut buf = [0u8; 1024];
    let deadline = tokio::time::Instant::now() + timeout;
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
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(0);
    (status, text, start.elapsed())
}

fn av_config(stream: &Arc<m7s_rs::stream::Stream>) {
    let mut vcfg = vec![0x17, 0, 0, 0, 0];
    vcfg.extend_from_slice(&[
        0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e, 0x01, 0x00, 0x03,
        0x68, 0xce, 0x06, 0xe2,
    ]);
    stream.push(Arc::new(FlvTag::new(9, 0, vcfg)));
    stream.push(Arc::new(FlvTag::new(
        9,
        40,
        vec![0x17, 1, 0, 0, 0, 1, 2, 3],
    )));
    stream.push(Arc::new(FlvTag::new(8, 0, vec![0xaf, 0, 0x12, 0x10])));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flv_wait_queue_and_timeout() {
    let mut cfg = Config::default();
    cfg.server.wait_timeout = 2;
    m7s_rs::set_config(cfg);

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
        node_id: "wait-queue-test".to_string(),
        api_token: String::new(),
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(http_run(listener, state));

    // Subscribe before publish: request waits, publisher appears ~300 ms later.
    let req = tokio::spawn(async move {
        get_headers(port, "/flv/live/waitq.flv", Duration::from_secs(4)).await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let stream = streams.get_or_create("live", "waitq");
    av_config(&stream);
    let (status, resp, elapsed) = req.await.unwrap();
    assert_eq!(status, 200, "{resp}");
    assert!(
        elapsed >= Duration::from_millis(250),
        "should have waited: {elapsed:?}"
    );

    // No publisher within wait_timeout -> 404 after about 2 s.
    let (status, resp, elapsed) =
        get_headers(port, "/flv/live/never.flv", Duration::from_secs(4)).await;
    assert_eq!(status, 404, "{resp}");
    assert!(
        elapsed >= Duration::from_millis(1800),
        "timeout too early: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(4),
        "timeout too late: {elapsed:?}"
    );
}
