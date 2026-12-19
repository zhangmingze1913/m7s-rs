//! Minimal WHEP (WebRTC-HTTP Egress Protocol) endpoint.
//!
//! `POST /whep/<app>/<name>` with an SDP offer returns an SDP answer.
//! H.264 FLV tags are repacketized to Annex B and written to a WebRTC track.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::api::setting_engine::SettingEngine;
use webrtc::ice_transport::ice_candidate_type::RTCIceCandidateType;
use webrtc::media::Sample;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtp_transceiver::rtp_codec::{
    RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType,
};
use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;
use webrtc::track::track_local::TrackLocal;
use webrtc::track::track_local::track_local_static_rtp::TrackLocalStaticRTP;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;

use m7s_sdk::{StreamApi, TagStream};

type SessionMap = Mutex<HashMap<String, (String, Arc<webrtc::peer_connection::RTCPeerConnection>)>>;

fn sessions() -> &'static SessionMap {
    static SESSIONS: OnceLock<SessionMap> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn new_session_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "whep-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

pub async fn run_with_context(listener: TcpListener, ctx: m7s_sdk::EngineContext) -> Result<()> {
    let streams = ctx
        .stream_api()
        .ok_or_else(|| anyhow::anyhow!("EngineContext missing streams"))?;
    run(listener, streams).await
}

pub async fn run(listener: TcpListener, streams: Arc<dyn StreamApi>) -> Result<()> {
    log::info!("WHEP listening on {}", listener.local_addr()?);
    loop {
        let (socket, peer) = listener.accept().await?;
        let Some(guard) = m7s_sdk::connections::try_acquire() else {
            drop(socket);
            continue;
        };
        let streams = streams.clone();
        tokio::spawn(async move {
            let _guard = guard;
            if let Err(e) = handle(socket, streams).await {
                log::debug!("WHEP {peer}: {e:#}");
            }
        });
    }
}

