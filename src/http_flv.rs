//! HTTP-FLV hot path.
//!
//! This module is deliberately separate from the control-plane HTTP routes in
//! `src/http.rs`: it is the per-viewer data path, so it must avoid allocations
//! and per-connection polling. Comments below explain each performance-
//! sensitive step instead of restating Rust syntax.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use anyhow::Result;
use base64::Engine;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::{mpsc, watch};

use crate::http::{AppState, respond_json, respond_redirect};

/// Serve one HTTP-FLV viewer.
///
/// Protocol shape:
/// - HTTP headers;
/// - FLV file header (9 bytes + PreviousTagSize);
/// - a continuous stream of FLV tags until the client disconnects.
fn speed_tag(
    tag: &Arc<crate::flv::FlvTag>,
    state: &mut Option<(u32, u32)>,
    speed: f64,
) -> Arc<crate::flv::FlvTag> {
    if (speed - 1.0).abs() < f64::EPSILON {
        return tag.clone();
    }
    let timestamp = tag.timestamp;
    let (prev_in, prev_out) = state.unwrap_or((timestamp, 0));
    let delta = timestamp.saturating_sub(prev_in) as f64 * speed;
    let out = prev_out.saturating_add(delta.min(u32::MAX as f64) as u32);
    *state = Some((timestamp, out));
    Arc::new(crate::flv::FlvTag::new(tag.tag_type, out, tag.data.clone()))
}

fn ws_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x82);
    let len = payload.len();
    if len < 126 {
        out.push(len as u8);
    } else if len <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

struct WsWriter {
    tx: mpsc::Sender<Vec<u8>>,
}

impl AsyncWrite for WsWriter {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.tx.try_send(ws_frame(buf)) {
            Ok(()) => Poll::Ready(Ok(buf.len())),
            Err(mpsc::error::TrySendError::Full(_)) => Poll::Pending,
            Err(mpsc::error::TrySendError::Closed(_)) => Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "ws-flv closed",
            ))),
        }
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// Serve a WS-FLV viewer through the same per-stream hub as HTTP-FLV.
pub async fn serve_ws<S>(
    mut socket: S,
    state: &AppState,
    app: &str,
    name: &str,
    head: &str,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let key = head
        .lines()
        .find_map(|l| {
            l.strip_prefix("Sec-WebSocket-Key:")
                .or_else(|| l.strip_prefix("sec-websocket-key:"))
        })
        .unwrap_or("")
        .trim();
    let digest = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
    );
    let accept = base64::engine::general_purpose::STANDARD.encode(digest.as_ref());
    socket
        .write_all(
            format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            )
            .as_bytes(),
        )
        .await?;
    socket
        .write_all(&ws_frame(&crate::flv::flv_header(true, true)))
        .await?;
    socket.flush().await?;

    let Some(stream) = wait_for_stream(state, app, name).await else {
        return Ok(());
    };
    let (session_id, stop) = stream.register_session();
    let (closed_tx, closed_rx) = watch::channel(false);
    let (mut read_half, write_half) = tokio::io::split(socket);
    let read_task = tokio::spawn(async move {
        let mut buf = [0u8; 64];
        loop {
            match read_half.read(&mut buf).await {
                Ok(0) | Err(_) => {
                    let _ = closed_tx.send(true);
                    break;
                }
                Ok(_) => {}
            }
        }
    });
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(64);
    let writer_task = tokio::spawn(async move {
        let mut write_half = write_half;
        while let Some(frame) = rx.recv().await {
            if write_half.write_all(&frame).await.is_err() {
                break;
            }
        }
    });
    let key = format!("{app}/{name}#{}", stream.hub_id());
    let sender = hub_sender(&key, stream.clone());
    sender
        .send(HubJoiner {
            w: Box::new(WsWriter { tx }),
            read: None,
            closed: Some(closed_rx),
            session: session_id,
            stop: stop.clone(),
            abort: Some(read_task.abort_handle()),
        })
        .await
        .ok();
    // The writer task ends when the hub drops its sender.
    drop(writer_task);
    Ok(())
}

