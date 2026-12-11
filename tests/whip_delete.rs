use std::sync::Arc;
use std::time::Duration;

use m7s_rs::stream::StreamManager;
use m7s_sdk::EngineContext;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::rtp_transceiver::rtp_codec::RTCRtpCodecCapability;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;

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
async fn whip_delete_teardown() {
    let streams = StreamManager::new(5);
    let whip = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = whip.local_addr().unwrap().port();
    let ctx =
        EngineContext::new("whip", "http://127.0.0.1", "rtsp://127.0.0.1").with_streams(streams);
    tokio::spawn(m7s_plugin_webrtc::whip::run_with_context(whip, ctx));
    tokio::time::sleep(Duration::from_millis(100)).await;

    let mut media = MediaEngine::default();
    media.register_default_codecs().unwrap();
    let api = APIBuilder::new().with_media_engine(media).build();
    let pc = api
        .new_peer_connection(webrtc::peer_connection::configuration::RTCConfiguration::default())
        .await
        .unwrap();
    let track = Arc::new(TrackLocalStaticSample::new(
        RTCRtpCodecCapability {
            mime_type: "video/H264".to_string(),
            clock_rate: 90_000,
            ..Default::default()
        },
        "video".to_string(),
        "publisher".to_string(),
    ));
    pc.add_transceiver_from_track(track, None).await.unwrap();
    let offer = pc.create_offer(None).await.unwrap();
    let mut gather = pc.gathering_complete_promise().await;
    pc.set_local_description(offer).await.unwrap();
    let _ = gather.recv().await;
    let offer = pc.local_description().await.unwrap();
    let response = tokio::time::timeout(
        Duration::from_secs(10),
        http(port, "POST", "/whip/live/pub", &offer.sdp),
    )
    .await
    .expect("WHIP POST timeout");
    assert!(response.starts_with("HTTP/1.1 201"), "{response}");
    let location = response
        .lines()
        .find_map(|l| l.strip_prefix("Location: "))
        .expect("Location header")
        .trim()
        .to_string();
    assert!(location.starts_with("/whip/live/pub/"), "{location}");
    let deleted = http(port, "DELETE", &location, "").await;
    assert!(deleted.starts_with("HTTP/1.1 200"), "{deleted}");
    let again = http(port, "DELETE", &location, "").await;
    assert!(again.starts_with("HTTP/1.1 404"), "{again}");
}
