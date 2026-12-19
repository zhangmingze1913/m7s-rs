//! Minimal WHIP ingest: `POST /whip/<app>/<name>` with an SDP offer.
//! Receives H.264 RTP and pushes FLV tags into the shared stream.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use rtp::codecs::h264::H264Packet;
use rtp::packetizer::Depacketizer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;

use m7s_sdk::StreamApi;

pub async fn run_with_context(listener: TcpListener, ctx: m7s_sdk::EngineContext) -> Result<()> {
    let streams = ctx
        .stream_api()
        .ok_or_else(|| anyhow::anyhow!("EngineContext missing streams"))?;
    run(listener, streams).await
}

pub async fn run(listener: TcpListener, streams: Arc<dyn StreamApi>) -> Result<()> {
    log::info!("WHIP listening on {}", listener.local_addr()?);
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
                log::debug!("WHIP {peer}: {e:#}");
            }
        });
    }
}

type WhipSessions =
    Mutex<HashMap<String, (String, Arc<webrtc::peer_connection::RTCPeerConnection>)>>;

fn sessions() -> &'static WhipSessions {
    static SESSIONS: OnceLock<WhipSessions> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn new_session_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "whip-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

async fn handle(mut socket: TcpStream, streams: Arc<dyn StreamApi>) -> Result<()> {
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            bail!("WHIP closed");
        }
        head.extend_from_slice(&buf[..n]);
        if head.windows(4).any(|w| w == b"\r\n\r\n") || head.len() > 64 * 1024 {
            break;
        }
    }
    let pos = head
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .context("WHIP headers")?;
    let headers = String::from_utf8_lossy(&head[..pos]).to_string();
    let mut body = head[pos + 4..].to_vec();
    let mut lines = headers.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    if method == "DELETE" {
        let rest = path.strip_prefix("/whip/").unwrap_or("");
        let mut parts = rest.split('/');
        let app = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("");
        let id = parts.next().unwrap_or("");
        let key = format!("{app}/{name}");
        let removed = sessions()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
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
        return respond(&mut socket, if closed { 200 } else { 404 }, "deleted").await;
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
    let rest = path.strip_prefix("/whip/").unwrap_or("");
    let (app, name) = rest.split_once('/').unwrap_or(("live", "test"));
    let Some(stream) = streams.stream(app, name) else {
        anyhow::bail!("stream seat limit exceeded");
    };
    let offer = String::from_utf8(body)?;

    let key = format!("{app}/{name}");
    let mut media = MediaEngine::default();
    register_whip_codecs(&mut media)?;
    media.register_header_extension(
        webrtc::rtp_transceiver::rtp_codec::RTCRtpHeaderExtensionCapability {
            uri: "http://www.ietf.org/id/draft-holmer-rmcat-transport-wide-cc-extensions-01"
                .to_string(),
        },
        webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Video,
        None,
    )?;
    let mut setting = webrtc::api::setting_engine::SettingEngine::default();
    crate::apply_udp_port_range(&mut setting);
    crate::apply_ip_filter(&mut setting);
    crate::apply_network_types(&mut setting);
    crate::apply_interface_filter(&mut setting);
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

    let _stop = attach_ingest(&pc, stream.clone(), key.clone(), &offer);

    pc.set_remote_description(RTCSessionDescription::offer(offer)?)
        .await?;
    let answer = pc.create_answer(None).await?;
    let mut gather = pc.gathering_complete_promise().await;
    pc.set_local_description(answer).await?;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), gather.recv()).await;
    let local = pc.local_description().await.context("WHIP answer")?;
    respond_created(
        &mut socket,
        &local.sdp,
        &format!("/whip/{app}/{name}/{session_id}"),
    )
    .await
}