async fn handle(mut socket: TcpStream, streams: Arc<dyn StreamApi>) -> Result<()> {
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            bail!("WHEP closed");
        }
        head.extend_from_slice(&buf[..n]);
        if head.windows(4).any(|w| w == b"\r\n\r\n") || head.len() > 64 * 1024 {
            break;
        }
    }
    let pos = head
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .context("WHEP headers")?;
    let headers = String::from_utf8_lossy(&head[..pos]).to_string();
    let mut body = head[pos + 4..].to_vec();
    let mut lines = headers.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    if method == "OPTIONS" {
        let origin = crate::cors_origin();
        let out = format!(
            "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        socket.write_all(out.as_bytes()).await?;
        socket.flush().await?;
        return Ok(());
    }
    if method == "DELETE" {
        let rest = path.strip_prefix("/whep/").unwrap_or("");
        let mut parts = rest.split('/');
        let app = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("");
        let id = parts.next().unwrap_or("");
        let key = format!("{app}/{name}");
        let removed = if id.is_empty() {
            None
        } else {
            sessions()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(id)
        };
        let closed = if let Some((session_key, pc)) = removed {
            if session_key == key {
                let _ = pc.close().await;
                true
            } else {
                false
            }
        } else {
            false
        };
        return respond(
            &mut socket,
            if closed { 200 } else { 404 },
            if closed {
                "closed"
            } else {
                "session not found"
            },
        )
        .await;
    }
    if method != "POST" {
        return respond(&mut socket, 405, "method not allowed").await;
    }
    let mut content_len = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_len = value.trim().parse().unwrap_or(0);
            }
        }
    }
    while body.len() < content_len {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    let rest = path.strip_prefix("/whep/").unwrap_or("");
    let (app, name) = rest.split_once('/').unwrap_or(("live", "test"));
    let Some(stream) = streams.stream(app, name) else {
        return respond(&mut socket, 404, "stream not found").await;
    };
    let offer = String::from_utf8(body)?;
    let cache: Vec<Arc<m7s_codec::FlvTag>> = stream
        .snapshot()
        .into_iter()
        .map(|t| Arc::new(m7s_codec::FlvTag::new(t.tag_type, t.timestamp, t.data)))
        .collect();
    let mut rx = stream.tap();
    let (sps, pps) = m7s_codec::avc_config(&cache);
    let vcodec = detect_video_codec(&cache);
    let has_video = offer.contains("m=video");
    let has_audio = offer.contains("m=audio");
    // Audio-only streams: clients often still offer a video m=line (Firefox
    // does, without H.264). Attaching our H.264 track there fails
    // "codec is not supported by remote"; answer that transceiver inactive.
    let stream_has_video = cache.iter().any(|t| t.tag_type == 9);
    let audio_asc = m7s_codec::audio_config(&cache);
    let fmtp = if sps.is_empty() || vcodec != VideoCodec::H264 {
        String::new()
    } else {
        format!(
            "packetization-mode=1;sprop-parameter-sets={},{}",
            STANDARD.encode(&sps),
            STANDARD.encode(&pps)
        )
    };

    let key = format!("{app}/{name}");
    let mut media = MediaEngine::default();
    media.register_default_codecs()?;
    for typ in [
        webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Video,
        webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Audio,
    ] {
        media.register_header_extension(
            webrtc::rtp_transceiver::rtp_codec::RTCRtpHeaderExtensionCapability {
                uri: "http://www.ietf.org/id/draft-holmer-rmcat-transport-wide-cc-extensions-01"
                    .to_string(),
            },
            typ,
            None,
        )?;
    }
    let mut setting = SettingEngine::default();
    // Advertise the real local interface IPs by default. Forcing a NAT 1:1
    // mapping (previously defaulted to 127.0.0.1 even with no public IP) made
    // the browser try a rewritten candidate first and only connect after ~15 s
    // (server ICE checking -> connected), while WHIP (no NAT mapping) connects
    // immediately. Only enable the mapping when M7S_WEBRTC_PUBLIC_IP is set
    // to a non-empty public address for real 1:1 NAT deployments.
    let public_ip = std::env::var("M7S_WEBRTC_PUBLIC_IP").unwrap_or_default();
    if !public_ip.is_empty() {
        setting.set_nat_1to1_ips(vec![public_ip], RTCIceCandidateType::Host);
    }
    crate::apply_udp_port_range(&mut setting);
    crate::apply_ip_filter(&mut setting);
    crate::apply_network_types(&mut setting);
    crate::apply_interface_filter(&mut setting);
    if vcodec == VideoCodec::H265 {
        media.register_codec(
            RTCRtpCodecParameters {
                capability: RTCRtpCodecCapability {
                    mime_type: "video/H265".to_string(),
                    clock_rate: 90_000,
                    ..Default::default()
                },
                payload_type: crate::h265::H265_PAYLOAD_TYPE,
                ..Default::default()
            },
            RTPCodecType::Video,
        )?;
    }
    let api = APIBuilder::new()
        .with_media_engine(media)
        .with_interceptor_registry(crate::registry(&key))
        .with_setting_engine(setting)
        .build();
    let pc = Arc::new(api.new_peer_connection(crate::rtc_config()).await?);
    let session_id = new_session_id();
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(session_id.clone(), (format!("{app}/{name}"), pc.clone()));
    let video_capability = RTCRtpCodecCapability {
        mime_type: vcodec.mime().to_string(),
        clock_rate: 90_000,
        sdp_fmtp_line: fmtp.clone(),
        ..Default::default()
    };
    let sample_track: Option<Arc<TrackLocalStaticSample>> = if vcodec == VideoCodec::H265 {
        None
    } else {
        Some(Arc::new(TrackLocalStaticSample::new(
            video_capability.clone(),
            "video".to_string(),
            "m7s".to_string(),
        )))
    };
    let rtp_track: Option<Arc<TrackLocalStaticRTP>> = if vcodec == VideoCodec::H265 {
        Some(Arc::new(TrackLocalStaticRTP::new(
            video_capability,
            "video".to_string(),
            "m7s".to_string(),
        )))
    } else {
        None
    };
    if vcodec == VideoCodec::H265 && std::env::var("M7S_WEBRTC_H265").ok().as_deref() == Some("0") {
        respond(&mut socket, 501, "H265 WHEP disabled by M7S_WEBRTC_H265=0").await?;
        return Ok(());
    }
    let has_application = offer.to_ascii_lowercase().contains("m=application");
    let upper = offer.to_ascii_uppercase();
    let opus_offered = upper.contains("OPUS");
    let pcmu_offered = upper.contains("PCMU");
    let audio_track: Option<Arc<TrackLocalStaticSample>> =
        if !has_audio || audio_asc.is_empty() || (!opus_offered && !pcmu_offered) {
            None
        } else {
            let capability = if opus_offered {
                RTCRtpCodecCapability {
                    mime_type: "audio/opus".to_string(),
                    clock_rate: 48_000,
                    channels: 1,
                    ..Default::default()
                }
            } else {
                RTCRtpCodecCapability {
                    mime_type: "audio/PCMU".to_string(),
                    clock_rate: 8_000,
                    channels: 1,
                    ..Default::default()
                }
            };
            Some(Arc::new(TrackLocalStaticSample::new(
                capability,
                "audio".to_string(),
                "m7s".to_string(),
            )))
        };
    let video_track: Arc<dyn TrackLocal + Send + Sync> = match (&sample_track, &rtp_track) {
        (Some(sample), _) => sample.clone(),
        (_, Some(rtp)) => rtp.clone(),
        _ => bail!("no video track"),
    };
    log::info!(
        "WHEP offer candidates={}",
        offer.matches("a=candidate").count()
    );
    if has_application {
        pc.on_data_channel(Box::new(move |dc| {
            let reply = dc.clone();
            dc.on_message(Box::new(move |msg| {
                let reply = reply.clone();
                Box::pin(async move {
                    if msg.is_string {
                        let text = String::from_utf8_lossy(&msg.data).to_string();
                        let out = if text == "ping" {
                            "pong".to_string()
                        } else {
                            text
                        };
                        let _ = reply.send_text(out).await;
                    }
                })
            }));
            Box::pin(async move {})
        }));
    }
    // Attach local media tracks BEFORE applying the browser offer so the
    // sendonly transceivers are established as part of the initial answer
    // (instead of mutating sender tracks/directions after set_remote_description).
    // WHEP is the only direction that took ~15 s to reach ICE connected while
    // WHIP (recvonly answer) connected immediately; see OPTIMIZATION_1_20_1.
    if has_video && stream_has_video {
        pc.add_track(video_track.clone()).await?;
    }
    if let Some(audio) = &audio_track {
        pc.add_track(audio.clone()).await?;
    }
    pc.set_remote_description(RTCSessionDescription::offer(offer)?)
        .await?;
    for transceiver in pc.get_transceivers().await {
        match transceiver.kind() {
            webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Video if has_video => {
                if stream_has_video {
                    transceiver
                        .set_sender_track(transceiver.sender().await, Some(video_track.clone()))
                        .await?;
                    transceiver
                        .set_direction(RTCRtpTransceiverDirection::Sendonly)
                        .await;
                } else {
                    transceiver
                        .set_direction(RTCRtpTransceiverDirection::Inactive)
                        .await;
                }
            }
            webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Audio => {
                if let Some(audio) = &audio_track {
                    transceiver
                        .set_sender_track(transceiver.sender().await, Some(audio.clone()))
                        .await?;
                    transceiver
                        .set_direction(RTCRtpTransceiverDirection::Sendonly)
                        .await;
                } else {
                    transceiver
                        .set_direction(RTCRtpTransceiverDirection::Inactive)
                        .await;
                }
            }
            _ => {}
        }
    }
    let answer = pc.create_answer(None).await?;
    let mut gather = pc.gathering_complete_promise().await;
    pc.set_local_description(answer).await?;
    let _ = tokio::time::timeout(Duration::from_secs(3), gather.recv()).await;
    let local = pc.local_description().await.context("WHEP answer")?;
    respond_created(
        &mut socket,
        &local.sdp,
        &format!("/whep/{app}/{name}/{session_id}"),
    )
    .await?;
    // Return the 201 answer immediately and close the HTTP connection. Waiting
    // here for ICE/DTLS to connect (up to 20 s) kept the HTTP response socket
    // open; reverse proxies that forward a `Connection: close` response only
    // after EOF then held the answer for ~15 s, so the browser could not start
    // its ICE checks until the fallback timer. All post-connect work runs in a
    // background task instead.
    tokio::spawn(async move {
        for _ in 0..200 {
            if pc.connection_state() == RTCPeerConnectionState::Connected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if let Some(audio) = audio_track {
            let audio_stream = stream.clone();
            tokio::spawn(audio_feed(audio_stream, audio, audio_asc, opus_offered));
        }
        let pc = pc.clone();
        tokio::spawn(async move {
            let mut seq = 0u16;
            for tag in cache {
                if let Err(e) = feed_video(
                    &sample_track,
                    &rtp_track,
                    &tag,
                    &mut seq,
                    &sps,
                    &pps,
                    vcodec,
                )
                .await
                {
                    log::error!("WHEP video feed: {e}");
                    stream.leave();
                }
            }
            loop {
                match rx.recv().await {
                    Ok(tag) => {
                        let tag =
                            m7s_codec::FlvTag::new(tag.tag_type, tag.timestamp, tag.data.clone());
                        if let Err(e) = feed_video(
                            &sample_track,
                            &rtp_track,
                            &tag,
                            &mut seq,
                            &sps,
                            &pps,
                            vcodec,
                        )
                        .await
                        {
                            log::error!("WHEP video feed: {e}");
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            stream.leave();
            let _ = pc.close().await;
        });
    });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum VideoCodec {
    H264,
    H265,
    Vp8,
    Vp9,
    Av1,
}

impl VideoCodec {
    fn mime(self) -> &'static str {
        match self {
            VideoCodec::H264 => "video/H264",
            VideoCodec::H265 => "video/H265",
            VideoCodec::Vp8 => "video/VP8",
            VideoCodec::Vp9 => "video/VP9",
            VideoCodec::Av1 => "video/AV1",
        }
    }
}

fn detect_video_codec(cache: &[Arc<m7s_codec::FlvTag>]) -> VideoCodec {
    for tag in cache {
        if tag.tag_type != 9 || tag.data.len() < 5 {
            continue;
        }
        if tag.data[0] & 0x80 != 0 {
            return match &tag.data[1..5] {
                b"hvc1" | b"hev1" => VideoCodec::H265,
                b"vp08" => VideoCodec::Vp8,
                b"vp09" => VideoCodec::Vp9,
                b"av01" => VideoCodec::Av1,
                _ => VideoCodec::H264,
            };
        }
        if tag.data[0] & 0x0f == 7 {
            return VideoCodec::H264;
        }
    }
    VideoCodec::H264
}

async fn feed_video(
    sample: &Option<Arc<TrackLocalStaticSample>>,
    rtp: &Option<Arc<TrackLocalStaticRTP>>,
    tag: &m7s_codec::FlvTag,
    seq: &mut u16,
    sps: &[u8],
    pps: &[u8],
    vcodec: VideoCodec,
) -> Result<()> {
    if let Some(track) = rtp {
        if tag.tag_type != 9 || tag.data.len() < 6 || tag.data[0] & 1 == 0 {
            return Ok(());
        }
        for packet in crate::h265::packetize_frame(&tag.data[5..], seq, tag.timestamp) {
            track.write_rtp_with_extensions(&packet, &[]).await?;
        }
        return Ok(());
    }
    if let Some(track) = sample {
        return feed_tag(track, tag, seq, sps, pps, vcodec).await;
    }
    Ok(())
}

async fn feed_tag(
    track: &TrackLocalStaticSample,
    tag: &m7s_codec::FlvTag,
    seq: &mut u16,
    sps: &[u8],
    pps: &[u8],
    vcodec: VideoCodec,
) -> Result<()> {
    if vcodec != VideoCodec::H264 {
        if tag.tag_type != 9 || tag.data.len() < 6 || tag.data[0] & 1 == 0 {
            return Ok(());
        }
        *seq = seq.wrapping_add(1);
        track
            .write_sample(&Sample {
                data: Bytes::copy_from_slice(&tag.data[5..]),
                duration: Duration::from_millis(40),
                ..Default::default()
            })
            .await?;
        return Ok(());
    }
    if tag.tag_type != 9 || tag.data.len() < 5 || (tag.data[0] & 0x0f) != 7 || tag.data[1] != 1 {
        return Ok(());
    }
    let mut annexb = Vec::new();
    if (tag.data[0] >> 4) == 1 && !sps.is_empty() {
        annexb.extend_from_slice(&[0, 0, 0, 1]);
        annexb.extend_from_slice(sps);
        annexb.extend_from_slice(&[0, 0, 0, 1]);
        annexb.extend_from_slice(pps);
    }
    let mut pos = 5;
    while pos + 4 <= tag.data.len() {
        let len = u32::from_be_bytes(tag.data[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if len == 0 || pos + len > tag.data.len() {
            break;
        }
        annexb.extend_from_slice(&[0, 0, 0, 1]);
        annexb.extend_from_slice(&tag.data[pos..pos + len]);
        pos += len;
    }
    if annexb.is_empty() {
        return Ok(());
    }
    *seq = seq.wrapping_add(1);
    if *seq % 50 == 0 {
        log::info!("WHEP H264 samples={seq}");
    }
    track
        .write_sample(&Sample {
            data: Bytes::from(annexb),
            duration: Duration::from_millis(40),
            ..Default::default()
        })
        .await?;
    Ok(())
}

/// Attach one video track per requested stream to free video transceivers.
/// Used by the BatchV2 subscribe path.
pub struct AttachedStream {
    pub path: String,
    pub track: Arc<dyn TrackLocal + Send + Sync>,
}

pub async fn attach_streams(
    pc: &Arc<webrtc::peer_connection::RTCPeerConnection>,
    streams: &Arc<dyn StreamApi>,
    paths: &[String],
) -> Result<Vec<AttachedStream>> {
    let mut attached = Vec::new();
    for path in paths {
        let Some((app, name)) = path.split_once('/') else {
            continue;
        };
        let Some(stream) = streams.stream(app, name) else {
            continue;
        };
        let cache: Vec<Arc<m7s_codec::FlvTag>> = stream
            .snapshot()
            .into_iter()
            .map(|t| Arc::new(m7s_codec::FlvTag::new(t.tag_type, t.timestamp, t.data)))
            .collect();
        let vcodec = detect_video_codec(&cache);
        if vcodec == VideoCodec::H265 {
            continue;
        }
        let (sps, pps) = m7s_codec::avc_config(&cache);
        let fmtp = if sps.is_empty() || vcodec != VideoCodec::H264 {
            String::new()
        } else {
            format!(
                "packetization-mode=1;sprop-parameter-sets={},{}",
                STANDARD.encode(&sps),
                STANDARD.encode(&pps)
            )
        };
        let track: Arc<TrackLocalStaticSample> = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: vcodec.mime().to_string(),
                clock_rate: 90_000,
                sdp_fmtp_line: fmtp,
                ..Default::default()
            },
            "video".to_string(),
            "m7s".to_string(),
        ));
        let mut target = None;
        for transceiver in pc.get_transceivers().await {
            if transceiver.kind() == webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Video
                && transceiver.sender().await.track().await.is_none()
            {
                target = Some(transceiver);
                break;
            }
        }
        let Some(transceiver) = target else {
            continue;
        };
        transceiver
            .set_sender_track(
                transceiver.sender().await,
                Some(track.clone() as Arc<dyn TrackLocal + Send + Sync>),
            )
            .await?;
        transceiver
            .set_direction(RTCRtpTransceiverDirection::Sendonly)
            .await;
        let mut rx = stream.tap();
        let feed = track.clone();
        tokio::spawn(async move {
            let mut seq = 0u16;
            for tag in cache {
                let tag = m7s_codec::FlvTag::new(tag.tag_type, tag.timestamp, tag.data.clone());
                if feed_tag(&feed, &tag, &mut seq, &sps, &pps, vcodec)
                    .await
                    .is_err()
                {
                    stream.leave();
                    return;
                }
            }
            loop {
                match rx.recv().await {
                    Ok(tag) => {
                        let tag =
                            m7s_codec::FlvTag::new(tag.tag_type, tag.timestamp, tag.data.clone());
                        if feed_tag(&feed, &tag, &mut seq, &sps, &pps, vcodec)
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            stream.leave();
        });
        attached.push(AttachedStream {
            path: path.clone(),
            track: track.clone(),
        });
    }
    Ok(attached)
}

/// Detach a previously attached track from its video transceiver.
pub async fn detach_stream(
    pc: &Arc<webrtc::peer_connection::RTCPeerConnection>,
    track: &Arc<dyn TrackLocal + Send + Sync>,
) -> bool {
    for transceiver in pc.get_transceivers().await {
        if transceiver.kind() != webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Video {
            continue;
        }
        let Some(current) = transceiver.sender().await.track().await else {
            continue;
        };
        if Arc::ptr_eq(&current, track) {
            if transceiver
                .set_sender_track(transceiver.sender().await, None)
                .await
                .is_ok()
            {
                transceiver
                    .set_direction(RTCRtpTransceiverDirection::Inactive)
                    .await;
                return true;
            }
        }
    }
    false
}

async fn respond(socket: &mut TcpStream, status: u16, body: &str) -> Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        404 => "Not Found",
        405 => "Method Not Allowed",
        501 => "Not Implemented",
        _ => "OK",
    };
    let origin = crate::cors_origin();
    let out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/sdp\r\nAccess-Control-Allow-Origin: {origin}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(out.as_bytes()).await?;
    socket.flush().await?;
    Ok(())
}

async fn respond_created(socket: &mut TcpStream, body: &str, location: &str) -> Result<()> {
    let origin = crate::cors_origin();
    let out = format!(
        "HTTP/1.1 201 Created\r\nContent-Type: application/sdp\r\nAccess-Control-Allow-Origin: {origin}\r\nLocation: {location}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(out.as_bytes()).await?;
    socket.flush().await?;
    Ok(())
}

async fn audio_feed(
    stream: Arc<dyn TagStream>,
    track: Arc<TrackLocalStaticSample>,
    asc: Vec<u8>,
    opus: bool,
) {
    let cache: Vec<Arc<m7s_codec::FlvTag>> = stream
        .snapshot()
        .into_iter()
        .map(|t| Arc::new(m7s_codec::FlvTag::new(t.tag_type, t.timestamp, t.data)))
        .collect();
    let mut rx = stream.tap();
    let ffmpeg = std::env::var("M7S_FFMPEG").unwrap_or_else(|_| {
        if cfg!(windows) && std::path::Path::new("node_modules/ffmpeg-static/ffmpeg.exe").exists() {
            "node_modules/ffmpeg-static/ffmpeg.exe".to_string()
        } else {
            "ffmpeg".to_string()
        }
    });
    let mut args = vec![
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "aac",
        "-i",
        "pipe:0",
    ];
    if opus {
        args.extend([
            "-c:a", "libopus", "-b:a", "32k", "-ar", "48000", "-ac", "1", "-f", "opus", "pipe:1",
        ]);
    } else {
        args.extend(["-f", "s16le", "-ac", "1", "-ar", "8000", "pipe:1"]);
    }
    let mut child = match Command::new(&ffmpeg)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            log::warn!("WHEP audio ffmpeg unavailable: {e}");
            stream.leave();
            return;
        }
    };
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let cfg = asc.clone();
    tokio::spawn(async move {
        for tag in cache {
            if tag.tag_type == 8
                && tag.data.len() > 2
                && tag.data[1] == 1
                && write_adts(&mut stdin, &cfg, &tag.data[2..]).await.is_err()
            {
                return;
            }
        }
        loop {
            match rx.recv().await {
                Ok(tag) => {
                    if tag.tag_type == 8
                        && tag.data.len() > 2
                        && tag.data[1] == 1
                        && write_adts(&mut stdin, &cfg, &tag.data[2..]).await.is_err()
                    {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });

    let mut pcm = Vec::new();
    let mut ogg = Vec::new();
    let mut buf = [0u8; 4096];
    'read: loop {
        let n = match stdout.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if opus {
            ogg.extend_from_slice(&buf[..n]);
            for packet in ogg_packets(&mut ogg) {
                if packet.starts_with(b"OpusHead") || packet.starts_with(b"OpusTags") {
                    continue;
                }
                if track
                    .write_sample(&Sample {
                        data: Bytes::from(packet),
                        duration: Duration::from_millis(20),
                        ..Default::default()
                    })
                    .await
                    .is_err()
                {
                    break 'read;
                }
            }
        } else {
            pcm.extend_from_slice(&buf[..n]);
            while pcm.len() >= 320 {
                let mut out = [0u8; 160];
                for (i, chunk) in pcm.chunks_exact(2).take(160).enumerate() {
                    out[i] = mulaw(i16::from_le_bytes([chunk[0], chunk[1]]));
                }
                pcm.drain(..320);
                if track
                    .write_sample(&Sample {
                        data: Bytes::copy_from_slice(&out),
                        duration: Duration::from_millis(20),
                        ..Default::default()
                    })
                    .await
                    .is_err()
                {
                    break 'read;
                }
            }
        }
    }
    let _ = child.kill().await;
    stream.leave();
}

fn ogg_packets(buf: &mut Vec<u8>) -> Vec<Vec<u8>> {
    let mut packets = Vec::new();
    loop {
        if buf.len() < 27 || &buf[..4] != b"OggS" {
            if buf.len() >= 4 && &buf[..4] != b"OggS" {
                if let Some(pos) = buf.windows(4).position(|w| w == b"OggS") {
                    buf.drain(..pos);
                } else {
                    buf.clear();
                    break;
                }
            } else {
                break;
            }
        }
        if buf.len() < 27 {
            break;
        }
        let nseg = buf[26] as usize;
        if buf.len() < 27 + nseg {
            break;
        }
        let segs = buf[27..27 + nseg].to_vec();
        let payload_len: usize = segs.iter().map(|s| *s as usize).sum();
        let total = 27 + nseg + payload_len;
        if buf.len() < total {
            break;
        }
        let payload = buf[27 + nseg..total].to_vec();
        let mut packet = Vec::new();
        let mut start = 0;
        for seg in segs {
            let len = seg as usize;
            packet.extend_from_slice(&payload[start..start + len]);
            start += len;
            if len < 255 {
                packets.push(std::mem::take(&mut packet));
            }
        }
        buf.drain(..total);
    }
    packets
}

fn adts_header(asc: &[u8], frame_len: usize) -> [u8; 7] {
    let object_type = asc.first().map(|b| (b >> 3) & 0x1f).unwrap_or(2).max(1);
    let profile = (object_type - 1).min(3);
    let freq = asc
        .first()
        .map(|b| ((b & 0x07) << 1) | (asc.get(1).copied().unwrap_or(0) >> 7))
        .unwrap_or(4);
    let chan = asc.get(1).map(|b| (b >> 3) & 0x0f).unwrap_or(2).max(1);
    let len = frame_len + 7;
    [
        0xff,
        0xf1,
        (profile << 6) | (freq << 2) | (chan >> 2),
        ((chan & 3) << 6) | ((len >> 11) as u8 & 0x03),
        (len >> 3) as u8,
        (((len & 7) as u8) << 5) | 0x1f,
        0xfc,
    ]
}
async fn write_adts<W: tokio::io::AsyncWrite + Unpin>(
    w: &mut W,
    asc: &[u8],
    raw: &[u8],
) -> Result<()> {
    if asc.len() < 2 {
        return Ok(());
    }
    let hdr = adts_header(asc, raw.len());
    w.write_all(&hdr).await?;
    w.write_all(raw).await?;
    w.flush().await?;
    Ok(())
}

fn mulaw(sample: i16) -> u8 {
    let mut x = sample as i32;
    let sign = if x < 0 {
        x = -x;
        0x80
    } else {
        0
    };
    if x > 32635 {
        x = 32635;
    }
    x += 0x84;
    let mut exponent = 7;
    let mut mask = 0x4000;
    while exponent > 0 && (x & mask) == 0 {
        exponent -= 1;
        mask >>= 1;
    }
    let mantissa = (x >> (exponent + 3)) & 0x0f;
    (sign | (exponent << 4) | mantissa) as u8
}

#[cfg(test)]
mod codec_tests {
    use super::*;

    fn tags(data: Vec<u8>) -> Vec<Arc<m7s_codec::FlvTag>> {
        vec![Arc::new(m7s_codec::FlvTag::new(9, 0, data))]
    }

    #[test]
    fn adts_header_matches_asc() {
        let h = adts_header(&[0x12, 0x10], 100);
        assert_eq!(h[0], 0xff);
        assert_eq!((h[2] >> 2) & 0x0f, 4);
        assert_eq!(((h[2] & 1) << 2) | (h[3] >> 6), 2);
    }

    #[test]
    fn detects_enhanced_codecs() {
        assert_eq!(
            detect_video_codec(&tags(vec![0x90, b'v', b'p', b'0', b'9', 1])),
            VideoCodec::Vp9
        );
        assert_eq!(
            detect_video_codec(&tags(vec![0x90, b'a', b'v', b'0', b'1', 1])),
            VideoCodec::Av1
        );
        assert_eq!(
            detect_video_codec(&tags(vec![0x90, b'h', b'v', b'c', b'1', 1])),
            VideoCodec::H265
        );
        assert_eq!(
            detect_video_codec(&tags(vec![0x17, 1, 0, 0, 0])),
            VideoCodec::H264
        );
    }
}
