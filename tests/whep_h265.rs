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

async fn post_sdp(port: u16, sdp: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "POST /whep/live/h265 HTTP/1.1\r\nHost: t\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        sdp.len(),
        sdp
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
async fn whep_h265_answers_with_packetizer_track() {
    let streams = StreamManager::new(5);
    let stream = streams.stream("live", "h265").unwrap();
    let mut cfg = vec![0x90, b'h', b'v', b'c', b'1', 0x01, 0x42, 0x01];
    cfg.extend_from_slice(&[0x22, 0, 1, 2, 3, 4]);
    stream.push_tag(9, 0, cfg);
    let mut key = vec![0x91, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    key.extend_from_slice(&[0, 0, 0, 2, 0x26, 0x01]);
    stream.push_tag(9, 0, key);

    let whep = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = whep.local_addr().unwrap().port();
    let ctx = EngineContext::new("h265", "http://127.0.0.1", "rtsp://127.0.0.1")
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
    let patched = offer
        .sdp
        .replace("a=rtpmap:102 H264/90000", "a=rtpmap:102 H265/90000");
    let response = tokio::time::timeout(Duration::from_secs(15), post_sdp(port, &patched))
        .await
        .expect("WHEP H265 response timeout");
    assert!(response.starts_with("HTTP/1.1 201"), "{response}");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or("");
    assert!(body.to_ascii_uppercase().contains("H265"), "{body}");
}
