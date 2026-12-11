use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use m7s_rs::stream::StreamManager;
use m7s_sdk::{EngineContext, StreamApi};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::rtp_transceiver::RTCRtpTransceiverInit;
use webrtc::rtp_transceiver::rtp_codec::RTPCodecType;
use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;

fn client_api() -> webrtc::api::API {
    let mut media = MediaEngine::default();
    media.register_default_codecs().unwrap();
    APIBuilder::new().with_media_engine(media).build()
}

async fn post_sdp(port: u16, sdp: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "POST /whep/live/dc HTTP/1.1\r\nHost: t\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        sdp.len(),
        sdp
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf).to_string()
}

#[tokio::test]
async fn whep_data_channel_ping_pong() {
    let streams = StreamManager::new(5);
    let stream = streams.stream("live", "dc").unwrap();
    let mut cfg = vec![
        0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e,
    ];
    cfg.extend_from_slice(&[1, 0, 4, 0x68, 1, 2, 3]);
    stream.push_tag(9, 0, cfg);
    stream.push_tag(9, 0, vec![0x17, 1, 0, 0, 0, 0, 0, 0, 3, 0x65, 1, 2]);

    let whep = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = whep.local_addr().unwrap().port();
    let ctx = EngineContext::new("dc", "http://127.0.0.1", "rtsp://127.0.0.1")
        .with_streams(streams.clone());
    tokio::spawn(m7s_plugin_webrtc::whep::run_with_context(whep, ctx));

    let api = client_api();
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
    let opened = Arc::new(AtomicBool::new(false));
    let pong = Arc::new(AtomicBool::new(false));
    let dc = client.create_data_channel("test", None).await.unwrap();
    {
        let opened = opened.clone();
        dc.on_open(Box::new(move || {
            let opened = opened.clone();
            Box::pin(async move {
                opened.store(true, Ordering::SeqCst);
            })
        }));
    }
    {
        let pong = pong.clone();
        dc.on_message(Box::new(move |msg| {
            let pong = pong.clone();
            Box::pin(async move {
                if String::from_utf8_lossy(&msg.data) == "pong" {
                    pong.store(true, Ordering::SeqCst);
                }
            })
        }));
    }
    let offer = client.create_offer(None).await.unwrap();
    let mut gather = client.gathering_complete_promise().await;
    client.set_local_description(offer).await.unwrap();
    let _ = gather.recv().await;
    let offer = client.local_description().await.unwrap();
    assert!(offer.sdp.contains("m=application"));
    let response = post_sdp(port, &offer.sdp).await;
    assert!(response.starts_with("HTTP/1.1 201"), "{response}");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or("");
    let answer = webrtc::peer_connection::sdp::session_description::RTCSessionDescription::answer(
        body.to_string(),
    )
    .unwrap();
    client.set_remote_description(answer).await.unwrap();
    let mut connected = false;
    for _ in 0..50 {
        if client.connection_state() == RTCPeerConnectionState::Connected {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(connected);
    for _ in 0..20 {
        if opened.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(opened.load(Ordering::SeqCst));
    dc.send_text("ping").await.unwrap();
    for _ in 0..30 {
        if pong.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(pong.load(Ordering::SeqCst));
}
