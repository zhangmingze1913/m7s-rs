use std::time::Duration;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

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

async fn connect(port: u16, room: &str, user: &str) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!(
        "GET /room/{room}/{user} HTTP/1.1\r\nHost: t\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut b = [0u8; 1];
        s.read_exact(&mut b).await.unwrap();
        head.push(b[0]);
        assert!(head.len() < 8192);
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
    let mut frame = vec![0x81, 0x80 | bytes.len() as u8];
    frame.extend_from_slice(&mask);
    for (i, b) in bytes.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    s.write_all(&frame).await.unwrap();
}

#[tokio::test]
async fn room_ws_join_msg_leave() {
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
        node_id: "room-ws".to_string(),
        api_token: String::new(),
    };
    tokio::spawn(http_run(listener, state));

    let mut u1 = connect(port, "test", "u1").await;
    let joined = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut u1))
        .await
        .unwrap();
    assert!(joined.contains("\"event\":\"joined\""), "{joined}");
    assert!(joined.contains("token"), "{joined}");

    let mut u2 = connect(port, "test", "u2").await;
    let joined2 = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut u2))
        .await
        .unwrap();
    assert!(joined2.contains("\"event\":\"joined\""), "{joined2}");
    assert!(joined2.contains("u1"), "{joined2}");

    let userjoin = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut u1))
        .await
        .unwrap();
    assert!(
        userjoin.contains("userjoin") && userjoin.contains("u2"),
        "{userjoin}"
    );

    send_text(&mut u1, "hello-room").await;
    let msg = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut u2))
        .await
        .unwrap();
    assert!(msg.contains("msg") && msg.contains("hello-room"), "{msg}");

    send_text(&mut u1, "ping").await;
    let mut pong = String::new();
    for _ in 0..5 {
        let frame = tokio::time::timeout(Duration::from_secs(2), read_frame(&mut u1))
            .await
            .unwrap();
        if frame == "pong" {
            pong = frame;
            break;
        }
    }
    assert_eq!(pong, "pong");
}