pub fn attach_ingest(
    pc: &Arc<webrtc::peer_connection::RTCPeerConnection>,
    stream: Arc<dyn m7s_sdk::TagStream>,
    key: String,
    offer: &str,
) -> Arc<std::sync::atomic::AtomicBool> {
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ingest = stream.clone();
    let selected = crate::simulcast_rid(offer);
    let key_stats = key.clone();
    let stop_ingest = stop.clone();
    pc.on_track(Box::new(move |track, receiver, _transceiver| {
        let rid = track.rid().to_string();
        let is_audio = track.kind() == webrtc::rtp_transceiver::rtp_codec::RTPCodecType::Audio;
        let codec_mime = track.codec().capability.mime_type.to_ascii_lowercase();
        let codec_pt = track.codec().payload_type;
        let key = key.clone();
        let selected = selected.clone();
        let stream = ingest.clone();
        let pli_secs = crate::pli_interval_secs();
        let pli_receiver = receiver.clone();
        let pli_track = track.clone();
        if !is_audio {
            tokio::spawn(async move {
                if pli_secs == 0 {
                    return;
                }
                let mut ticker =
                    tokio::time::interval(std::time::Duration::from_secs(pli_secs));
                loop {
                    ticker.tick().await;
                    let pli =
                        webrtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication {
                            sender_ssrc: 1,
                            media_ssrc: pli_track.ssrc(),
                        };
                    let packets: Vec<Box<dyn webrtc::rtcp::packet::Packet + Send + Sync>> =
                        vec![Box::new(pli)];
                    if pli_receiver
                        .transport()
                        .write_rtcp(&packets)
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        let stop_for_session = stop_ingest.clone();
        Box::pin(async move {
            if is_audio {
                // Browser WHIP publishers send Opus audio. Convert it to AAC
                // automatically (Ogg Opus -> ffmpeg AAC -> FLV AAC tags) so
                // RTMP/FLV/HLS subscribers get standard AAC audio.
                let stream = stream.clone();
                let stop = stop_for_session.clone();
                tokio::spawn(async move {
                    // Some static-payload audio codecs (PCMU=0, PCMA=8) arrive
                    // with an empty mime_type from TrackRemote.codec(); fall
                    // back to the negotiated payload type.
                    let is_opus =
                        codec_mime.contains("opus") || (codec_mime.is_empty() && codec_pt == 111);
                    let is_pcmu =
                        codec_mime.contains("pcmu") || (codec_mime.is_empty() && codec_pt == 0);
                    let is_pcma =
                        codec_mime.contains("pcma") || (codec_mime.is_empty() && codec_pt == 8);
                    let is_g711_static = codec_mime.is_empty() && (codec_pt == 0 || codec_pt == 8);
                    if is_opus {
                        ingest_opus_audio(track, stream, stop).await;
                    } else if is_pcmu {
                        ingest_g711_audio(track, stream, stop, Some(false)).await;
                    } else if is_pcma {
                        ingest_g711_audio(track, stream, stop, Some(true)).await;
                    } else if is_g711_static {
                        // Static payload with empty mime: decide μ-law/A-law
                        // from the RTP header payload type of the first packet.
                        ingest_g711_audio(track, stream, stop, None).await;
                    } else {
                        log::warn!(
                            "WHIP audio codec {codec_mime} (payload {codec_pt}) not supported (Opus/PCMU/PCMA only)"
                        );
                    }
                });
                return;
            }
            let stop = stop_for_session;
            tokio::spawn(async move {
                if codec_mime.contains("vp8") {
                    ingest_vp8_video(track, stream, stop).await;
                    return;
                }
                let mut depack = H264Packet::default();
                depack.is_avc = true;
                let mut base = None;
                let mut sps: Option<Vec<u8>> = None;
                let mut pps: Option<Vec<u8>> = None;
                let mut config_sent = false;
                let mut count = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed)
                    && let Ok((pkt, _)) = track.read_rtp().await
                {
                    if !rid.is_empty() {
                        let eff = crate::rid_for(&key, selected.as_ref());
                        if eff.as_deref() != Some(rid.as_str()) {
                            continue;
                        }
                    }
                    count += 1;
                    if count % 50 == 0 {
                        log::info!("WHIP RTP count={count} payload={}", pkt.payload.len());
                    }
                    let ts = *base.get_or_insert(pkt.header.timestamp);
                    let ms = pkt.header.timestamp.wrapping_sub(ts) / 90;
                    let Ok(avcc) = depack.depacketize(&pkt.payload) else {
                        continue;
                    };
                    if avcc.is_empty() {
                        continue;
                    }
                    let mut pos = 0usize;
                    let mut key = false;
                    while pos + 4 <= avcc.len() {
                        let len =
                            u32::from_be_bytes(avcc[pos..pos + 4].try_into().unwrap()) as usize;
                        pos += 4;
                        if len == 0 || pos + len > avcc.len() {
                            break;
                        }
                        let nalu = &avcc[pos..pos + len];
                        match nalu[0] & 0x1f {
                            7 => sps = Some(nalu.to_vec()),
                            8 => pps = Some(nalu.to_vec()),
                            5 => key = true,
                            _ => {}
                        }
                        pos += len;
                    }
                    if !config_sent {
                        if let (Some(s), Some(p)) = (&sps, &pps) {
                            stream.push_tag(9, 0, avc_config(s, p));
                            config_sent = true;
                        }
                    }
                    if !config_sent {
                        continue;
                    }
                    let mut data = vec![if key { 0x17 } else { 0x27 }, 1, 0, 0, 0];
                    data.extend_from_slice(&avcc);
                    stream.push_tag(9, ms, data);
                }
            });
        })
    }));

    let pc_stats = pc.clone();
    tokio::spawn(async move {
        let mut last = 0u64;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let stats = pc_stats.get_stats().await;
            let nacks: u64 = stats
                .reports
                .values()
                .filter_map(|r| {
                    if let webrtc::stats::StatsReportType::InboundRTP(s) = r {
                        Some(s.nack_count)
                    } else {
                        None
                    }
                })
                .sum();
            let delta = nacks.saturating_sub(last);
            last = nacks;
            let cur = crate::rid_for(&key_stats, None).unwrap_or_default();
            let next = crate::auto_rid(delta, 0.0, &cur);
            if next != cur {
                crate::set_rid(&key_stats, &next);
            }
        }
    });
    stop
}

/// WHIP ingest only decodes H.264 video and Opus/PCMU/PCMA audio. Advertising
/// just those codecs makes direct browser SDP offers (which also list
/// VP8/VP9/AV1 first) negotiate H.264 automatically, and avoids negotiating
/// audio codecs we cannot ingest (e.g. G.722). Set `M7S_WHIP_ALL_CODECS=1` to
/// restore Pion's full default codec list (legacy/debug; VP8 video still has no
/// ingest path).
fn register_whip_codecs(media: &mut MediaEngine) -> Result<()> {
    use webrtc::rtp_transceiver::RTCPFeedback;
    use webrtc::rtp_transceiver::rtp_codec::{
        RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType,
    };
    if std::env::var("M7S_WHIP_ALL_CODECS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        media.register_default_codecs()?;
        return Ok(());
    }
    let audio = [
        ("audio/opus", 48000, 2, "minptime=10;useinbandfec=1", 111u8),
        ("audio/PCMU", 8000, 0, "", 0u8),
        ("audio/PCMA", 8000, 0, "", 8u8),
    ];
    for (mime, clock_rate, channels, fmtp, payload_type) in audio {
        media.register_codec(
            RTCRtpCodecParameters {
                capability: RTCRtpCodecCapability {
                    mime_type: mime.to_string(),
                    clock_rate,
                    channels,
                    sdp_fmtp_line: fmtp.to_string(),
                    rtcp_feedback: vec![],
                },
                payload_type,
                ..Default::default()
            },
            RTPCodecType::Audio,
        )?;
    }
    let feedback = vec![
        RTCPFeedback {
            typ: "goog-remb".to_string(),
            parameter: "".to_string(),
        },
        RTCPFeedback {
            typ: "ccm".to_string(),
            parameter: "fir".to_string(),
        },
        RTCPFeedback {
            typ: "nack".to_string(),
            parameter: "".to_string(),
        },
        RTCPFeedback {
            typ: "nack".to_string(),
            parameter: "pli".to_string(),
        },
        RTCPFeedback {
            typ: "transport-cc".to_string(),
            parameter: "".to_string(),
        },
    ];
    // Opt-in VP8 WHIP video: VP8 RTP is transcoded to H.264 (IVF -> ffmpeg
    // libx264 -> FLV AVC tags) by `ingest_vp8_video`. Default remains H.264
    // (direct ingest, no transcode); set M7S_WHIP_VP8=1 for VP8-only clients
    // (e.g. Firefox builds without OpenH264).
    let vp8_only = std::env::var("M7S_WHIP_VP8")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("vp8") || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if vp8_only {
        media.register_codec(
            RTCRtpCodecParameters {
                capability: RTCRtpCodecCapability {
                    mime_type: "video/VP8".to_string(),
                    clock_rate: 90000,
                    channels: 0,
                    sdp_fmtp_line: String::new(),
                    rtcp_feedback: feedback.clone(),
                },
                payload_type: 96,
                ..Default::default()
            },
            RTPCodecType::Video,
        )?;
        return Ok(());
    }
    // High-profile H.264 variants from Pion's defaults; any other offered H264
    // profile still matches by mime fallback (answer keeps the offer's PT/fmtp).
    for (payload_type, fmtp) in [
        (
            102u8,
            "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f",
        ),
        (
            125u8,
            "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f",
        ),
        (
            123u8,
            "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=640032",
        ),
    ] {
        media.register_codec(
            RTCRtpCodecParameters {
                capability: RTCRtpCodecCapability {
                    mime_type: "video/H264".to_string(),
                    clock_rate: 90000,
                    channels: 0,
                    sdp_fmtp_line: fmtp.to_string(),
                    rtcp_feedback: feedback.clone(),
                },
                payload_type,
                ..Default::default()
            },
            RTPCodecType::Video,
        )?;
    }
    Ok(())
}

fn ffmpeg_bin() -> String {
    std::env::var("M7S_FFMPEG").unwrap_or_else(|_| {
        if cfg!(windows) && std::path::Path::new("node_modules/ffmpeg-static/ffmpeg.exe").exists() {
            "node_modules/ffmpeg-static/ffmpeg.exe".to_string()
        } else {
            "ffmpeg".to_string()
        }
    })
}

/// Opus RTP -> Ogg Opus (minimal muxer) -> ffmpeg AAC -> FLV AAC tags.
async fn ingest_opus_audio(
    track: Arc<webrtc::track::track_remote::TrackRemote>,
    stream: Arc<dyn m7s_sdk::TagStream>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    use tokio::io::AsyncReadExt;
    let channels = track.codec().capability.channels.clamp(1, 2) as u8;
    log::info!(
        "WHIP Opus->AAC start ssrc={} mime={} channels={channels}",
        track.ssrc(),
        track.codec().capability.mime_type
    );
    let mut writer = crate::ogg_opus::OggOpusWriter::new(channels);
    let mut child = match tokio::process::Command::new(ffmpeg_bin())
        .args([
            "-hide_banner",
            "-loglevel",
            "warning",
            "-fflags",
            "nobuffer",
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-f",
            "ogg",
            "-i",
            "pipe:0",
            "-vn",
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-ar",
            "48000",
            "-ac",
            &channels.to_string(),
            "-f",
            "adts",
            "pipe:1",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            log::warn!("WHIP Opus->AAC: cannot spawn ffmpeg ({e}); audio dropped");
            return;
        }
    };
    let mut stdin = match child.stdin.take() {
        Some(s) => s,
        None => return,
    };
    let mut stdout = match child.stdout.take() {
        Some(s) => s,
        None => return,
    };
    let stderr = child.stderr.take();
    let mut dump = std::env::var("M7S_OPUS_DUMP")
        .ok()
        .and_then(|p| std::fs::File::create(p).ok());
    let headers = writer.header_pages();
    if let Some(f) = &mut dump {
        use std::io::Write as _;
        let _ = f.write_all(&headers);
    }
    if stdin.write_all(&headers).await.is_err() {
        return;
    }
    let reader_stream = stream.clone();
    let reader = tokio::spawn(async move {
        let mut buf: Vec<u8> = Vec::with_capacity(8192);
        let mut asc_sent = false;
        let mut n: u64 = 0;
        let mut chunk = [0u8; 4096];
        loop {
            let k = match stdout.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(k) => k,
            };
            buf.extend_from_slice(&chunk[..k]);
            for f in crate::ogg_opus::parse_adts(&mut buf) {
                if !asc_sent {
                    reader_stream.push_tag(8, 0, vec![0xAF, 0x00, f.asc[0], f.asc[1]]);
                    asc_sent = true;
                }
                let ts = (n * 1024 * 1000 / 48_000) as u32;
                let mut data = Vec::with_capacity(2 + f.payload.len());
                data.push(0xAF);
                data.push(0x01);
                data.extend_from_slice(&f.payload);
                reader_stream.push_tag(8, ts, data);
                n += 1;
            }
        }
        log::info!("WHIP Opus->AAC: {n} AAC frames encoded");
    });
    let err_reader = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        if let Some(mut e) = stderr {
            // Drain stderr concurrently: a full pipe would block ffmpeg's
            // output/encoder and stall the AAC frames.
            let mut buf = [0u8; 1024];
            loop {
                match e.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(k) => {
                        let s = String::from_utf8_lossy(&buf[..k]);
                        if !s.trim().is_empty() {
                            log::warn!(
                                "WHIP ffmpeg stderr: {}",
                                s.trim().chars().take(500).collect::<String>()
                            );
                        }
                    }
                }
            }
        }
    });
    let mut first_ts: Option<u32> = None;
    let mut rtp_count: u64 = 0;
    let mut sent_bytes: u64 = 0;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        match track.read_rtp().await {
            Ok((pkt, _)) => {
                if pkt.payload.is_empty() {
                    continue;
                }
                first_ts.get_or_insert(pkt.header.timestamp);
                rtp_count += 1;
                if rtp_count <= 3 || rtp_count % 50 == 0 {
                    log::info!(
                        "WHIP Opus RTP count={rtp_count} payload={} ts={} head={:02x?}",
                        pkt.payload.len(),
                        pkt.header.timestamp,
                        &pkt.payload[..pkt.payload.len().min(4)]
                    );
                }
                writer.set_samples_per_packet(
                    crate::ogg_opus::OggOpusWriter::packet_samples(&pkt.payload).max(120),
                );
                let page = writer.push_packet(&pkt.payload);
                if let Some(f) = &mut dump {
                    use std::io::Write as _;
                    let _ = f.write_all(&page);
                }
                sent_bytes += page.len() as u64;
                if rtp_count <= 3 || rtp_count % 50 == 0 {
                    log::info!("WHIP Opus sent bytes={sent_bytes} rtp={rtp_count}");
                }
                if stdin.write_all(&page).await.is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    drop(stdin);
    let _ = reader.await;
    let _ = err_reader.await;
    let _ = child.wait().await;
    log::info!("WHIP Opus->AAC end: {rtp_count} Opus RTP packets");
}

/// G.711 (PCMU μ-law / PCMA A-law) RTP -> raw 8 kHz PCM -> ffmpeg AAC -> FLV AAC tags.
async fn ingest_g711_audio(
    track: Arc<webrtc::track::track_remote::TrackRemote>,
    stream: Arc<dyn m7s_sdk::TagStream>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    alaw: Option<bool>,
) {
    use tokio::io::AsyncReadExt;
    let codec = match alaw {
        Some(true) => "pcma",
        Some(false) => "pcmu",
        None => "g711",
    };
    log::info!(
        "WHIP G.711->AAC start ssrc={} codec={codec} mime={}",
        track.ssrc(),
        track.codec().capability.mime_type
    );
    let mut child = match tokio::process::Command::new(ffmpeg_bin())
        .args([
            "-hide_banner",
            "-loglevel",
            "warning",
            "-f",
            "s16le",
            "-ar",
            "8000",
            "-ac",
            "1",
            "-i",
            "pipe:0",
            "-vn",
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-f",
            "adts",
            "pipe:1",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            log::warn!("WHIP G.711->AAC: cannot spawn ffmpeg ({e}); audio dropped");
            return;
        }
    };
    let mut stdin = match child.stdin.take() {
        Some(s) => s,
        None => return,
    };
    let mut stdout = match child.stdout.take() {
        Some(s) => s,
        None => return,
    };
    let stderr = child.stderr.take();
    let reader_stream = stream.clone();
    let reader = tokio::spawn(async move {
        let mut buf: Vec<u8> = Vec::with_capacity(8192);
        let mut asc_sent = false;
        let mut n: u64 = 0;
        let mut chunk = [0u8; 4096];
        loop {
            let k = match stdout.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(k) => k,
            };
            buf.extend_from_slice(&chunk[..k]);
            for f in crate::ogg_opus::parse_adts(&mut buf) {
                if !asc_sent {
                    reader_stream.push_tag(8, 0, vec![0xAF, 0x00, f.asc[0], f.asc[1]]);
                    asc_sent = true;
                }
                let ts = (n * 1024 * 1000 / 48_000) as u32;
                let mut data = Vec::with_capacity(2 + f.payload.len());
                data.push(0xAF);
                data.push(0x01);
                data.extend_from_slice(&f.payload);
                reader_stream.push_tag(8, ts, data);
                n += 1;
            }
        }
        log::info!("WHIP G.711->AAC: {n} AAC frames encoded");
    });
    let err_reader = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        if let Some(mut e) = stderr {
            let mut buf = [0u8; 1024];
            loop {
                match e.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(k) => {
                        let s = String::from_utf8_lossy(&buf[..k]);
                        if !s.trim().is_empty() {
                            log::warn!(
                                "WHIP ffmpeg stderr: {}",
                                s.trim().chars().take(500).collect::<String>()
                            );
                        }
                    }
                }
            }
        }
    });
    let mut rtp_count: u64 = 0;
    let mut alaw_mode = alaw;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        match track.read_rtp().await {
            Ok((pkt, _)) => {
                if pkt.payload.is_empty() {
                    continue;
                }
                rtp_count += 1;
                if rtp_count <= 3 || rtp_count % 50 == 0 {
                    log::info!(
                        "WHIP G.711 RTP count={rtp_count} payload={} head={:02x?}",
                        pkt.payload.len(),
                        &pkt.payload[..pkt.payload.len().min(4)]
                    );
                }
                let is_alaw = match alaw_mode {
                    Some(v) => v,
                    None => {
                        let v = pkt.header.payload_type == 8;
                        alaw_mode = Some(v);
                        log::info!(
                            "WHIP G.711 codec detected: {} (payload_type={})",
                            if v { "pcma" } else { "pcmu" },
                            pkt.header.payload_type
                        );
                        v
                    }
                };
                let pcm = crate::g711::decode_payload(&pkt.payload, is_alaw);
                if stdin.write_all(&pcm).await.is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    drop(stdin);
    let _ = reader.await;
    let _ = err_reader.await;
    let _ = child.wait().await;
    log::info!("WHIP G.711->AAC end: {rtp_count} RTP packets");
}

/// Parse VP8 keyframe dimensions (14-bit width/height after the 3-byte frame
/// tag and the 0x9d012a start code).
fn vp8_frame_dims(frame: &[u8]) -> Option<(u16, u16)> {
    if frame.len() < 10 || (frame[0] & 1) != 0 || frame[3..6] != [0x9d, 0x01, 0x2a] {
        return None;
    }
    let w = u16::from_le_bytes([frame[6], frame[7]]) & 0x3fff;
    let h = u16::from_le_bytes([frame[8], frame[9]]) & 0x3fff;
    if w == 0 || h == 0 { None } else { Some((w, h)) }
}

/// VP8 RTP -> IVF -> ffmpeg libx264 -> FLV AVC tags (opt-in WHIP VP8 video).
///
/// Default WHIP video is direct H.264 ingest; this path is used only when
/// `M7S_WHIP_VP8=1` (VP8-only clients such as Firefox without OpenH264).
async fn ingest_vp8_video(
    track: Arc<webrtc::track::track_remote::TrackRemote>,
    stream: Arc<dyn m7s_sdk::TagStream>,
    stop: Arc<std::sync::atomic::AtomicBool>,
) {
    use rtp::codecs::vp8::Vp8Packet;
    use tokio::io::AsyncReadExt;
    log::info!(
        "WHIP VP8->H264 start ssrc={} mime={}",
        track.ssrc(),
        track.codec().capability.mime_type
    );
    let mut child = match tokio::process::Command::new(ffmpeg_bin())
        .args([
            "-hide_banner",
            "-loglevel",
            "warning",
            "-fflags",
            "nobuffer",
            "-f",
            "ivf",
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-tune",
            "zerolatency",
            "-pix_fmt",
            "yuv420p",
            "-g",
            "25",
            "-keyint_min",
            "25",
            "-sc_threshold",
            "0",
            "-bf",
            "0",
            "-b:v",
            "800k",
            "-maxrate",
            "1200k",
            "-bufsize",
            "2400k",
            "-flvflags",
            "no_duration_filesize",
            "-f",
            "flv",
            "pipe:1",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            log::warn!("WHIP VP8->H264: cannot spawn ffmpeg ({e}); video dropped");
            return;
        }
    };
    let mut stdin = match child.stdin.take() {
        Some(s) => s,
        None => return,
    };
    let mut stdout = match child.stdout.take() {
        Some(s) => s,
        None => return,
    };
    let stderr = child.stderr.take();
    let reader_stream = stream.clone();
    let reader = tokio::spawn(async move {
        let mut buf: Vec<u8> = Vec::with_capacity(16384);
        let mut header_done = false;
        let mut n: u64 = 0;
        let mut chunk = [0u8; 8192];
        loop {
            let k = match stdout.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(k) => k,
            };
            buf.extend_from_slice(&chunk[..k]);
            if !header_done {
                if buf.len() < 9 {
                    continue;
                }
                let data_offset = u32::from_be_bytes([buf[5], buf[6], buf[7], buf[8]]) as usize;
                let skip = data_offset.saturating_add(4).max(13);
                if buf.len() < skip {
                    continue;
                }
                buf.drain(..skip);
                header_done = true;
            }
            loop {
                if buf.len() < 11 {
                    break;
                }
                let typ = buf[0];
                let size = ((buf[1] as usize) << 16) | ((buf[2] as usize) << 8) | buf[3] as usize;
                if buf.len() < 11 + size + 4 {
                    break;
                }
                let ts = ((buf[4] as u32) << 16)
                    | ((buf[5] as u32) << 8)
                    | (buf[6] as u32)
                    | ((buf[7] as u32) << 24);
                if typ == 9 && size > 1 {
                    let data = buf[11..11 + size].to_vec();
                    reader_stream.push_tag(9, ts, data);
                    n += 1;
                }
                buf.drain(..11 + size + 4);
            }
        }
        log::info!("WHIP VP8->H264: {n} FLV video tags pushed");
    });
    let err_reader = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        if let Some(mut e) = stderr {
            let mut buf = [0u8; 1024];
            loop {
                match e.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(k) => {
                        let s = String::from_utf8_lossy(&buf[..k]);
                        if !s.trim().is_empty() {
                            log::warn!(
                                "WHIP VP8 ffmpeg stderr: {}",
                                s.trim().chars().take(500).collect::<String>()
                            );
                        }
                    }
                }
            }
        }
    });
    let mut depack = Vp8Packet::default();
    let mut first_ts: Option<u32> = None;
    let mut frame: Vec<u8> = Vec::new();
    let mut header_sent = false;
    let mut frames: u64 = 0;
    let mut rtp_count: u64 = 0;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        match track.read_rtp().await {
            Ok((pkt, _)) => {
                if pkt.payload.is_empty() {
                    continue;
                }
                rtp_count += 1;
                let ts = *first_ts.get_or_insert(pkt.header.timestamp);
                let Ok(payload) = depack.depacketize(&pkt.payload) else {
                    continue;
                };
                if payload.is_empty() {
                    continue;
                }
                frame.extend_from_slice(&payload);
                if !pkt.header.marker {
                    continue;
                }
                // Wait for the first keyframe before starting IVF/decoder.
                if !header_sent && (frame.is_empty() || (frame[0] & 1) != 0) {
                    frame.clear();
                    continue;
                }
                if !header_sent {
                    let (w, h) = vp8_frame_dims(&frame).unwrap_or((640, 480));
                    let mut hdr = [0u8; 32];
                    hdr[0..4].copy_from_slice(b"DKIF");
                    hdr[4..6].copy_from_slice(&0u16.to_le_bytes());
                    hdr[6..8].copy_from_slice(&32u16.to_le_bytes());
                    hdr[8..12].copy_from_slice(b"VP80");
                    hdr[12..14].copy_from_slice(&w.to_le_bytes());
                    hdr[14..16].copy_from_slice(&h.to_le_bytes());
                    hdr[16..20].copy_from_slice(&1000u32.to_le_bytes()); // timebase rate
                    hdr[20..24].copy_from_slice(&1u32.to_le_bytes()); // timebase scale
                    if stdin.write_all(&hdr).await.is_err() {
                        break;
                    }
                    header_sent = true;
                    log::info!(
                        "WHIP VP8->H264 first keyframe {w}x{h} bytes={}",
                        frame.len()
                    );
                }
                let ms = pkt.header.timestamp.wrapping_sub(ts) / 90;
                let mut fh = [0u8; 12];
                fh[0..4].copy_from_slice(&(frame.len() as u32).to_le_bytes());
                fh[4..12].copy_from_slice(&(ms as u64).to_le_bytes());
                if stdin.write_all(&fh).await.is_err() || stdin.write_all(&frame).await.is_err() {
                    break;
                }
                frames += 1;
                if frames == 1 || frames % 50 == 0 {
                    log::info!(
                        "WHIP VP8 RTP count={rtp_count} frames={frames} ms={ms} payload={}",
                        pkt.payload.len()
                    );
                }
                frame.clear();
            }
            Err(_) => break,
        }
    }
    drop(stdin);
    let _ = reader.await;
    let _ = err_reader.await;
    let _ = child.wait().await;
    log::info!("WHIP VP8->H264 end: {frames} frames, {rtp_count} RTP packets");
}

