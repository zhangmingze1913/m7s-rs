use std::sync::Arc;
use std::time::Duration;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::flv::FlvTag;
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::rtp_ps;
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn video_config() -> Vec<u8> {
    let mut data = vec![0x17, 0, 0, 0, 0];
    data.extend_from_slice(&[
        0x01, 0x42, 0x00, 0x1e, 0xff, 0xe1, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e, 0x01, 0x00, 0x03,
        0x68, 0xce, 0x06, 0xe2,
    ]);
    data
}

fn video_frame(keyframe: bool) -> Vec<u8> {
    let mut data = vec![if keyframe { 0x17 } else { 0x27 }, 1, 0, 0, 0];
    if keyframe {
        // Two slices in one access unit: they must stay in one FLV tag.
        data.extend_from_slice(&[0, 0, 0, 4, 0x65, 1, 2, 3]);
        data.extend_from_slice(&[0, 0, 0, 5, 0x65, 4, 5, 6, 7]);
    } else {
        data.extend_from_slice(&[0, 0, 0, 4, 0x41, 1, 2, 3]);
    }
    data
}

async fn push_tags(stream: &Arc<m7s_rs::stream::Stream>) {
    stream.push(Arc::new(FlvTag::new(9, 0, video_config())));
    stream.push(Arc::new(FlvTag::new(9, 0, video_frame(true))));
    stream.push(Arc::new(FlvTag::new(8, 0, vec![0xaf, 0, 0x12, 0x10])));
    stream.push(Arc::new(FlvTag::new(
        8,
        0,
        vec![0xaf, 1, 1, 2, 3, 4, 5, 6, 7, 8],
    )));
    for i in 1..=4u32 {
        stream.push(Arc::new(FlvTag::new(9, i * 40, video_frame(false))));
        stream.push(Arc::new(FlvTag::new(
            8,
            i * 40,
            vec![0xaf, 1, 1, 2, 3, 4, 5, 6, 7, 8],
        )));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rtp_ps_send_and_receive_roundtrip() {
    let streams = StreamManager::new(64);
    let src = streams.get_or_create("live", "src");
    let (_rid, addr) = rtp_ps::start_receive(streams.clone(), "live/dst", "127.0.0.1:0", 0)
        .await
        .expect("receive starts");
    let sid = rtp_ps::start_send(
        streams.clone(),
        "live/src",
        &format!("udp://{addr}"),
        0x1122_3344,
    )
    .expect("send starts");
    let list = rtp_ps::list();
    let data = list["data"].as_array().expect("task list");
    assert_eq!(data.len(), 2, "send + receive tasks: {list}");
    push_tags(&src).await;

    let mut ok = false;
    let mut last = (false, false, false);
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let Some(dst) = streams.get("live", "dst") else {
            continue;
        };
        let tags = dst.cache_snapshot_all();
        let has_key = tags.iter().any(|t| t.is_video_keyframe());
        let has_cfg = tags.iter().any(|t| t.is_video_config());
        let has_audio = tags
            .iter()
            .any(|t| t.tag_type == 8 && t.data.len() > 1 && t.data[1] == 0);
        let key_nals = tags
            .iter()
            .find(|t| t.is_video_keyframe())
            .map(|t| {
                let mut p = 5;
                let mut n = 0;
                while p + 4 <= t.data.len() {
                    let len = u32::from_be_bytes([
                        t.data[p],
                        t.data[p + 1],
                        t.data[p + 2],
                        t.data[p + 3],
                    ]) as usize;
                    p += 4;
                    if len == 0 || p + len > t.data.len() {
                        break;
                    }
                    n += 1;
                    p += len;
                }
                n
            })
            .unwrap_or(0);
        last = (has_key, has_cfg, has_audio);
        if has_key && has_cfg && has_audio && key_nals == 2 {
            ok = true;
            break;
        }
    }
    assert!(
        ok,
        "receiver must publish SPS/PPS + keyframe(2 slices) + AAC config into live/dst: key/cfg/audio={last:?}"
    );
    assert!(rtp_ps::stop(sid));
}

#[test]
fn rtp_ps_rejects_bad_requests() {
    let streams = StreamManager::new(16);
    assert!(rtp_ps::start_send(streams.clone(), "live/missing", "udp://127.0.0.1:9", 0).is_err());
    assert!(rtp_ps::start_send(streams.clone(), "bad-path", "udp://127.0.0.1:9", 0).is_err());
    let _ = streams.get_or_create("live", "src");
    assert!(rtp_ps::start_send(streams.clone(), "live/src", "not-an-address", 0).is_err());
}

async fn request(port: u16, raw: &[u8]) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    s.write_all(raw).await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut out)).await;
    String::from_utf8_lossy(&out).to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rtp_ps_http_api() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let streams = StreamManager::new(32);
    let src = streams.get_or_create("live", "http-src");
    let state = AppState {
        streams: streams.clone(),
        cluster: Cluster::new(
            ClusterConfig {
                enabled: false,
                ..ClusterConfig::default()
            },
            StreamManager::new(5),
        ),
        hls: HlsManager::new(streams.clone(), HlsConfig::default()),
        node_id: "rtp-ps-test".to_string(),
        api_token: String::new(),
    };
    tokio::spawn(http_run(listener, state));

    let resp = request(
        port,
        b"GET /rtp/receive/ps?stream=live/http-dst&listen=127.0.0.1:0 HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
    let json: serde_json::Value =
        serde_json::from_str(resp.split("\r\n\r\n").nth(1).unwrap_or("{}")).unwrap();
    assert_eq!(json["code"], 0, "{json}");
    let listen = json["listen"].as_str().expect("listen addr");
    let rid = json["id"].as_u64().expect("receive id");

    let send = request(
        port,
        format!(
            "GET /rtp/send/ps?stream=live/http-src&target=udp://{listen} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
    .await;
    assert!(send.starts_with("HTTP/1.1 200"), "{send}");
    let json: serde_json::Value =
        serde_json::from_str(send.split("\r\n\r\n").nth(1).unwrap_or("{}")).unwrap();
    let sid = json["id"].as_u64().expect("send id");
    push_tags(&src).await;

    let mut ok = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Some(dst) = streams.get("live", "http-dst") {
            if dst
                .cache_snapshot_all()
                .iter()
                .any(|t| t.is_video_keyframe())
            {
                ok = true;
                break;
            }
        }
    }
    assert!(
        ok,
        "HTTP /rtp/send/ps -> /rtp/receive/ps must publish into stream"
    );

    let list = request(
        port,
        b"GET /rtp/ps/list HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(list.contains("\"mode\":\"send\"") || list.contains("\"mode\":\"receive\""));
    let _ = request(
        port,
        format!("GET /rtp/ps/stop?id={sid} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )
    .await;
    let _ = request(
        port,
        format!("GET /rtp/ps/stop?id={rid} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )
    .await;
}
