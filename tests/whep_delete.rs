use std::time::Duration;

use m7s_rs::stream::StreamManager;
use m7s_sdk::{EngineContext, StreamApi};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::rtp_transceiver::RTCRtpTransceiverInit;
use webrtc::rtp_transceiver::rtp_codec::RTPCodecType;
use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;

async fn http(port: u16, method: &str, path: &str, body: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: t\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    loop {
        let mut chunk = [0u8; 4096];
        let n = s.read(&mut chunk).await.unwrap();
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf);
        if let Some(pos) = text.find("\r\n\r\n") {
            let len = text[..pos]
                .lines()
                .find_map(|l| l.strip_prefix("Content-Length: "))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if buf.len() >= pos + 4 + len {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

#[tokio::test]
async fn whep_delete_teardown() {
    let streams = StreamManager::new(5);
    let stream = streams.stream("live", "del").unwrap();
    let mut cfg = vec![
        0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e,
    ];
    cfg.extend_from_slice(&[1, 0, 4, 0x68, 1, 2, 3]);
    stream.push_tag(9, 0, cfg);
    stream.push_tag(9, 0, vec![0x17, 1, 0, 0, 0, 0, 0, 0, 3, 0x65, 1, 2]);

    let whep = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = whep.local_addr().unwrap().port();
    let ctx = EngineContext::new("del", "http://127.0.0.1", "rtsp://127.0.0.1")
        .with_streams(streams.clone());
    tokio::spawn(m7s_plugin_webrtc::whep::run_with_context(whep, ctx));
    tokio::time::sleep(Duration::from_millis(100)).await;

    let mut media = MediaEngine::default();
    media.register_default_codecs().unwrap();
    let api = APIBuilder::new().with_media_engine(media).build();
    let client = api
        .new_peer_connection(webrtc::peer_connection::configuration::RTCConfiguration::default())
        .await
        .unwrap();
    client
        .add_transceiver_from_kind(
            RTPCodecType::Video,
            Some(RTCRtpTransceiverInit {
                direction: RTCRtpTransceiverDirection::Recvonly,
                send_encodings: Vec::new(),
            }),
        )
        .await
        .unwrap();
    let offer = client.create_offer(None).await.unwrap();
    let mut gather = client.gathering_complete_promise().await;
    client.set_local_description(offer).await.unwrap();
    let _ = gather.recv().await;
    let offer = client.local_description().await.unwrap();

    let response = tokio::time::timeout(
        Duration::from_secs(10),
        http(port, "POST", "/whep/live/del", &offer.sdp),
    )
    .await
    .expect("WHEP POST timeout");
    assert!(response.starts_with("HTTP/1.1 201"), "{response}");
    let location = response
        .lines()
        .find_map(|l| l.strip_prefix("Location: "))
        .expect("Location header")
        .trim()
        .to_string();
    assert!(location.starts_with("/whep/live/del/"), "{location}");

    let deleted = http(port, "DELETE", &location, "").await;
    assert!(deleted.starts_with("HTTP/1.1 200"), "{deleted}");
    let again = http(port, "DELETE", &location, "").await;
    assert!(again.starts_with("HTTP/1.1 404"), "{again}");
}
