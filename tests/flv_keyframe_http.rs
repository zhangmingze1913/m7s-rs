use std::sync::Arc;
use std::time::Duration;

use m7s_rs::cluster::Cluster;
use m7s_rs::config::{ClusterConfig, HlsConfig};
use m7s_rs::flv::FlvTag;
use m7s_rs::hls::HlsManager;
use m7s_rs::http::{AppState, run as http_run};
use m7s_rs::stream::StreamManager;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn video(timestamp: u32, data: Vec<u8>) -> Arc<FlvTag> {
    Arc::new(FlvTag::new(9, timestamp, data))
}

#[test]
fn flv_waits_for_keyframe_before_sending_video() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let streams = StreamManager::new(5);
            let stream = streams.get_or_create("live", "keygate");
            // Config + inter frames only: no decodable start yet.
            stream.push(video(0, vec![0x17, 0, 0, 0]));
            stream.push(video(40, vec![0x27, 1, 1, 1]));
            stream.push(video(80, vec![0x27, 1, 1, 1]));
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
                node_id: "flv-keygate".to_string(),
                api_token: String::new(),
            };
            tokio::spawn(http_run(listener, state));

            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(b"GET /flv/live/keygate.flv HTTP/1.1\r\nHost: t\r\n\r\n")
                .await
                .unwrap();

            // The HTTP/FLV header may arrive immediately, but no video tag may be
            // sent until a keyframe exists.
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let deadline = tokio::time::Instant::now() + Duration::from_millis(250);
            while tokio::time::Instant::now() < deadline {
                match tokio::time::timeout(Duration::from_millis(50), s.read(&mut chunk)).await {
                    Ok(Ok(n)) if n > 0 => buf.extend_from_slice(&chunk[..n]),
                    _ => break,
                }
            }
            assert!(!buf.windows(3).any(|w| w == b"FLV") || !has_playable_video(&buf));

            // A keyframe unlocks video for the waiting viewer.
            stream.push(video(4000, vec![0x17, 1, 2, 3]));
            stream.push(video(4040, vec![0x27, 1, 2, 3]));
            let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
            let mut seen_video = false;
            while tokio::time::Instant::now() < deadline && !seen_video {
                match tokio::time::timeout(Duration::from_millis(200), s.read(&mut chunk)).await {
                    Ok(Ok(n)) if n > 0 => {
                        buf.extend_from_slice(&chunk[..n]);
                        seen_video = has_playable_video(&buf);
                    }
                    _ => break,
                }
            }
            assert!(seen_video, "no video tag after keyframe");
            let first_video = first_playable_video(&buf).expect("video tag");
            assert_eq!(first_video[0], 0x17, "viewer must start at a keyframe");
        });
}

fn has_playable_video(buf: &[u8]) -> bool {
    first_playable_video(buf).is_some()
}

fn first_playable_video(buf: &[u8]) -> Option<&[u8]> {
    let mut start = buf.windows(3).position(|w| w == b"FLV")? + 9 + 4;
    loop {
        if buf.len() < start + 11 {
            return None;
        }
        let size = ((buf[start + 1] as usize) << 16)
            | ((buf[start + 2] as usize) << 8)
            | buf[start + 3] as usize;
        if buf.len() < start + 11 + size + 4 {
            return None;
        }
        if buf[start] == 9 && size > 1 && buf[start + 12] != 0 {
            return Some(&buf[start + 11..start + 11 + size]);
        }
        start += 11 + size + 4;
    }
}
