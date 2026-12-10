use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn req(port: u16, method: &str, path: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!("{method} {path} HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\n\r\n");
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

#[tokio::test]
async fn mp4_v6_api_aliases() {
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
        node_id: "mp4".to_string(),
        api_token: String::new(),
    };
    tokio::spawn(http_run(listener, state));
    let (status, body) = req(port, "GET", "/mp4/api/list").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"list\""), "{body}");
    let (status, body) = req(port, "POST", "/mp4/api/start").await;
    assert_eq!(status, 400, "{body}");
    let (status, body) = req(port, "GET", "/mp4/api/catalog/live/none").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"list\""), "{body}");
}

#[test]
fn extract_flv_to_fmp4() {
    use m7s_rs::flv::{FlvTag, flv_header};
    let mut bytes = flv_header(false, true).to_vec();
    let mut cfg = vec![
        0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e,
    ];
    cfg.extend_from_slice(&[1, 0, 4, 0x68, 1, 2, 3]);
    bytes.extend_from_slice(&FlvTag::new(9, 0, cfg).to_bytes());
    for ts in [100u32, 200, 300] {
        let mut data = vec![0x17, 1, 0, 0, 0];
        data.extend_from_slice(&5u32.to_be_bytes());
        data.extend_from_slice(&[0x65, 1, 2, 3, 4]);
        bytes.extend_from_slice(&FlvTag::new(9, ts, data).to_bytes());
    }
    let input = std::env::temp_dir().join(format!("m7s_extract_{}.flv", std::process::id()));
    std::fs::write(&input, &bytes).unwrap();
    let out = m7s_rs::mp4::extract_flv(&input, 0, 0).unwrap();
    let mp4 = std::fs::read(&out).unwrap();
    assert_eq!(&mp4[4..8], b"ftyp");
    let _ = std::fs::remove_file(input);
    let _ = std::fs::remove_file(out);
}