fn avc_config(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let mut out = vec![0x17, 0, 0, 0, 0, 1];
    out.push(sps.get(1).copied().unwrap_or(0x42));
    out.push(sps.get(2).copied().unwrap_or(0));
    out.push(sps.get(3).copied().unwrap_or(0x1f));
    out.push(0xff);
    out.push(0xe1);
    out.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    out.extend_from_slice(sps);
    out.push(1);
    out.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    out.extend_from_slice(pps);
    out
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

async fn respond(socket: &mut TcpStream, status: u16, body: &str) -> Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        404 => "Not Found",
        405 => "Method Not Allowed",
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

#[cfg(test)]
mod vp8_tests {
    use super::vp8_frame_dims;

    #[test]
    fn vp8_keyframe_dimensions_are_parsed() {
        let mut f = vec![0u8; 20];
        f[0] = 0x10; // keyframe (frame type bit 0 == 0)
        f[3..6].copy_from_slice(&[0x9d, 0x01, 0x2a]);
        f[6..8].copy_from_slice(&320u16.to_le_bytes());
        f[8..10].copy_from_slice(&240u16.to_le_bytes());
        assert_eq!(vp8_frame_dims(&f), Some((320, 240)));
        // 14-bit masks ignore the high two bits of the dimension words.
        f[6..8].copy_from_slice(&(0xc000u16 | 640u16).to_le_bytes());
        f[8..10].copy_from_slice(&(0x4000u16 | 360u16).to_le_bytes());
        assert_eq!(vp8_frame_dims(&f), Some((640, 360)));
    }

    #[test]
    fn vp8_inter_or_invalid_frames_have_no_dimensions() {
        let mut f = vec![0u8; 20];
        f[0] = 0x11; // inter frame (bit0 == 1)
        f[3..6].copy_from_slice(&[0x9d, 0x01, 0x2a]);
        f[6..8].copy_from_slice(&320u16.to_le_bytes());
        f[8..10].copy_from_slice(&240u16.to_le_bytes());
        assert_eq!(vp8_frame_dims(&f), None);
        f[0] = 0x10;
        f[3..6].copy_from_slice(&[0, 0, 0]); // missing start code
        assert_eq!(vp8_frame_dims(&f), None);
        f[3..6].copy_from_slice(&[0x9d, 0x01, 0x2a]);
        f[6..8].copy_from_slice(&[0, 0]); // zero width
        assert_eq!(vp8_frame_dims(&f), None);
        assert_eq!(vp8_frame_dims(&[0u8; 5]), None);
    }
}
