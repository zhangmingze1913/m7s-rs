//! WebRTC BatchV2 signaling (WebSocket SDP + ping + stream list).
//!
//! Full multi-stream subscribe/renegotiation is not implemented yet; this
//! endpoint provides the BatchV2 offer/answer handshake and control messages.

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use webrtc::api::APIBuilder;
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::MediaEngine;
use webrtc::interceptor::registry::Registry;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::track::track_local::TrackLocal;

use crate::http::{ws_handshake, ws_read_text, ws_text_frame};

pub async fn serve<S>(
    mut socket: S,
    head: &str,
    streams: std::sync::Arc<crate::stream::StreamManager>,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    ws_handshake(&mut socket, head).await?;
    let Some(first) = ws_read_text(&mut socket).await? else {
        return Ok(());
    };
    let signal: Value = serde_json::from_str(&first).context("invalid JSON")?;
    if signal["type"] != "offer" {
        send_json(
            &mut socket,
            serde_json::json!({"type":"error","message":"initial message must be an offer"}),
        )
        .await?;
        return Ok(());
    }
    let offer = signal["sdp"].as_str().unwrap_or("");
    if !offer.contains("a=ice-ufrag") || !offer.contains("a=ice-pwd") {
        send_json(
            &mut socket,
            serde_json::json!({"type":"error","message":"invalid SDP"}),
        )
        .await?;
        return Ok(());
    }

    let mut media = MediaEngine::default();
    media.register_default_codecs()?;
    let mut registry = Registry::new();
    registry = register_default_interceptors(registry, &mut media)?;
    let api = APIBuilder::new()
        .with_media_engine(media)
        .with_interceptor_registry(registry)
        .build();
    let pc = std::sync::Arc::new(
        api.new_peer_connection(
            webrtc::peer_connection::configuration::RTCConfiguration::default(),
        )
        .await?,
    );
    pc.set_remote_description(RTCSessionDescription::offer(offer.to_string())?)
        .await?;
    for transceiver in pc.get_transceivers().await {
        use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;
        transceiver
            .set_direction(RTCRtpTransceiverDirection::Inactive)
            .await;
    }
    let answer = pc.create_answer(None).await?;
    let mut gather = pc.gathering_complete_promise().await;
    pc.set_local_description(answer).await?;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), gather.recv()).await;
    let local = pc.local_description().await.context("batchv2 answer")?;
    send_json(
        &mut socket,
        serde_json::json!({"type":"answer","sdp":local.sdp}),
    )
    .await?;

    let mut publisher_stop: Option<(String, std::sync::Arc<std::sync::atomic::AtomicBool>)> = None;
    let mut subscriptions: std::collections::HashMap<
        String,
        std::sync::Arc<dyn TrackLocal + Send + Sync>,
    > = std::collections::HashMap::new();
    let result = loop {
        let Some(text) = ws_read_text(&mut socket).await? else {
            break Ok(());
        };
        let Ok(signal) = serde_json::from_str::<Value>(&text) else {
            send_json(
                &mut socket,
                serde_json::json!({"type":"error","message":"invalid JSON"}),
            )
            .await?;
            continue;
        };
        match signal["type"].as_str().unwrap_or("") {
            "ping" => {
                send_json(&mut socket, serde_json::json!({"type":"pong"})).await?;
            }
            "getStreamList" => {
                let list = streams.list();
                send_json(
                    &mut socket,
                    serde_json::json!({"type":"streamList","streams":list}),
                )
                .await?;
            }
            "subscribe" => {
                let offer = signal["offer"].as_str().unwrap_or("");
                if !offer.contains("a=ice-ufrag") {
                    send_json(
                        &mut socket,
                        serde_json::json!({"type":"error","message":"invalid SDP"}),
                    )
                    .await?;
                    continue;
                }
                pc.set_remote_description(RTCSessionDescription::offer(offer.to_string())?)
                    .await?;
                let list: Vec<String> = signal["streamList"]
                    .as_array()
                    .map(|v| {
                        v.iter()
                            .filter_map(|s| s.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let api: std::sync::Arc<dyn m7s_sdk::StreamApi> = streams.clone();
                let attached = m7s_plugin_webrtc::whep::attach_streams(&pc, &api, &list).await?;
                let answer = pc.create_answer(None).await?;
                let mut gather = pc.gathering_complete_promise().await;
                pc.set_local_description(answer).await?;
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(3), gather.recv()).await;
                let local = pc
                    .local_description()
                    .await
                    .context("batchv2 subscribe answer")?;
                for item in attached {
                    subscriptions.insert(item.path, item.track);
                }
                send_json(
                    &mut socket,
                    serde_json::json!({"type":"answer","sdp":local.sdp}),
                )
                .await?;
            }
            "unsubscribe" => {
                let offer = signal["offer"].as_str().unwrap_or("");
                if !offer.contains("a=ice-ufrag") {
                    send_json(
                        &mut socket,
                        serde_json::json!({"type":"error","message":"invalid SDP"}),
                    )
                    .await?;
                    continue;
                }
                pc.set_remote_description(RTCSessionDescription::offer(offer.to_string())?)
                    .await?;
                let list: Vec<String> = signal["streamList"]
                    .as_array()
                    .map(|v| {
                        v.iter()
                            .filter_map(|s| s.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut detached = 0;
                for path in list {
                    if let Some(track) = subscriptions.remove(&path)
                        && m7s_plugin_webrtc::whep::detach_stream(&pc, &track).await
                    {
                        detached += 1;
                    }
                }
                let answer = pc.create_answer(None).await?;
                let mut gather = pc.gathering_complete_promise().await;
                pc.set_local_description(answer).await?;
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(3), gather.recv()).await;
                let local = pc
                    .local_description()
                    .await
                    .context("batchv2 unsubscribe answer")?;
                let _ = detached;
                send_json(
                    &mut socket,
                    serde_json::json!({"type":"answer","sdp":local.sdp}),
                )
                .await?;
            }
            "publish" => {
                let offer = signal["offer"].as_str().unwrap_or("");
                if !offer.contains("a=ice-ufrag") {
                    send_json(
                        &mut socket,
                        serde_json::json!({"type":"error","message":"invalid SDP"}),
                    )
                    .await?;
                    continue;
                }
                let stream_path = signal["streamPath"]
                    .as_str()
                    .or_else(|| signal["stream"].as_str())
                    .unwrap_or("live/batchv2");
                let Some((app, name)) = stream_path.split_once('/') else {
                    send_json(
                        &mut socket,
                        serde_json::json!({"type":"error","message":"invalid streamPath"}),
                    )
                    .await?;
                    continue;
                };
                let Some(stream) = streams.try_get_or_create(app, name) else {
                    send_json(
                        &mut socket,
                        serde_json::json!({"type":"error","message":"cannot create stream"}),
                    )
                    .await?;
                    continue;
                };
                let tag_stream: std::sync::Arc<dyn m7s_sdk::TagStream> = stream;
                let stop = m7s_plugin_webrtc::whip::attach_ingest(
                    &pc,
                    tag_stream,
                    stream_path.to_string(),
                    offer,
                );
                publisher_stop = Some((stream_path.to_string(), stop));
                pc.set_remote_description(RTCSessionDescription::offer(offer.to_string())?)
                    .await?;
                let answer = pc.create_answer(None).await?;
                let mut gather = pc.gathering_complete_promise().await;
                pc.set_local_description(answer).await?;
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(3), gather.recv()).await;
                let local = pc
                    .local_description()
                    .await
                    .context("batchv2 publish answer")?;
                send_json(
                    &mut socket,
                    serde_json::json!({"type":"answer","sdp":local.sdp}),
                )
                .await?;
            }
            "unpublish" => {
                let offer = signal["offer"].as_str().unwrap_or("");
                if !offer.contains("a=ice-ufrag") {
                    send_json(
                        &mut socket,
                        serde_json::json!({"type":"error","message":"invalid SDP"}),
                    )
                    .await?;
                    continue;
                }
                if let Some((stream_path, stop)) = publisher_stop.take() {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    if let Some((app, name)) = stream_path.split_once('/')
                        && let Some(stream) = streams.get(app, name)
                    {
                        m7s_sdk::TagSink::leave(stream.as_ref());
                    }
                }
                pc.set_remote_description(RTCSessionDescription::offer(offer.to_string())?)
                    .await?;
                let answer = pc.create_answer(None).await?;
                let mut gather = pc.gathering_complete_promise().await;
                pc.set_local_description(answer).await?;
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(3), gather.recv()).await;
                let local = pc
                    .local_description()
                    .await
                    .context("batchv2 unpublish answer")?;
                send_json(
                    &mut socket,
                    serde_json::json!({"type":"answer","sdp":local.sdp}),
                )
                .await?;
            }
            other => {
                send_json(
                    &mut socket,
                    serde_json::json!({"type":"error","message":format!("unknown signal type: {other}")}),
                )
                .await?;
            }
        }
        if pc.connection_state() == RTCPeerConnectionState::Closed {
            break Ok(());
        }
    };
    let _ = pc.close().await;
    result
}

async fn send_json<S>(socket: &mut S, value: Value) -> Result<()>
where
    S: AsyncWrite + Unpin,
{
    socket
        .write_all(&ws_text_frame(value.to_string().as_bytes()))
        .await?;
    Ok(())
}
