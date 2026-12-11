use std::sync::Arc;
use std::time::Duration;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use m7s_sdk::StreamApi;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::rtp_transceiver::RTCRtpTransceiverInit;
use webrtc::rtp_transceiver::rtp_codec::{RTCRtpCodecCapability, RTPCodecType};
use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;

async fn read_frame(s: &mut TcpStream) -> String {
    let mut head = [0u8; 2];
    s.read_exact(&mut head).await.unwrap();
    let mut len = (head[1] & 0x7f) as usize;
    if len == 126 {
        let mut b = [0u8; 2];
        s.read_exact(&mut b).await.unwrap();
        len = u16::from_be_bytes(b) as usize;
    }
    let mut payload = vec![0u8; len];
    s.read_exact(&mut payload).await.unwrap();
    String::from_utf8_lossy(&payload).to_string()
}

async fn connect(port: u16) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = "GET /webrtc/batchv2 HTTP/1.1\r\nHost: t\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
    s.write_all(req.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut b = [0u8; 1];
        s.read_exact(&mut b).await.unwrap();
        head.push(b[0]);
    }
    assert!(
        String::from_utf8_lossy(&head).contains("101 Switching Protocols"),
        "{}",
        String::from_utf8_lossy(&head)
    );
    s
}

async fn send_text(s: &mut TcpStream, text: &str) {
    let bytes = text.as_bytes();
    let mask = [1u8, 2, 3, 4];
    let mut frame = vec![0x81];
    if bytes.len() < 126 {
        frame.push(0x80 | bytes.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, b) in bytes.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    s.write_all(&frame).await.unwrap();
}

#[tokio::test]
async fn batchv2_offer_ping_stream_list() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let streams = StreamManager::new(5);
    let sub = streams.stream("live", "sub").unwrap();
    let mut cfg = vec![
        0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e,
    ];
    cfg.extend_from_slice(&[1, 0, 4, 0x68, 1, 2, 3]);
    sub.push_tag(9, 0, cfg);
    sub.push_tag(9, 0, vec![0x17, 1, 0, 0, 0, 0, 0, 0, 3, 0x65, 1, 2]);
    let sub2 = streams.stream("live", "sub2").unwrap();
    let mut cfg2 = vec![
        0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e,
    ];
    cfg2.extend_from_slice(&[1, 0, 4, 0x68, 1, 2, 3]);
    sub2.push_tag(9, 0, cfg2);
    sub2.push_tag(9, 0, vec![0x17, 1, 0, 0, 0, 0, 0, 0, 3, 0x65, 1, 2]);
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
        node_id: "batchv2".to_string(),
        api_token: String::new(),
    };
    tokio::spawn(http_run(listener, state));

    let mut media = MediaEngine::default();
    media.register_default_codecs().unwrap();
    let api = APIBuilder::new().with_media_engine(media).build();
    let pc = api
        .new_peer_connection(webrtc::peer_connection::configuration::RTCConfiguration::default())
        .await
        .unwrap();
    pc.add_transceiver_from_kind(
        RTPCodecType::Video,
        Some(RTCRtpTransceiverInit {
            direction: RTCRtpTransceiverDirection::Recvonly,
            send_encodings: Vec::new(),
        }),
    )
    .await
    .unwrap();
    let offer = pc.create_offer(None).await.unwrap();
    let mut gather = pc.gathering_complete_promise().await;
    pc.set_local_description(offer).await.unwrap();
    let _ = gather.recv().await;
    let offer = pc.local_description().await.unwrap();

    let mut ws = connect(port).await;
    let msg = serde_json::json!({"type":"offer","sdp":offer.sdp});
    send_text(&mut ws, &msg.to_string()).await;
    let answer = tokio::time::timeout(Duration::from_secs(10), read_frame(&mut ws))
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(value["type"], "answer", "{answer}");
    assert!(value["sdp"].as_str().unwrap().contains("m=video"));

    pc.add_transceiver_from_kind(
        RTPCodecType::Video,
        Some(RTCRtpTransceiverInit {
            direction: RTCRtpTransceiverDirection::Recvonly,
            send_encodings: Vec::new(),
        }),
    )
    .await
    .unwrap();
    pc.add_transceiver_from_kind(
        RTPCodecType::Video,
        Some(RTCRtpTransceiverInit {
            direction: RTCRtpTransceiverDirection::Recvonly,
            send_encodings: Vec::new(),
        }),
    )
    .await
    .unwrap();
    let offer2 = pc.create_offer(None).await.unwrap();
    let mut gather2 = pc.gathering_complete_promise().await;
    pc.set_local_description(offer2).await.unwrap();
    let _ = gather2.recv().await;
    let offer2 = pc.local_description().await.unwrap();
    let subscribe = serde_json::json!({
        "type":"subscribe",
        "offer":offer2.sdp,
        "streamList":["live/sub","live/sub2"]
    });
    send_text(&mut ws, &subscribe.to_string()).await;
    let answer2 = tokio::time::timeout(Duration::from_secs(15), read_frame(&mut ws))
        .await
        .expect("subscribe answer timeout");
    let value2: serde_json::Value = serde_json::from_str(&answer2).unwrap();
    assert_eq!(value2["type"], "answer", "{answer2}");
    assert!(
        value2["sdp"].as_str().unwrap().matches("m=video").count() >= 2,
        "{answer2}"
    );
    let answer2_desc =
        webrtc::peer_connection::sdp::session_description::RTCSessionDescription::answer(
            value2["sdp"].as_str().unwrap().to_string(),
        )
        .unwrap();
    pc.set_remote_description(answer2_desc).await.unwrap();
    let offer3 = pc.create_offer(None).await.unwrap();
    let mut gather3 = pc.gathering_complete_promise().await;
    pc.set_local_description(offer3).await.unwrap();
    let _ = gather3.recv().await;
    let offer3 = pc.local_description().await.unwrap();
    let unsubscribe = serde_json::json!({
        "type":"unsubscribe",
        "offer":offer3.sdp,
        "streamList":["live/sub2"]
    });
    send_text(&mut ws, &unsubscribe.to_string()).await;
    let answer3 = tokio::time::timeout(Duration::from_secs(15), read_frame(&mut ws))
        .await
        .expect("unsubscribe answer timeout");
    let value3: serde_json::Value = serde_json::from_str(&answer3).unwrap();
    assert_eq!(value3["type"], "answer", "{answer3}");

    let publish_track = Arc::new(TrackLocalStaticSample::new(
        RTCRtpCodecCapability {
            mime_type: "video/H264".to_string(),
            clock_rate: 90_000,
            ..Default::default()
        },
        "video".to_string(),
        "publisher".to_string(),
    ));
    pc.add_transceiver_from_track(
        publish_track,
        Some(RTCRtpTransceiverInit {
            direction: RTCRtpTransceiverDirection::Sendonly,
            send_encodings: Vec::new(),
        }),
    )
    .await
    .unwrap();
    let offer4 = pc.create_offer(None).await.unwrap();
    let mut gather4 = pc.gathering_complete_promise().await;
    pc.set_local_description(offer4).await.unwrap();
    let _ = gather4.recv().await;
    let offer4 = pc.local_description().await.unwrap();
    let publish = serde_json::json!({
        "type":"publish",
        "offer":offer4.sdp,
        "streamPath":"live/pubtest"
    });
    send_text(&mut ws, &publish.to_string()).await;
    let answer4 = tokio::time::timeout(Duration::from_secs(15), read_frame(&mut ws))
        .await
        .expect("publish answer timeout");
    let value4: serde_json::Value = serde_json::from_str(&answer4).unwrap();
    assert_eq!(value4["type"], "answer", "{answer4}");
    assert!(streams.get("live", "pubtest").is_some());

    send_text(&mut ws, r#"{"type":"ping"}"#).await;
    let pong = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut ws))
        .await
        .unwrap();
    assert!(pong.contains("pong"), "{pong}");

    send_text(&mut ws, r#"{"type":"getStreamList"}"#).await;
    let list = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut ws))
        .await
        .unwrap();
    assert!(list.contains("streamList"), "{list}");
}