/// Monibuca WaitQueue-style subscribe-before-publish: when `[server]
/// wait_timeout` > 0, wait for a publisher to create the stream before giving
/// up (404/redirect). With the default 0 this is a plain lookup.
pub(crate) async fn wait_for_stream(
    state: &AppState,
    app: &str,
    name: &str,
) -> Option<Arc<crate::stream::Stream>> {
    let wait_secs = crate::current_config()
        .map(|c| c.server.wait_timeout)
        .unwrap_or(0);
    if wait_secs == 0 {
        return state.streams.get(app, name);
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wait_secs.min(600));
    loop {
        if let Some(stream) = state.streams.get(app, name) {
            return Some(stream);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A viewer may only start video at a keyframe (or a video config tag).
/// Audio/script tags are always allowed so audio-only streams keep working.
fn start_tag_allowed(tag: &crate::flv::FlvTag, need_keyframe: &mut bool) -> bool {
    if !*need_keyframe || tag.tag_type != 9 {
        return true;
    }
    if tag.is_video_keyframe() {
        *need_keyframe = false;
        return true;
    }
    tag.is_video_config()
}

/// Append a tag to the current hub batch while maintaining the keyframe
/// backlog used by viewers that join mid-GOP.
fn push_hub_start_tag(
    stream: &crate::stream::Stream,
    tag: &crate::flv::FlvTag,
    batch: &mut Vec<u8>,
    key_batch: &mut Vec<u8>,
    config_batch: &mut Vec<u8>,
    need_keyframe: &mut bool,
) {
    if tag.is_video_config() {
        // Rebuild from the stream's cached configs instead of keeping only the
        // latest video config: audio-only or A/V streams must keep the AAC
        // AudioSpecificConfig when a video config is (re)sent mid-stream.
        config_batch.clear();
        for c in stream.config_snapshot() {
            c.write_to(config_batch);
        }
        if config_batch.is_empty() {
            tag.write_to(config_batch);
        }
    }
    if !start_tag_allowed(tag, need_keyframe) {
        return;
    }
    tag.write_to(batch);
    if tag.is_video_keyframe() {
        key_batch.clear();
    }
    tag.write_to(key_batch);
    if key_batch.len() > 1 << 20 {
        let cut = key_batch.len() - (1 << 20);
        key_batch.drain(..cut);
    }
}

#[tracing::instrument(name = "http_flv", skip(socket, state), fields(app = app, name = name))]
pub async fn serve<S>(
    mut socket: S,
    state: AppState,
    app: &str,
    name: &str,
    start: Option<u32>,
    speed: Option<f64>,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // Edge node: pull the stream from the origin only when it is not local.
    // `ensure_relay` is idempotent; a failed relay leaves the stream absent so
    // the 404/redirect branch below can still run.
    if state.streams.get(app, name).is_none() {
        let _ = Box::pin(state.cluster.ensure_relay(app, name)).await;
    }

    // Resolve the local stream after relay attempt. If still absent, prefer a
    // deterministic 307 shard redirect over a misleading 404.
    let stream = if state.cluster.redirect_flv(app, name).is_some() {
        state.streams.get(app, name)
    } else {
        Box::pin(wait_for_stream(&state, app, name)).await
    };
    let Some(stream) = stream else {
        if let Some(location) = state.cluster.redirect_flv(app, name) {
            return Box::pin(respond_redirect(&mut socket, &location)).await;
        }
        return Box::pin(respond_json(
            &mut socket,
            404,
            &json!({"code":404,"message":"stream not found"}),
        ))
        .await;
    };
    let speed = speed.or_else(|| {
        let s = stream.speed();
        ((s - 1.0).abs() > f64::EPSILON).then_some(s)
    });

    // Write fixed headers once. `Connection: close` keeps lifecycle simple:
    // a viewer is exactly one TCP connection and one dispatch subscriber.
    // The bytes are identical for every viewer, so build them once.
    let header = FLV_HEADER.get_or_init(|| {
        let mut h = Vec::with_capacity(256);
        h.extend_from_slice(
            b"HTTP/1.1 200 OK\r
Content-Type: video/x-flv\r
Cache-Control: no-cache\r
Connection: close\r
Access-Control-Allow-Origin: *\r
\r
",
        );
        h.extend_from_slice(&crate::flv::flv_header(true, true));
        h
    });
    socket.write_all(header).await?;
    let (session_id, stop) = stream.register_session();

    // Optional per-stream fan-out hub: one task owns all viewers of a stream,
    // so a 10-subscriber stream does 10 socket writes instead of 10 task
    // wakeups per tag. Opt-in for A/B; the per-viewer path remains fallback.
    // The hub path only has a short live backlog. If the cached GOP has video
    // but no keyframe (GOP longer than ring), use the per-viewer path so the
    // keyframe wait/start logic below can gate correctly.
    let (cached_has_video, cached_has_keyframe) = stream.cached_video_flags();
    if hub_enabled()
        && start.is_none()
        && speed.is_none()
        && (!cached_has_video || cached_has_keyframe)
    {
        let key = format!("{app}/{name}#{}", stream.hub_id());
        // No per-viewer read task: the hub owns the read half and polls it
        // during its 2 s sweep, cutting 30K viewers from ~60K to ~30K tasks.
        let (read_half, write_half) = tokio::io::split(socket);
        let tx = hub_sender(&key, stream.clone());
        Box::pin(tx.send(HubJoiner {
            w: Box::new(write_half),
            read: Some(Box::new(read_half)),
            closed: None,
            session: session_id,
            stop: stop.clone(),
            abort: None,
        }))
        .await
        .ok();
        return Ok(());
    }

    // Per-viewer fallback (start/speed/non-hub): boxed so the common hub path
    // does not embed the large fallback state in every connection future.
    boxed_fallback(socket, stream, start, speed, session_id, stop).await
}

/// Build the fallback future inside a non-async helper so its large state lives
/// only in the box, not in the future of every hub-path connection.
fn boxed_fallback<S>(
    socket: S,
    stream: Arc<crate::stream::Stream>,
    start: Option<u32>,
    speed: Option<f64>,
    session_id: u64,
    stop: Arc<AtomicBool>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    Box::pin(serve_fallback(
        socket, stream, start, speed, session_id, stop,
    ))
}

async fn serve_fallback<S>(
    mut socket: S,
    stream: Arc<crate::stream::Stream>,
    start: Option<u32>,
    speed: Option<f64>,
    session_id: u64,
    stop: Arc<AtomicBool>,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // One subscriber cursor per viewer. The dispatcher uses a shared broadcast
    // ring, so creating this reader does not create a per-viewer frame queue.
    let mut reader = match start {
        Some(s) => stream.dispatch_reader_seek(s),
        None => stream.dispatch_reader(),
    };

    // 8 KiB is enough for a typical A/V frame pair. Starting at 64 KiB made
    // 20K connections reserve ~1.2 GiB of virtual buffers and raised RSS a lot.
    // Most demo/frame tags fit in 4KB; grow only when a large tag needs it.
    let mut speed_state: Option<(u32, u32)> = None;
    let rate = speed.unwrap_or(1.0);
    let mut out = Vec::with_capacity(4 * 1024);
    // Start video at a keyframe. The cached backlog can begin mid-GOP when the
    // GOP is longer than the ring; sending those frames is not decodable.
    let mut need_keyframe = true;

    // Latency is recorded for every 64th tag per viewer. The histogram is
    // global per stream and lock-protected, so sampling prevents 10K viewers
    // from serializing on it while retaining thousands of p99 samples.
    let mut seen: u64 = 0;
    // Fixed-window batching is opt-in: A/B showed it increases p99 for normal
    // streams. Real frame-boundary batching needs Dispatcher batch semantics.
    let batch_ms = batch_ms();
    loop {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        // Block until the next tag arrives. This replaces the old 20ms poll:
        // no timer wakeups while a stream is idle, and lower delivery latency.
        let Some(tag) = reader.recv().await else {
            break;
        };
        if !start_tag_allowed(&tag, &mut need_keyframe) {
            continue;
        }
        if start.is_some_and(|s| tag.timestamp < s) {
            continue;
        }
        let tag = speed_tag(&tag, &mut speed_state, rate);

        if batch_ms > 0 {
            tokio::time::sleep(Duration::from_millis(batch_ms)).await;
        }
        if seen >= 16 && seen & 63 == 0 {
            stream.record_latency(tag.created.elapsed().as_micros().min(u32::MAX as u128) as u32);
        }
        seen = seen.wrapping_add(1);

        tag.write_to(&mut out);

        // Drain everything already queued before touching the socket. Video and
        // audio for the same frame usually arrive together, so this halves the
        // number of syscalls without adding a batching delay.
        while let Some(tag) = reader.try_next() {
            if !start_tag_allowed(&tag, &mut need_keyframe) {
                continue;
            }
            if start.is_some_and(|s| tag.timestamp < s) {
                continue;
            }
            let tag = speed_tag(&tag, &mut speed_state, rate);
            if seen >= 16 && seen & 63 == 0 {
                stream
                    .record_latency(tag.created.elapsed().as_micros().min(u32::MAX as u128) as u32);
            }
            seen = seen.wrapping_add(1);
            tag.write_to(&mut out);

            // Bound memory if a slow client accumulates many tags. On a write
            // failure the viewer is gone; release its subscriber immediately.
            if out.len() >= 64 * 1024 {
                if socket.write_all(&out).await.is_err() {
                    stream.leave();
                    stream.unregister_session(session_id);
                    return Ok(());
                }
                out.clear();
            }
        }

        // Flush the coalesced frame(s). A broken pipe means the viewer closed;
        // `reader` Drop unsubscribes from the dispatcher.
        if socket.write_all(&out).await.is_err() {
            break;
        }
        out.clear();
    }

    // Explicitly decrement the stream subscriber counter even when the reader
    // is dropped later by the function epilogue.
    stream.leave();
    stream.unregister_session(session_id);
    Ok(())
}

fn batch_ms() -> u64 {
    static BATCH: OnceLock<u64> = OnceLock::new();
    *BATCH.get_or_init(|| {
        std::env::var("M7S_FLV_BATCH_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
            .min(50)
    })
}

static FLV_HEADER: OnceLock<Vec<u8>> = OnceLock::new();

type BoxWriter = Box<dyn AsyncWrite + Unpin + Send>;
type BoxReader = Box<dyn AsyncRead + Unpin + Send>;

/// One viewer joining a stream hub. HTTP-FLV hands the read half to the hub so
/// the hub detects disconnects via `poll_read` during its 2 s sweep (no
/// per-viewer read task); WS-FLV keeps its lightweight read task and passes a
/// `closed` watch plus its abort handle.
struct HubJoiner {
    w: BoxWriter,
    read: Option<BoxReader>,
    closed: Option<watch::Receiver<bool>>,
    session: u64,
    stop: Arc<AtomicBool>,
    abort: Option<tokio::task::AbortHandle>,
}

type HubMsg = HubJoiner;
static FLV_HUBS: OnceLock<Mutex<HashMap<String, mpsc::Sender<HubMsg>>>> = OnceLock::new();

fn hub_batch_us() -> u64 {
    static US: OnceLock<u64> = OnceLock::new();
    *US.get_or_init(|| {
        if let Ok(v) = std::env::var("M7S_FLV_HUB_BATCH_US") {
            return v.parse().unwrap_or(1000).min(10_000);
        }
        std::env::var("M7S_FLV_HUB_BATCH_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .map(|ms| ms * 1000)
            .unwrap_or(1000)
            .min(10_000)
    })
}

fn hub_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("M7S_FLV_HUB")
            .map(|v| v != "0")
            .unwrap_or(true)
    })
}

fn hub_sender(key: &str, stream: Arc<crate::stream::Stream>) -> mpsc::Sender<HubMsg> {
    let hubs = FLV_HUBS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = hubs.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(tx) = map.get(key) {
        return tx.clone();
    }
    let (tx, rx) = mpsc::channel(64);
    map.insert(key.to_string(), tx.clone());
    tokio::spawn(run_hub(stream, rx));
    tx
}

struct HubClient {
    w: BoxWriter,
    out: Vec<u8>,
    /// Shared config/keyframe backlog snapshots not yet written to this viewer.
    /// `Arc<Vec<u8>>` lets all late joiners reference one serialized backlog
    /// instead of each copying it (zero-copy COW, like the ring buffer).
    pending: Vec<PendingChunk>,
    read: Option<BoxReader>,
    closed: Option<watch::Receiver<bool>>,
    session: u64,
    stop: Arc<AtomicBool>,
    abort: Option<tokio::task::AbortHandle>,
}

struct PendingChunk {
    data: Arc<Vec<u8>>,
    off: usize,
}

/// Remove viewer `i` from a hub: abort its optional read task, drop both
/// socket halves and release its subscriber/session registration.
fn remove_hub_client(
    clients: &mut Vec<HubClient>,
    i: usize,
    stream: &crate::stream::Stream,
    free_out: &mut Vec<Vec<u8>>,
) {
    if let Some(c) = clients.get_mut(i) {
        if let Some(abort) = c.abort.take() {
            abort.abort();
        }
    }
    let mut c = clients.swap_remove(i);
    // Object pool: keep a small number of drained slow-client buffers for reuse
    // by later joiners (bounded size/count so the pool cannot retain large RAM).
    if c.out.capacity() > 0 && c.out.capacity() <= 64 * 1024 && free_out.len() < 8 {
        c.out.clear();
        free_out.push(std::mem::take(&mut c.out));
    }
    stream.leave();
    stream.unregister_session(c.session);
}

/// Optional fixed cap via `M7S_FLV_HUB_MAX_BUFFER` (tests/tuning). When unset,
/// each hub adapts its bound to the measured stream bitrate.
fn hub_max_buffer_override() -> Option<usize> {
    static MAX: OnceLock<Option<usize>> = OnceLock::new();
    *MAX.get_or_init(|| {
        std::env::var("M7S_FLV_HUB_MAX_BUFFER")
            .ok()
            .and_then(|v| v.parse().ok())
            .map(|v: usize| v.max(16 * 1024))
    })
}

/// Adaptive slow-viewer bound: ~3 s of measured stream bitrate, clamped to
/// [16 KiB, 256 KiB]. Low-bitrate 30K-viewer storms get a 16 KiB queue instead
/// of 256 KiB (which let per-client Vecs grow to 32 KiB each), while
/// high-bitrate fan-out keeps up to 256 KiB for jitter absorption.
fn adaptive_hub_max_buffer(rate_bps: f64) -> usize {
    ((rate_bps * 3.0) as usize).clamp(16 * 1024, 256 * 1024)
}

/// Write as much of `data` as the socket accepts without waiting.
///
/// Returns `(dead, written)`. A `written < data.len()` with `dead == false`
/// means the socket returned `Pending`; callers keep the unwritten tail.
fn write_some(w: &mut BoxWriter, data: &[u8]) -> (bool, usize) {
    let mut off = 0usize;
    while off < data.len() {
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        match Pin::new(&mut **w).poll_write(&mut cx, &data[off..]) {
            Poll::Ready(Ok(0)) => return (true, off),
            Poll::Ready(Ok(n)) => off += n,
            Poll::Ready(Err(_)) => return (true, off),
            Poll::Pending => return (false, off),
        }
    }
    (false, off)
}

/// One task per stream: non-blocking writes to every viewer, with a bounded
/// per-client buffer. A slow viewer is dropped instead of stalling the stream.
async fn run_hub(stream: Arc<crate::stream::Stream>, mut rx: mpsc::Receiver<HubMsg>) {
    let max_buffer_override = hub_max_buffer_override();
    let mut rate_bps = 0.0f64;
    let mut last_batch_at = tokio::time::Instant::now();
    let mut free_out: Vec<Vec<u8>> = Vec::new();
    let mut reader = stream.dispatch_reader_uncounted();
    let mut clients: Vec<HubClient> = Vec::new();
    let mut batch: Vec<u8> = Vec::with_capacity(64 * 1024);
    // Bytes since the newest keyframe, plus the latest video config. A viewer
    // that joins mid-GOP gets these before live bytes so its decoder can start.
    let mut key_batch: Vec<u8> = Vec::new();
    let mut config_batch: Vec<u8> = Vec::new();
    // Seed config from the stream's cached sequence headers: a hub may start
    // after publication began, and viewers joining an audio-only (Opus→AAC)
    // stream must still get the AAC AudioSpecificConfig (48 kHz) first.
    for t in stream.config_snapshot() {
        t.write_to(&mut config_batch);
    }
    // Shared snapshots of the backlog for viewers whose socket goes Pending
    // during join. Invalidated whenever the corresponding batch changes; all
    // pending viewers between two tags share one Arc allocation.
    let mut key_snap: Option<Arc<Vec<u8>>> = None;
    let mut config_snap: Option<Arc<Vec<u8>>> = None;
    let mut need_keyframe = true;
    let mut seen: u64 = 0;
    let mut sweeper = tokio::time::interval_at(
        tokio::time::Instant::now() + std::time::Duration::from_secs(2),
        std::time::Duration::from_secs(2),
    );
    loop {
        tokio::select! {
            maybe = rx.recv() => {
                match maybe {
                    Some(join) => {
                        let HubJoiner { w, read, closed, session, stop, abort } = join;
                        stream.add_subscriber();
                        clients.push(HubClient {
                            w,
                            out: free_out
                                .pop()
                                .map(|mut v| {
                                    v.clear();
                                    v
                                })
                                .unwrap_or_default(),
                            pending: Vec::new(),
                            read,
                            closed,
                            session,
                            stop,
                            abort,
                        });
                        let i = clients.len() - 1;
                        let (mut dead, n0) = {
                            let c = &mut clients[i];
                            write_some(&mut c.w, &config_batch)
                        };
                        if !dead {
                            if n0 < config_batch.len() {
                                // Config write is pending: keep a shared snapshot
                                // and queue the keyframe backlog behind it.
                                let snap = config_snap
                                    .get_or_insert_with(|| Arc::new(config_batch.clone()))
                                    .clone();
                                clients[i].pending.push(PendingChunk { data: snap, off: n0 });
                                if !key_batch.is_empty() {
                                    let snap = key_snap
                                        .get_or_insert_with(|| Arc::new(key_batch.clone()))
                                        .clone();
                                    clients[i]
                                        .pending
                                        .push(PendingChunk { data: snap, off: 0 });
                                }
                            } else {
                                let (d1, n1) = {
                                    let c = &mut clients[i];
                                    write_some(&mut c.w, &key_batch)
                                };
                                dead = d1;
                                if !dead && n1 < key_batch.len() {
                                    let snap = key_snap
                                        .get_or_insert_with(|| Arc::new(key_batch.clone()))
                                        .clone();
                                    clients[i]
                                        .pending
                                        .push(PendingChunk { data: snap, off: n1 });
                                }
                            }
                        }
                        if dead {
                            remove_hub_client(&mut clients, i, &stream, &mut free_out);
                        }
                    }
                    None => break,
                }
            }
            tag = reader.recv() => {
                let Some(tag) = tag else { break };
                // Reuse one batch buffer for all tags that are ready now. This
                // turns a wakeup per tag into one write burst per client.
                batch.clear();
                push_hub_start_tag(
                    &stream,
                    &tag,
                    &mut batch,
                    &mut key_batch,
                    &mut config_batch,
                    &mut need_keyframe,
                );
                while let Some(t) = reader.try_next() {
                    push_hub_start_tag(
                        &stream,
                        &t,
                        &mut batch,
                        &mut key_batch,
                        &mut config_batch,
                        &mut need_keyframe,
                    );
                }
                let batch_us = hub_batch_us();
                if batch_us > 0 && clients.len() >= 128 && batch.len() < 1 << 20 {
                    tokio::time::sleep(std::time::Duration::from_micros(batch_us)).await;
                    while let Some(t) = reader.try_next() {
                        push_hub_start_tag(
                            &stream,
                            &t,
                            &mut batch,
                            &mut key_batch,
                            &mut config_batch,
                            &mut need_keyframe,
                        );
                        if batch.len() >= 1 << 20 {
                            break;
                        }
                    }
                }
                if seen >= 64 && seen & 63 == 0 {
                    stream.record_latency(
                        tag.created.elapsed().as_micros().min(u32::MAX as u128) as u32,
                    );
                }
                seen = seen.wrapping_add(1);
                if batch.is_empty() {
                    continue;
                }
                // Estimate stream bitrate from this wakeup batch; adapt the
                // per-viewer slow-client bound to ~3 s of measured bitrate.
                let now = tokio::time::Instant::now();
                let dt = now
                    .duration_since(last_batch_at)
                    .as_secs_f64()
                    .clamp(0.005, 5.0);
                last_batch_at = now;
                let inst = batch.len() as f64 / dt;
                rate_bps = if rate_bps == 0.0 {
                    inst
                } else {
                    rate_bps * 0.5 + inst * 0.5
                };
                let max_buffer = max_buffer_override
                    .unwrap_or_else(|| adaptive_hub_max_buffer(rate_bps));
                // New backlog content: drop cached snapshots; pending viewers
                // already hold their own Arc references.
                key_snap = None;
                config_snap = None;
                let mut i = 0;
                while i < clients.len() {
                    let c = &mut clients[i];
                    let mut dead = false;
                    // 1) Drain any shared config/keyframe backlog snapshots first.
                    while !c.pending.is_empty() {
                        let (d, n) = {
                            let p = &mut c.pending[0];
                            if p.off >= p.data.len() {
                                (false, 0)
                            } else {
                                write_some(&mut c.w, &p.data[p.off..])
                            }
                        };
                        if d {
                            dead = true;
                            break;
                        }
                        let p = &mut c.pending[0];
                        p.off += n;
                        if p.off < p.data.len() {
                            break; // socket is Pending on the shared backlog
                        }
                        c.pending.remove(0);
                    }
                    if !dead && !c.pending.is_empty() {
                        // Backlog still pending: queue live bytes behind it.
                        if c.out.len() + batch.len() > max_buffer {
                            dead = true;
                        } else {
                            c.out.extend_from_slice(&batch);
                            i += 1;
                            continue;
                        }
                    }
                    if !dead && c.out.len() + batch.len() > max_buffer {
                        dead = true;
                    }
                    if !dead {
                        let w = &mut c.w;
                        let out = &mut c.out;
                        if out.is_empty() {
                            // Fast path: a writable socket writes straight from the
                            // shared batch, avoiding a copy into the per-client
                            // buffer. Only a partial/Pending write retains bytes.
                            let mut off = 0usize;
                            while off < batch.len() {
                                let waker = Waker::noop();
                                let mut cx = Context::from_waker(waker);
                                match Pin::new(&mut **w).poll_write(&mut cx, &batch[off..]) {
                                    Poll::Ready(Ok(0)) => { dead = true; break; }
                                    Poll::Ready(Ok(n)) => { off += n; }
                                    Poll::Ready(Err(_)) => { dead = true; break; }
                                    Poll::Pending => {
                                        out.extend_from_slice(&batch[off..]);
                                        break;
                                    }
                                }
                            }
                        } else {
                            out.extend_from_slice(&batch);
                            while !out.is_empty() {
                                let waker = Waker::noop();
                                let mut cx = Context::from_waker(waker);
                                match Pin::new(&mut **w).poll_write(&mut cx, out) {
                                    Poll::Ready(Ok(0)) => { dead = true; break; }
                                    Poll::Ready(Ok(n)) => { out.drain(..n); }
                                    Poll::Ready(Err(_)) => { dead = true; break; }
                                    Poll::Pending => break,
                                }
                            }
                        }
                        if out.is_empty() && out.capacity() > 8 * 1024 {
                            // Release a large slow-client backlog allocation once drained.
                            *out = Vec::new();
                        }
                    }
                    if dead {
                        remove_hub_client(&mut clients, i, &stream, &mut free_out);
                    } else {
                        i += 1;
                    }
                }
            }
            _ = sweeper.tick() => {
                let mut i = 0;
                while i < clients.len() {
                    let mut dead = clients[i].stop.load(std::sync::atomic::Ordering::Relaxed)
                        || clients[i].closed.as_ref().is_some_and(|c| *c.borrow());
                    if !dead {
                        // HTTP-FLV clients are detected here: poll the read half
                        // for EOF/error. A closed viewer is removed within one
                        // sweep (2 s) without a dedicated read task.
                        if let Some(r) = clients[i].read.as_mut() {
                            let mut buf = [0u8; 64];
                            let mut rb = ReadBuf::new(&mut buf);
                            let waker = Waker::noop();
                            let mut cx = Context::from_waker(waker);
                            match Pin::new(&mut **r).poll_read(&mut cx, &mut rb) {
                                Poll::Ready(Ok(())) => {
                                    if rb.filled().is_empty() {
                                        dead = true;
                                    }
                                }
                                Poll::Ready(Err(_)) => dead = true,
                                Poll::Pending => {}
                            }
                        }
                    }
                    if !dead {
                        let waker = Waker::noop();
                        let mut cx = Context::from_waker(waker);
                        if let Poll::Ready(Err(_)) =
                            Pin::new(&mut *clients[i].w).poll_flush(&mut cx)
                        {
                            dead = true;
                        }
                    }
                    if dead {
                        remove_hub_client(&mut clients, i, &stream, &mut free_out);
                    } else {
                        i += 1;
                    }
                }
            }
        }
    }
    for c in clients.drain(..) {
        if let Some(abort) = c.abort {
            abort.abort();
        }
        stream.leave();
        stream.unregister_session(c.session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_tag_scales_timestamps() {
        let a = Arc::new(crate::flv::FlvTag::new(9, 1000, vec![0x17, 1]));
        let b = Arc::new(crate::flv::FlvTag::new(9, 2000, vec![0x17, 1]));
        let mut fast = None;
        let a2 = speed_tag(&a, &mut fast, 2.0);
        let b2 = speed_tag(&b, &mut fast, 2.0);
        assert_eq!(a2.timestamp, 0);
        assert_eq!(b2.timestamp, 2000);
        let mut slow = None;
        let _ = speed_tag(&a, &mut slow, 0.5);
        let b3 = speed_tag(&b, &mut slow, 0.5);
        assert_eq!(b3.timestamp, 500);
    }

    #[test]
    fn start_waits_for_a_real_keyframe() {
        let audio = crate::flv::FlvTag::new(8, 0, vec![0xaf, 1]);
        let config = crate::flv::FlvTag::new(9, 0, vec![0x17, 0, 0, 0]);
        let inter = crate::flv::FlvTag::new(9, 40, vec![0x27, 1, 0, 0]);
        let key = crate::flv::FlvTag::new(9, 12000, vec![0x17, 1, 0, 0]);
        let mut need = true;
        assert!(start_tag_allowed(&audio, &mut need));
        assert!(start_tag_allowed(&config, &mut need));
        assert!(need);
        assert!(!start_tag_allowed(&inter, &mut need));
        assert!(start_tag_allowed(&key, &mut need));
        assert!(!need);
        assert!(start_tag_allowed(&inter, &mut need));
    }

    #[test]
    fn hub_key_batch_starts_at_keyframe() {
        let config = crate::flv::FlvTag::new(9, 0, vec![0x17, 0, 0, 0]);
        let inter = crate::flv::FlvTag::new(9, 40, vec![0x27, 1, 0, 0]);
        let key = crate::flv::FlvTag::new(9, 12000, vec![0x17, 1, 0, 0]);
        let mut batch = Vec::new();
        let mut key_batch = Vec::new();
        let mut config_batch = Vec::new();
        let mut need = true;
        let mgr = crate::stream::StreamManager::new(16);
        let stream = mgr.get_or_create("live", "hub-key-batch");
        push_hub_start_tag(
            &stream,
            &config,
            &mut batch,
            &mut key_batch,
            &mut config_batch,
            &mut need,
        );
        push_hub_start_tag(
            &stream,
            &inter,
            &mut batch,
            &mut key_batch,
            &mut config_batch,
            &mut need,
        );
        push_hub_start_tag(
            &stream,
            &key,
            &mut batch,
            &mut key_batch,
            &mut config_batch,
            &mut need,
        );
        push_hub_start_tag(
            &stream,
            &inter,
            &mut batch,
            &mut key_batch,
            &mut config_batch,
            &mut need,
        );
        assert!(!config_batch.is_empty());
        assert!(key_batch.len() > key.bytes().len());
        assert_eq!(&key_batch[..key.bytes().len()], key.bytes());
    }
}
