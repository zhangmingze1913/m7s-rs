use std::sync::Arc;
use std::time::Duration;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, Config, HlsConfig};
use m7s_rs::flv::FlvTag;
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn request(port: u16, raw: &[u8]) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(raw).await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(3), s.read_to_end(&mut out)).await;
    let text = String::from_utf8_lossy(&out).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(0);
    (status, text)
}

fn json_body(resp: &str) -> serde_json::Value {
    let body = resp.split("\r\n\r\n").nth(1).unwrap_or("{}");
    serde_json::from_str(body).unwrap_or_default()
}

async fn get(port: u16, path: &str) -> (u16, String) {
    request(
        port,
        format!("GET {path} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .await
}

fn push_av(stream: &Arc<m7s_rs::stream::Stream>) {
    let mut vcfg = vec![0x17, 0, 0, 0, 0];
    vcfg.extend_from_slice(&[
        0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e, 0x01, 0x00, 0x03,
        0x68, 0xce, 0x06, 0xe2,
    ]);
    stream.push(Arc::new(FlvTag::new(9, 0, vcfg)));
    stream.push(Arc::new(FlvTag::new(8, 0, vec![0xaf, 0, 0x12, 0x10])));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn v6_rest_and_config_framework() {
    let tmp = std::env::temp_dir().join(format!("m7s_v6_test_{}.toml", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    m7s_rs::config::set_reload_path(tmp.clone());
    m7s_rs::set_config(Config::default());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let streams = StreamManager::new(64);
    let stream = streams.get_or_create("live", "demo");
    push_av(&stream);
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
        node_id: "v6-test".to_string(),
        api_token: String::new(),
    };
    tokio::spawn(http_run(listener, state));

    // Streams list + detail + tracks + subscribers.
    let (st, resp) = get(port, "/v6/api/streams?page=1&per_page=2").await;
    assert_eq!(st, 200, "{resp}");
    let j = json_body(&resp);
    assert_eq!(j["meta"]["total"], 1, "{j}");
    assert_eq!(j["data"][0]["path"], "live/demo", "{j}");
    assert_eq!(j["data"][0]["video_track"]["codec"], "H264", "{j}");
    assert_eq!(j["data"][0]["audio_track"]["codec"], "AAC", "{j}");

    let (st, resp) = get(port, "/v6/api/streams/live/demo").await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["path"], "live/demo");
    let (st, resp) = get(port, "/v6/api/streams/live%2Fdemo").await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["path"], "live/demo");

    let (st, resp) = get(port, "/v6/api/streams/live/demo/tracks/video").await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["codec"], "H264");
    let (st, resp) = get(port, "/v6/api/streams/live/demo/subscribers").await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["meta"]["total"], 0);

    // System + plugins.
    for path in [
        "/v6/api/system/info",
        "/v6/api/system/summary",
        "/v6/api/system/health",
        "/v6/api/plugins",
    ] {
        let (st, resp) = get(port, path).await;
        assert_eq!(st, 200, "{path}: {resp}");
    }
    let (_, resp) = get(port, "/v6/api/system/info").await;
    assert_eq!(json_body(&resp)["name"], "m7s-rs");
    let (_, resp) = get(port, "/v6/api/plugins").await;
    assert!(
        json_body(&resp)["plugins"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );

    // Aliases PUT / GET / DELETE.
    let body = r#"{"alias":"live/alias","stream_path":"live/demo"}"#;
    let (st, resp) = request(
        port,
        format!(
            "PUT /v6/api/aliases HTTP/1.1\r\nHost: t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    let (_, resp) = get(port, "/v6/api/aliases").await;
    assert!(resp.contains("live/alias"), "{resp}");
    let (st, resp) = request(
        port,
        b"POST /v6/api/aliases/live%2Falias/disable HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["enabled"], false);
    let (_, resp) = get(port, "/v6/api/aliases").await;
    assert!(!resp.contains("live/alias"), "{resp}");
    let (st, resp) = request(
        port,
        b"POST /v6/api/aliases/live%2Falias/enable HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["enabled"], true);
    let (_, resp) = get(port, "/v6/api/aliases").await;
    assert!(resp.contains("live/alias"), "{resp}");
    let (st, _) = request(
        port,
        b"DELETE /v6/api/aliases/live%2Falias HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(st, 200);

    // Push/pull proxy CRUD + task tree/stop/restart.
    let body = r#"{"name":"p1","stream_path":"live/demo","push_url":"rtmp://127.0.0.1:1935/live/dest","push_on_start":false}"#;
    let (st, resp) = request(
        port,
        format!(
            "POST /v6/api/proxies/push HTTP/1.1\r\nHost: t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    let j = json_body(&resp);
    let push_id = j["data"]["id"].as_u64().expect("push proxy id");
    assert_eq!(j["data"]["status"], "stopped", "{j}");
    let (st, resp) = request(
        port,
        format!(
            "POST /v6/api/proxies/push/{push_id}/start HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    assert!(
        json_body(&resp)["data"]["active_id"].as_u64().is_some(),
        "{resp}"
    );
    let (st, resp) = get(port, "/v6/api/proxies/push").await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["meta"]["total"], 1);
    let (st, resp) = get(port, "/v6/api/tasks/tree").await;
    assert_eq!(st, 200, "{resp}");
    assert!(resp.contains(&format!("push:{push_id}")), "{resp}");
    let (st, resp) = request(
        port,
        format!(
            "POST /v6/api/tasks/push:{push_id}/stop HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["stopped"], true);
    let (st, resp) = request(
        port,
        format!(
            "POST /v6/api/tasks/push:{push_id}/restart HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    assert_eq!(json_body(&resp)["restarted"], true);
    let (st, _) = request(
        port,
        format!(
            "DELETE /v6/api/proxies/push/{push_id} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 204);

    let body = r#"{"name":"r1","stream_path":"live/pull1","pull_url":"rtsp://127.0.0.1:554/none","pull_on_start":false}"#;
    let (st, resp) = request(
        port,
        format!(
            "POST /v6/api/proxies/pull HTTP/1.1\r\nHost: t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    let j = json_body(&resp);
    let pull_id = j["data"]["id"].as_u64().expect("pull proxy id");
    assert_eq!(j["data"]["enabled"], true);
    assert_eq!(j["data"]["status"], "stopped", "{j}");
    let (st, resp) = request(
        port,
        format!(
            "POST /v6/api/proxies/pull/{pull_id}/start HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    assert!(
        json_body(&resp)["data"]["active_id"].as_u64().is_some(),
        "{resp}"
    );
    let (st, _) = request(
        port,
        format!(
            "DELETE /v6/api/proxies/pull/{pull_id} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 204);

    // Config framework reads.
    for path in [
        "/config/",
        "/config/global",
        "/config/mp4",
        "/config/schema/hls",
        "/config/debug",
    ] {
        let (st, resp) = get(port, path).await;
        assert_eq!(st, 200, "{path}: {resp}");
    }
    let (_, resp) = get(port, "/config/global").await;
    assert!(json_body(&resp)["data"]["config"]["server"]["http_bind"].is_string());
    let (st, resp) = get(port, "/config/page").await;
    assert_eq!(st, 200, "{resp}");
    assert!(resp.contains("<html"), "{resp}");
    let (st, resp) = get(port, "/config/page/hls").await;
    assert_eq!(st, 200, "{resp}");
    assert!(resp.contains("segment_secs"), "{resp}");

    // Config PUT persists to the reload path and applies to runtime config.
    let body = r#"{"segment_secs":2}"#;
    let (st, resp) = request(
        port,
        format!(
            "PUT /config/hls HTTP/1.1\r\nHost: t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    )
    .await;
    assert_eq!(st, 200, "{resp}");
    let (_, resp) = get(port, "/config/hls").await;
    assert_eq!(json_body(&resp)["data"]["config"]["segment_secs"], 2);
    assert!(tmp.exists(), "PUT /config/hls must persist the config file");
    let _ = std::fs::remove_file(&tmp);

    // DELETE stream returns 204 and removes it.
    let (st, _) = request(
        port,
        b"DELETE /v6/api/streams/live/demo HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert_eq!(st, 204);
    let (_, resp) = get(port, "/v6/api/streams").await;
    assert_eq!(json_body(&resp)["meta"]["total"], 0);
}
