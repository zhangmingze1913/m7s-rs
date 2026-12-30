//! Stream registry with a GOP cache and broadcast fan-out.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::flv::FlvTag;
use crate::time::{now_ms, rfc3339};

pub type SharedTag = Arc<FlvTag>;

/// Fixed-capacity, lock-free latency sampler.
///
/// Viewers record one sample every 64 tags, so with thousands of viewers a
/// `Mutex<VecDeque<u32>>` becomes a global contention point. A ring of atomics
/// keeps recording O(1) with no lock; percentiles are computed on read.
const LATENCY_CAPACITY: usize = 4096;

struct LatencySamples {
    slots: std::sync::OnceLock<Vec<AtomicU32>>,
    written: AtomicU64,
}

impl LatencySamples {
    fn new() -> Self {
        Self {
            slots: std::sync::OnceLock::new(),
            written: AtomicU64::new(0),
        }
    }

    fn ensure_slots(&self) -> &[AtomicU32] {
        self.slots
            .get_or_init(|| (0..LATENCY_CAPACITY).map(|_| AtomicU32::new(0)).collect())
    }

    #[inline]
    fn record(&self, micros: u32) {
        let slots = self.ensure_slots();
        let n = self.written.fetch_add(1, Ordering::Relaxed);
        let idx = (n as usize) % LATENCY_CAPACITY;
        slots[idx].store(micros, Ordering::Relaxed);
    }

    fn len(&self) -> usize {
        if self.slots.get().is_none() {
            return 0;
        }
        self.written
            .load(Ordering::Relaxed)
            .min(LATENCY_CAPACITY as u64) as usize
    }

    fn p99(&self) -> u64 {
        let Some(slots) = self.slots.get() else {
            return 0;
        };
        // Reuse a per-thread scratch buffer and select the order statistic
        // in O(n) average instead of allocating + fully sorting a Vec per
        // stream on every full `/api/streams` request. The returned value is
        // identical to sorted[floor(len*99/100)] of the positive samples.
        thread_local! {
            static P99_SCRATCH: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        P99_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            scratch.clear();
            scratch.extend(
                (0..self.len())
                    .map(|i| slots[i].load(Ordering::Relaxed))
                    .filter(|v| *v > 0),
            );
            if scratch.is_empty() {
                return 0;
            }
            let idx = (scratch.len() * 99 / 100).min(scratch.len() - 1);
            let (_, v, _) = scratch.select_nth_unstable(idx);
            *v as u64
        })
    }
}

static NEXT_HUB_ID: AtomicU64 = AtomicU64::new(1);

pub struct Stream {
    pub app: String,
    pub name: String,
    key: String,
    hub_id: u64,
    metadata: RwLock<Option<SharedTag>>,
    configs: RwLock<Vec<SharedTag>>,
    tx: std::sync::OnceLock<broadcast::Sender<SharedTag>>,
    subscribers: AtomicUsize,
    bytes: AtomicU64,
    latencies: LatencySamples,
    started_ms: i64,
    gop_cache: usize,
    /// Monotonic last timestamp; atomic avoids a mutex on every tag.
    last_ts: AtomicU32,
    /// Wall-clock milliseconds of the last published tag (idle cleanup).
    last_activity_ms: AtomicU64,
    paused: AtomicBool,
    speed_bits: AtomicU64,
    sessions: std::sync::Mutex<HashMap<u64, Arc<AtomicBool>>>,
    next_session: AtomicU64,
    ring: Arc<crate::ring::RingBuffer<FlvTag>>,
    tap_tx: std::sync::OnceLock<broadcast::Sender<m7s_sdk::SharedTag>>,
    dispatcher: Arc<crate::dispatcher::Dispatcher>,
    /// Cached dispatcher-pool shard index; the stream key never changes.
    worker_idx: std::sync::OnceLock<usize>,
    /// Independent IDR/keyframe index: (timestamp_ms, cumulative bytes) for the
    /// most recent keyframes, newest at the back (bounded to 64 entries).
    idr_index: std::sync::Mutex<std::collections::VecDeque<(u32, u64)>>,
    idr_count: AtomicU64,
    last_idr_ts: AtomicU32,
}

impl Stream {
    pub fn new(app: &str, name: &str, gop_cache: usize) -> Self {
        // Legacy recorder/tap queues are intentionally small: a 1024-slot ring
        // per stream costs ~8KB and multiplies by 10K streams.
        let tx = std::sync::OnceLock::new();
        Self {
            app: app.to_string(),
            hub_id: NEXT_HUB_ID.fetch_add(1, Ordering::Relaxed),
            name: name.to_string(),
            key: format!("{app}/{name}"),
            metadata: RwLock::new(None),
            configs: RwLock::new(Vec::new()),
            tx,
            subscribers: AtomicUsize::new(0),
            bytes: AtomicU64::new(0),
            latencies: LatencySamples::new(),
            started_ms: now_ms(),
            gop_cache: gop_cache.max(1),
            last_ts: AtomicU32::new(0),
            last_activity_ms: AtomicU64::new(crate::time::now_ms() as u64),
            paused: AtomicBool::new(false),
            speed_bits: AtomicU64::new(1.0f64.to_bits()),
            sessions: std::sync::Mutex::new(HashMap::new()),
            next_session: AtomicU64::new(1),
            // Snapshots never read more than `gop_cache` tags, so 1x is enough;
            // the old 2x ring doubled per-stream GOP memory for no consumer.
            ring: crate::ring::RingBuffer::new(gop_cache.max(64)),
            tap_tx: std::sync::OnceLock::new(),
            dispatcher: crate::dispatcher::Dispatcher::new(150),
            worker_idx: std::sync::OnceLock::new(),
            idr_index: std::sync::Mutex::new(std::collections::VecDeque::new()),
            idr_count: AtomicU64::new(0),
            last_idr_ts: AtomicU32::new(0),
        }
    }

    pub fn hub_id(&self) -> u64 {
        self.hub_id
    }

    pub fn last_activity_ms(&self) -> u64 {
        self.last_activity_ms.load(Ordering::Relaxed)
    }

    pub fn key(&self) -> String {
        // Built once at construction; avoid reformatting per status read.
        self.key.clone()
    }

    pub fn started_ms(&self) -> i64 {
        self.started_ms
    }

    /// Publish one media/metadata tag into the stream.
    ///
    /// Order matters: cache/config must be updated before fan-out so a viewer
    /// that subscribes concurrently can still obtain codec config from backlog.
    pub fn push(&self, tag: SharedTag) {
        let mut tag = tag;
        self.last_activity_ms
            .store(crate::time::now_ms() as u64, Ordering::Relaxed);
        // Monotonic timestamp guard: `fetch_max` is lock-free and returns the
        // previous maximum, so the common increasing case costs one atomic.
        let previous = self.last_ts.fetch_max(tag.timestamp, Ordering::AcqRel);
        if tag.timestamp.saturating_add(1000) < previous {
            let mut fixed = (*tag).clone();
            fixed.timestamp = previous.saturating_add(40);
            self.last_ts.fetch_max(fixed.timestamp, Ordering::AcqRel);
            tag = Arc::new(fixed);
        }
        if self.paused.load(Ordering::Relaxed) {
            return;
        }
        // Append to the per-stream history ring used by debug/backlog paths.
        self.ring.push(tag.clone());
        if let Some(tap) = self.tap_tx.get() {
            if tap.receiver_count() > 0 {
                let _ = tap.send(Arc::new(m7s_sdk::Tag {
                    tag_type: tag.tag_type,
                    timestamp: tag.timestamp,
                    data: tag.data.clone(),
                }));
            }
        }
        self.bytes
            .fetch_add(tag.data.len() as u64 + 11, Ordering::Relaxed);
        // Independent IDR list: maintained on the publish hot path with a cheap
        // branch (keyframes only), so late-join/seek/status can query recent
        // keyframe timestamps without scanning the RingBuffer window.
        if tag.is_video_keyframe() {
            self.idr_count.fetch_add(1, Ordering::Relaxed);
            self.last_idr_ts.store(tag.timestamp, Ordering::Relaxed);
            if let Ok(mut q) = self.idr_index.lock() {
                q.push_back((tag.timestamp, self.bytes.load(Ordering::Relaxed)));
                while q.len() > 64 {
                    q.pop_front();
                }
            }
        }
        // AVC/AAC sequence headers replace any previous config of same type.
        if (tag.tag_type == 9 || tag.tag_type == 8)
            && tag.data.len() > 1
            && (tag.data[1] == 0 || (tag.data[0] & 0x80 != 0 && tag.data[0] & 1 == 0))
        {
            let mut configs = self.configs.write().unwrap_or_else(|e| e.into_inner());
            configs.retain(|t| t.tag_type != tag.tag_type);
            configs.push(tag.clone());
        }
        if tag.tag_type == 18 {
            *self.metadata.write().unwrap_or_else(|e| e.into_inner()) = Some(tag.clone());
        }
        // Fan-out is last: readers must be able to see the ring/config above.
        if let Some(pool) = crate::dispatcher::pool() {
            let idx = *self.worker_idx.get_or_init(|| pool.worker_for(&self.key));
            pool.push_at(idx, self.dispatcher.clone(), tag.clone());
        } else {
            self.dispatcher.push(tag.clone());
        }
        // Legacy broadcaster: only recorders / `subscribe()` consumers use it.
        // Skip the send entirely when nobody is listening so the common
        // live-streaming case does not pay for a second fan-out structure.
        if let Some(tx) = self.tx.get() {
            if tx.receiver_count() > 0 {
                let _ = tx.send(tag);
            }
        }
    }

    /// Recent GOP snapshot for SDP/config probing without registering a subscriber.
    pub fn cache_snapshot(&self) -> Vec<SharedTag> {
        let configs: Vec<SharedTag> = self
            .configs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        // Reserve the maximum GOP size once; otherwise every join grows the
        // vector after configs and copies the tag pointers again.
        let mut out: Vec<SharedTag> = Vec::with_capacity(configs.len() + self.gop_cache);
        out.extend(configs);
        // Replay at most the latest keyframe GOP. Sending all 500 tags to
        // every new 10K viewer made join bursts write megabytes per client.
        let mut recent = self.ring.snapshot(self.gop_cache);
        // Prefer the independent IDR index (O(1) timestamp lookup) to find the
        // latest keyframe in the snapshot; fall back to the ring scan when the
        // index has no entry (e.g. keyframe predates this index).
        let latest_idr = self.latest_idr_ts();
        let pos = latest_idr.and_then(|ts| {
            recent
                .iter()
                .rposition(|t| t.is_video_keyframe() && t.timestamp == ts)
        });
        if let Some(pos) = pos.or_else(|| recent.iter().rposition(|t| t.is_video_keyframe())) {
            recent.drain(..pos);
        } else {
            // No keyframe in the cache: a viewer cannot start decoding from
            // mid-GOP video. Keep only config/audio tags and wait for the next
            // live keyframe instead of sending undecodable video.
            recent.retain(|t| t.tag_type != 9 || t.is_video_config());
            if recent.len() > 100 {
                let cut = recent.len() - 100;
                recent.drain(..cut);
            }
        }
        out.extend(recent);
        out
    }

    /// Latest codec config tags (AVC/AAC sequence headers) only. Used to seed a
    /// freshly-started HTTP-FLV hub so late-joining viewers (and audio-only
    /// streams converted from Opus→AAC, whose ASC is published once at start)
    /// still receive the decoder configuration before live frames.
    pub fn config_snapshot(&self) -> Vec<SharedTag> {
        self.configs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    /// Full cache without latest-GOP trimming, for VOD/fMP4 playlist logic.
    pub fn cache_snapshot_all(&self) -> Vec<SharedTag> {
        let mut out: Vec<SharedTag> = self
            .configs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        out.extend(self.ring.snapshot(self.gop_cache));
        out
    }

    /// Cheap `(has_video, has_keyframe)` check over configs + the recent ring
    /// window, without cloning the GOP snapshot. Used on the HTTP-FLV join hot
    /// path for every viewer.
    pub fn cached_video_flags(&self) -> (bool, bool) {
        let (mut has_video, mut has_key) = {
            let configs = self.configs.read().unwrap_or_else(|e| e.into_inner());
            (
                configs.iter().any(|t| t.tag_type == 9),
                configs.iter().any(|t| t.is_video_keyframe()),
            )
        };
        self.ring.for_each_recent(self.gop_cache, |t| {
            if t.tag_type == 9 {
                has_video = true;
                if t.is_video_keyframe() {
                    has_key = true;
                }
            }
        });
        (has_video, has_key)
    }

    /// Latest keyframe timestamp (ms) recorded in the independent IDR index.
    pub fn latest_idr_ts(&self) -> Option<u32> {
        let q = self.idr_index.lock().ok()?;
        q.back().map(|e| e.0)
    }

    /// Total keyframes seen on this stream (monotonic).
    pub fn idr_count(&self) -> u64 {
        self.idr_count.load(Ordering::Relaxed)
    }

    /// Independent IDR list: recent `(timestamp_ms, cumulative_bytes)` entries,
    /// oldest first, at most 64 (newest at the back).
    pub fn idr_list(&self) -> Vec<(u32, u64)> {
        self.idr_index
            .lock()
            .map(|q| q.iter().copied().collect())
            .unwrap_or_default()
    }

    pub fn ring_reader_latest(&self) -> crate::ring::RingReader<FlvTag> {
        self.subscribers.fetch_add(1, Ordering::Relaxed);
        self.ring.subscribe_latest()
    }

    /// Reader whose cached backlog starts at the first tag >= `start`.
    pub fn dispatch_reader_seek(&self, start: u32) -> crate::dispatcher::DispatchReader {
        self.subscribers.fetch_add(1, Ordering::Relaxed);
        let mut tags = self.ring.snapshot(self.gop_cache);
        tags.retain(|t| t.timestamp >= start);
        self.dispatcher.subscribe(tags)
    }

    pub fn dispatch_reader(&self) -> crate::dispatcher::DispatchReader {
        self.subscribers.fetch_add(1, Ordering::Relaxed);
        self.dispatcher.subscribe(self.cache_snapshot())
    }

    /// Full ring backlog (no latest-GOP trimming) with the latest codec config
    /// tags prepended, for segmenters/recorders.
    ///
    /// Config tags are kept outside the bounded ring, so a segmenter that
    /// starts after the ring has evicted the original config would otherwise
    /// emit HLS segments without SPS/PPS. Config tags still present in the ring
    /// are removed from the tail to avoid parsing stale duplicates.
    pub fn tag_reader_all(&self) -> Box<dyn m7s_sdk::TagReader> {
        self.subscribers.fetch_add(1, Ordering::Relaxed);
        let is_config = |t: &FlvTag| match t.tag_type {
            9 => {
                t.data.len() > 1
                    && (t.data[1] == 0 || (t.data[0] & 0x80 != 0 && t.data[0] & 1 == 0))
            }
            8 => t.data.len() > 1 && t.data[1] == 0,
            _ => false,
        };
        let configs: Vec<SharedTag> = self
            .configs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect();
        let ring = self.ring.snapshot(self.gop_cache);
        let mut tags = Vec::with_capacity(configs.len() + ring.len());
        tags.extend(configs.iter().cloned());
        if configs.is_empty() {
            tags.extend(ring);
        } else {
            tags.extend(ring.into_iter().filter(|t| !is_config(t)));
        }
        Box::new(StreamTagReaderAll(self.dispatcher.subscribe(tags)))
    }

    /// Reader for shared hubs that account subscribers per client instead.
    pub fn dispatch_reader_uncounted(&self) -> crate::dispatcher::DispatchReader {
        self.dispatcher.subscribe(self.cache_snapshot())
    }

    pub fn add_subscriber(&self) {
        self.subscribers.fetch_add(1, Ordering::Relaxed);
    }

    pub fn ring_reader(&self) -> crate::ring::RingReader<FlvTag> {
        self.subscribers.fetch_add(1, Ordering::Relaxed);
        self.ring.subscribe()
    }

    pub fn subscribe(&self) -> (Vec<SharedTag>, broadcast::Receiver<SharedTag>) {
        self.subscribers.fetch_add(1, Ordering::Relaxed);
        let mut cache: Vec<SharedTag> = self.ring.snapshot(self.gop_cache);
        for config in self
            .configs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .rev()
        {
            if !cache.iter().any(|t| Arc::ptr_eq(t, config)) {
                cache.insert(0, config.clone());
            }
        }
        let tx = self.tx.get_or_init(|| broadcast::channel(64).0);
        (cache, tx.subscribe())
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn set_speed(&self, speed: f64) {
        self.speed_bits
            .store(speed.clamp(0.05, 8.0).to_bits(), Ordering::Relaxed);
    }

    pub fn speed(&self) -> f64 {
        f64::from_bits(self.speed_bits.load(Ordering::Relaxed))
    }

    pub fn leave(&self) {
        self.subscribers.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn register_session(&self) -> (u64, Arc<AtomicBool>) {
        let id = self.next_session.fetch_add(1, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, stop.clone());
        (id, stop)
    }

    pub fn unregister_session(&self, id: u64) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }

    pub fn stop_session(&self, id: u64) -> bool {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .map(|s| {
                s.store(true, Ordering::Relaxed);
                true
            })
            .unwrap_or(false)
    }

    pub fn sessions_json(&self) -> Vec<Value> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(id, stop)| json!({"id":id,"stream":self.key(),"stopping":stop.load(Ordering::Relaxed)}))
            .collect()
    }

    /// Current viewer count. Used by the HTTP-FLV path to pick a batching
    /// strategy without touching the subscriber atomic directly.
    pub fn subscriber_count(&self) -> usize {
        self.subscribers.load(Ordering::Relaxed)
    }

    pub fn record_latency(&self, micros: u32) {
        self.latencies.record(micros);
    }

    fn latency_p99(&self) -> u64 {
        self.latencies.p99()
    }

    pub fn metadata(&self) -> Option<SharedTag> {
        self.metadata
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Both codec names with a single configs lock and no String allocations.
    fn codec_names(&self) -> (&'static str, &'static str) {
        let configs = self.configs.read().unwrap_or_else(|e| e.into_inner());
        let mut video = "";
        let mut audio = "";
        if let Some(tag) = configs.iter().find(|t| t.tag_type == 9) {
            video = if tag.data.len() >= 5 && tag.data[0] & 0x80 != 0 {
                match &tag.data[1..5] {
                    b"hvc1" | b"hev1" => "h265",
                    b"av01" => "av1",
                    b"vp09" => "vp9",
                    _ => "unknown",
                }
            } else {
                match tag.data.first().map(|b| b & 0x0f).unwrap_or(0) {
                    7 => "h264",
                    12 => "h265",
                    _ => "unknown",
                }
            };
        }
        if let Some(tag) = configs.iter().find(|t| t.tag_type == 8) {
            audio = match tag.data.first().map(|b| b >> 4).unwrap_or(0) {
                10 => "aac",
                7 => "alaw",
                8 => "ulaw",
                2 => "mp3",
                _ => "unknown",
            };
        }
        (video, audio)
    }

    pub fn video_codec(&self) -> String {
        self.codec_names().0.to_string()
    }

    pub fn audio_codec(&self) -> String {
        self.codec_names().1.to_string()
    }

    fn push_json_str(out: &mut Vec<u8>, s: &str) {
        // Fast path: JSON strings without quotes/backslashes/control bytes need
        // no escaping (UTF-8 passes through, matching serde_json's default
        // formatter). Fall back to serde_json for anything else.
        if s.bytes().all(|b| b >= 0x20 && b != b'"' && b != b'\\') {
            out.reserve(s.len() + 2);
            out.push(b'"');
            out.extend_from_slice(s.as_bytes());
            out.push(b'"');
        } else {
            let _ = serde_json::to_writer(&mut *out, s);
        }
    }

    /// Decimal append without `std::fmt` machinery (all JSON numeric fields are
    /// non-negative integers; output identical to `write!("{v}")`).
    #[inline]
    fn push_u64(out: &mut Vec<u8>, mut v: u64) {
        let mut buf = [0u8; 20];
        let mut i = buf.len();
        loop {
            i -= 1;
            buf[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        out.extend_from_slice(&buf[i..]);
    }

    /// Append this stream's JSON object directly to `out`, avoiding a
    /// per-stream `serde_json::Value` (and its BTreeMap/strings) for the hot
    /// `/api/streams` endpoint. Key order matches `serde_json::to_string(&json!())`
    /// (alphabetical, default Map): the fast test compares byte-for-byte.
    pub fn write_json_to(&self, out: &mut Vec<u8>, brief: bool) {
        let (video, audio) = self.codec_names();
        let subscribers = self.subscribers.load(Ordering::Relaxed);
        let bytes = self.bytes.load(Ordering::Relaxed);
        let cached_tags = self.ring.len().min(self.gop_cache);
        let idr_count = self.idr_count.load(Ordering::Relaxed);
        out.extend_from_slice(b"{\"app\":");
        Self::push_json_str(out, &self.app);
        out.extend_from_slice(b",\"audio_codec\":");
        Self::push_json_str(out, audio);
        out.extend_from_slice(b",\"bytes\":");
        Self::push_u64(out, bytes);
        out.extend_from_slice(b",\"cached_tags\":");
        Self::push_u64(out, cached_tags as u64);
        out.extend_from_slice(b",\"idr_count\":");
        Self::push_u64(out, idr_count);
        out.extend_from_slice(b",\"key\":");
        Self::push_json_str(out, &self.key);
        if !brief {
            out.extend_from_slice(b",\"last_idr_ms\":");
            Self::push_u64(out, self.last_idr_ts.load(Ordering::Relaxed) as u64);
            out.extend_from_slice(b",\"latency_p99_us\":");
            Self::push_u64(out, self.latency_p99());
            out.extend_from_slice(b",\"latency_samples\":");
            Self::push_u64(out, self.latencies.len() as u64);
        }
        out.extend_from_slice(b",\"name\":");
        Self::push_json_str(out, &self.name);
        if !brief {
            out.extend_from_slice(b",\"started\":");
            crate::time::write_rfc3339(self.started_ms, out);
        }
        out.extend_from_slice(b",\"subscribers\":");
        Self::push_u64(out, subscribers as u64);
        out.extend_from_slice(b",\"video_codec\":");
        Self::push_json_str(out, video);
        out.push(b'}');
    }

    pub fn json(&self) -> Value {
        let (video_codec, audio_codec) = self.codec_names();
        json!({
            "app": self.app,
            "name": self.name,
            "key": self.key.as_str(),
            "subscribers": self.subscribers.load(Ordering::Relaxed),
            "bytes": self.bytes.load(Ordering::Relaxed),
            "started": rfc3339(self.started_ms),
            "cached_tags": self.ring.len().min(self.gop_cache),
            "video_codec": video_codec,
            "audio_codec": audio_codec,
            "latency_p99_us": self.latency_p99(),
            "latency_samples": self.latencies.len(),
            "idr_count": self.idr_count.load(Ordering::Relaxed),
            "last_idr_ms": self.last_idr_ts.load(Ordering::Relaxed),
        })
    }

    /// Lightweight stream view for high-frequency monitoring (`/api/streams?brief=1`).
    /// Omits latency samples/p99 (which force per-stream atomic sampling) and keeps
    /// the fields dashboards/load-balancers actually poll.
    pub fn brief_json(&self) -> Value {
        let (video_codec, audio_codec) = self.codec_names();
        json!({
            "key": self.key.as_str(),
            "app": self.app,
            "name": self.name,
            "subscribers": self.subscribers.load(Ordering::Relaxed),
            "bytes": self.bytes.load(Ordering::Relaxed),
            "video_codec": video_codec,
            "audio_codec": audio_codec,
            "cached_tags": self.ring.len().min(self.gop_cache),
            "idr_count": self.idr_count.load(Ordering::Relaxed),
        })
    }
}

pub struct StreamManager {
    /// Ordered map: key order is the `/api/streams` sort order, so hot
    /// read/list paths iterate directly and skip an 8K-entry sort per poll.
    streams: RwLock<BTreeMap<String, Arc<Stream>>>,
    aliases: RwLock<HashMap<String, String>>,
    gop_cache: usize,
}

impl StreamManager {
    pub fn new(gop_cache: usize) -> Arc<Self> {
        Arc::new(Self {
            streams: RwLock::new(BTreeMap::new()),
            aliases: RwLock::new(HashMap::new()),
            gop_cache,
        })
    }

    pub fn try_get_or_create(&self, app: &str, name: &str) -> Option<Arc<Stream>> {
        let key = format!("{app}/{name}");
        if let Some(stream) = self
            .streams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return Some(stream.clone());
        }
        if !crate::license::seats_available(self.count() as u32) {
            return None;
        }
        let mut streams = self.streams.write().unwrap_or_else(|e| e.into_inner());
        if !streams.contains_key(&key) {
            if let Some(tenant) = crate::tenant::get(app) {
                let used = streams.values().filter(|s| s.app == app).count();
                if used >= tenant.max_streams {
                    return None;
                }
            }
        }
        let created = !streams.contains_key(&key);
        let stream = streams
            .entry(key)
            .or_insert_with(|| Arc::new(Stream::new(app, name, self.gop_cache)))
            .clone();
        drop(streams);
        if created {
            crate::events::publish("stream.created", &format!("{app}/{name}"));
        }
        Some(stream)
    }

    pub fn get_or_create(&self, app: &str, name: &str) -> Arc<Stream> {
        self.try_get_or_create(app, name)
            .expect("stream seat limit exceeded")
    }

    pub fn remove(&self, app: &str, name: &str) -> bool {
        let key = format!("{app}/{name}");
        let removed = self
            .streams
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key)
            .is_some();
        if removed {
            self.aliases
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|_, target| target != &key);
            crate::events::publish("stream.removed", &format!("{app}/{name}"));
        }
        removed
    }

    /// Drop streams with no subscribers that have not published for
    /// `timeout_ms`. `0` disables cleanup.
    pub fn remove_idle(&self, timeout_ms: u64) -> usize {
        if timeout_ms == 0 {
            return 0;
        }
        let now = crate::time::now_ms() as u64;
        let keys: Vec<(String, String)> = self
            .streams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|s| {
                !s.is_paused()
                    && s.subscriber_count() == 0
                    && now.saturating_sub(s.last_activity_ms()) >= timeout_ms
            })
            .map(|s| (s.app.clone(), s.name.clone()))
            .collect();
        let mut removed = 0;
        for (app, name) in keys {
            if self.remove(&app, &name) {
                removed += 1;
            }
        }
        removed
    }

    pub fn get(&self, app: &str, name: &str) -> Option<Arc<Stream>> {
        let key = format!("{app}/{name}");
        if let Some(s) = self
            .streams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned()
        {
            return Some(s);
        }
        let target = self
            .aliases
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned();
        let target = target?;
        let (a, n) = target.split_once('/')?;
        if a == app && n == name {
            return None;
        }
        self.get(a, n)
    }

    pub fn set_alias(&self, stream_path: &str, alias: &str) -> bool {
        if !stream_path.contains('/') || !alias.contains('/') {
            return false;
        }
        self.aliases
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(alias.to_string(), stream_path.to_string());
        if let Some(db) = crate::meta_db::global() {
            let _ = db.upsert_alias(alias, stream_path);
        }
        true
    }

    pub fn remove_alias(&self, alias: &str) -> bool {
        let removed = self
            .aliases
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(alias)
            .is_some();
        if let Some(db) = crate::meta_db::global() {
            let _ = db.delete_alias(alias);
        }
        removed
    }

    pub fn restore_aliases(&self) {
        let Some(db) = crate::meta_db::global() else {
            return;
        };
        let Ok(rows) = db.list_aliases() else { return };
        let mut aliases = self.aliases.write().unwrap_or_else(|e| e.into_inner());
        for (stream_path, alias) in rows {
            aliases.entry(alias).or_insert(stream_path);
        }
    }

    pub fn aliases(&self) -> Vec<Value> {
        self.aliases
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(alias, path)| json!({"streamPath":path,"alias":alias,"status":1}))
            .collect()
    }

    pub fn stop_session(&self, id: u64) -> bool {
        self.streams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .any(|s| s.stop_session(id))
    }

    pub fn sessions_json(&self) -> Vec<Value> {
        self.streams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .flat_map(|s| s.sessions_json())
            .collect()
    }

    pub fn list(&self) -> Vec<Value> {
        let refs: Vec<Arc<Stream>> = {
            let streams = self.streams.read().unwrap_or_else(|e| e.into_inner());
            streams.values().cloned().collect()
        };
        refs.into_iter().map(|s| s.json()).collect()
    }

    pub fn count(&self) -> usize {
        self.streams.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Sorted lightweight list: `Stream::brief_json` for every stream.
    /// Used by `GET /api/streams?brief=1` to keep large stream-table polling cheap.
    pub fn brief_list(&self) -> Vec<Value> {
        let refs: Vec<Arc<Stream>> = {
            let streams = self.streams.read().unwrap_or_else(|e| e.into_inner());
            streams.values().cloned().collect()
        };
        refs.into_iter().map(|s| s.brief_json()).collect()
    }

    /// Serialize the full `/api/streams` response body (or its `brief` variant)
    /// directly to bytes: sort stream references by key, then hand-write each
    /// object. This replaces 8K `Value` trees + BTreeMap key sorting + per-field
    /// String allocations with one byte buffer. Output is byte-identical to the
    /// previous `json!({"code":0,"data":...})` response (see tests/stream_json_fast.rs).
    pub fn streams_json(&self, brief: bool) -> Vec<u8> {
        let mut out = Vec::new();
        self.streams_json_into(brief, &mut out);
        out
    }

    /// Same output as `streams_json`, but appends into a caller-owned buffer
    /// (`out` is cleared first). Lets the HTTP endpoint reuse a retained
    /// capacity across requests instead of allocating/freeing ~2 MB each time.
    pub fn streams_json_into(&self, brief: bool, out: &mut Vec<u8>) {
        out.clear();
        // Snapshot Arc refs and release the manager read lock before
        // serializing: an 8K response takes ~14 ms; stream create/remove (write
        // lock) must not wait for that. Arc clones are ~8 bytes each. The map
        // is a BTreeMap, so values() is already in key order (no 8K sort).
        let list: Vec<Arc<Stream>> = {
            let streams = self.streams.read().unwrap_or_else(|e| e.into_inner());
            streams.values().cloned().collect()
        };
        // Tuned to the measured full (~237-256 B/stream) and brief (~145-163 B)
        // sizes so the response buffer does not reallocate/copy at 8K streams.
        let per_stream = if brief { 165 } else { 260 };
        let needed = list.len().saturating_mul(per_stream) + 64;
        if out.capacity() < needed {
            out.reserve(needed);
        }
        if brief {
            out.extend_from_slice(b"{\"code\":0,\"data\":{\"brief\":true,\"streams\":[");
        } else {
            out.extend_from_slice(b"{\"code\":0,\"data\":{\"streams\":[");
        }
        for (i, s) in list.iter().enumerate() {
            if i > 0 {
                out.push(b',');
            }
            s.write_json_to(out, brief);
        }
        out.extend_from_slice(b"]}}");
    }

    /// O(streams) atomic aggregate for `/api/summary`: avoids building/serializing
    /// one JSON Value per stream just to sum subscribers and bytes.
    pub fn stats(&self) -> (usize, u64, u64) {
        let streams = self.streams.read().unwrap_or_else(|e| e.into_inner());
        let mut subscribers = 0u64;
        let mut bytes = 0u64;
        for s in streams.values() {
            subscribers += s.subscribers.load(Ordering::Relaxed) as u64;
            bytes += s.bytes.load(Ordering::Relaxed);
        }
        (streams.len(), subscribers, bytes)
    }

    pub fn subscriber_count(&self) -> usize {
        self.streams
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|s| s.subscribers.load(Ordering::Relaxed))
            .sum()
    }
}

impl m7s_sdk::TagSink for Stream {
    fn push_tag(&self, tag_type: u8, timestamp: u32, data: Vec<u8>) {
        self.push(Arc::new(FlvTag::new(tag_type, timestamp, data)));
    }

    fn leave(&self) {
        Stream::leave(self);
    }
}

struct StreamTagReader(crate::dispatcher::DispatchReader);

struct StreamTagReaderAll(crate::dispatcher::DispatchReader);

impl m7s_sdk::TagReader for StreamTagReaderAll {
    fn try_next(&mut self) -> Option<m7s_sdk::Tag> {
        let tag = self.0.try_next()?;
        Some(m7s_sdk::Tag {
            tag_type: tag.tag_type,
            timestamp: tag.timestamp,
            data: tag.data.clone(),
        })
    }
}

impl m7s_sdk::TagReader for StreamTagReader {
    fn try_next(&mut self) -> Option<m7s_sdk::Tag> {
        let tag = self.0.try_next()?;
        Some(m7s_sdk::Tag {
            tag_type: tag.tag_type,
            timestamp: tag.timestamp,
            data: tag.data.clone(),
        })
    }
}

impl m7s_sdk::TagStream for Stream {
    fn tag_reader(&self) -> Box<dyn m7s_sdk::TagReader> {
        Box::new(StreamTagReader(self.dispatch_reader()))
    }

    fn tap(&self) -> tokio::sync::broadcast::Receiver<m7s_sdk::SharedTag> {
        let tx = self.tap_tx.get_or_init(|| broadcast::channel(64).0);
        tx.subscribe()
    }

    fn snapshot(&self) -> Vec<m7s_sdk::Tag> {
        self.cache_snapshot()
            .iter()
            .map(|t| m7s_sdk::Tag {
                tag_type: t.tag_type,
                timestamp: t.timestamp,
                data: t.data.clone(),
            })
            .collect()
    }
    fn metadata(&self) -> Option<m7s_sdk::Tag> {
        Stream::metadata(self).map(|t| m7s_sdk::Tag {
            tag_type: t.tag_type,
            timestamp: t.timestamp,
            data: t.data.clone(),
        })
    }
}

impl m7s_sdk::StreamApi for StreamManager {
    fn stream(&self, app: &str, name: &str) -> Option<Arc<dyn m7s_sdk::TagStream>> {
        self.try_get_or_create(app, name)
            .map(|s| s as Arc<dyn m7s_sdk::TagStream>)
    }

    fn get(&self, app: &str, name: &str) -> Option<Arc<dyn m7s_sdk::TagStream>> {
        StreamManager::get(self, app, name).map(|s| s as Arc<dyn m7s_sdk::TagStream>)
    }

    fn remove(&self, app: &str, name: &str) -> bool {
        StreamManager::remove(self, app, name)
    }

    fn list(&self) -> Vec<m7s_sdk::StreamInfo> {
        StreamManager::list(self)
            .into_iter()
            .map(|s| m7s_sdk::StreamInfo {
                app: s["app"].as_str().unwrap_or("").to_string(),
                name: s["name"].as_str().unwrap_or("").to_string(),
                key: s["key"].as_str().unwrap_or("").to_string(),
                subscribers: s["subscribers"].as_u64().unwrap_or(0) as usize,
                bytes: s["bytes"].as_u64().unwrap_or(0),
            })
            .collect()
    }

    fn count(&self) -> usize {
        StreamManager::count(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_and_broadcast() {
        let mgr = StreamManager::new(2);
        let stream = mgr.get_or_create("live", "test");
        let (cache, mut rx) = stream.subscribe();
        assert!(cache.is_empty(), "cache={cache:?}");
        stream.push(Arc::new(FlvTag::new(9, 0, vec![1])));
        stream.push(Arc::new(FlvTag::new(9, 1, vec![2])));
        stream.push(Arc::new(FlvTag::new(9, 2, vec![3])));
        assert_eq!(stream.json()["cached_tags"], 2);
        let got = rx.try_recv().unwrap();
        assert_eq!(got.timestamp, 0);
        stream.leave();
        assert_eq!(stream.json()["subscribers"], 0);
    }

    #[test]
    fn tag_stream_reader() {
        use m7s_sdk::{TagSink, TagStream};
        let mgr = StreamManager::new(10);
        let stream = mgr.get_or_create("live", "ts");
        let mut reader = stream.tag_reader();
        stream.push_tag(9, 42, vec![0x17, 1, 2]);
        let tag = reader.try_next().unwrap();
        assert_eq!(tag.tag_type, 9);
        assert_eq!(tag.timestamp, 42);
        assert_eq!(tag.data, vec![0x17, 1, 2]);
        stream.leave();
    }

    #[test]
    fn stream_api_lists_sessions() {
        use m7s_sdk::TagSink;
        let mgr = StreamManager::new(10);
        let stream = mgr.get_or_create("live", "api");
        stream.push_tag(9, 1, vec![1]);
        let list = <StreamManager as m7s_sdk::StreamApi>::list(&mgr);
        assert_eq!(<StreamManager as m7s_sdk::StreamApi>::count(&mgr), 1);
        assert_eq!(list[0].key, "live/api");
        assert_eq!(list[0].bytes, 12);
        stream.leave();
    }

    #[test]
    fn tag_stream_tap() {
        use m7s_sdk::{TagSink, TagStream};
        let mgr = StreamManager::new(10);
        let stream = mgr.get_or_create("live", "tap");
        let mut rx = stream.tap();
        stream.push_tag(9, 7, vec![1, 2]);
        let tag = rx.try_recv().unwrap();
        assert_eq!(tag.timestamp, 7);
        assert_eq!(tag.data, vec![1, 2]);
        stream.leave();
    }

    #[test]
    fn ring_shares_arc() {
        let mgr = StreamManager::new(10);
        let stream = mgr.get_or_create("live", "ring");
        let mut reader = stream.ring_reader();
        let tag = Arc::new(FlvTag::new(9, 10, vec![7]));
        stream.push(tag.clone());
        let got = reader.try_next().unwrap();
        assert!(Arc::ptr_eq(&tag, &got));
    }

    #[test]
    fn alias_resolves_playback() {
        let mgr = StreamManager::new(10);
        mgr.get_or_create("live", "source");
        assert!(mgr.set_alias("live/source", "live/alias"));
        let resolved = mgr.get("live", "alias").expect("alias");
        assert_eq!(resolved.name, "source");
    }

    #[test]
    fn pause_stops_publish_and_resume_restarts() {
        let mgr = StreamManager::new(10);
        let stream = mgr.get_or_create("live", "paused");
        let (_cache, _rx) = stream.subscribe();
        stream.push(Arc::new(FlvTag::new(9, 1, vec![0x17, 1])));
        stream.pause();
        stream.push(Arc::new(FlvTag::new(9, 2, vec![0x17, 1])));
        assert_eq!(stream.cache_snapshot().len(), 1);
        stream.resume();
        stream.push(Arc::new(FlvTag::new(9, 3, vec![0x17, 1])));
        let cache = stream.cache_snapshot();
        assert_eq!(cache.len(), 1);
        assert_eq!(cache[0].timestamp, 3);
        stream.leave();
    }

    #[test]
    fn tenant_stream_quota_is_enforced() {
        let app = format!("quota{}", std::process::id());
        let token = format!("tok{}", std::process::id());
        assert!(crate::tenant::create(&app, &token, 1, 10));
        let mgr = StreamManager::new(10);
        assert!(mgr.try_get_or_create(&app, "one").is_some());
        assert!(mgr.try_get_or_create(&app, "two").is_none());
        crate::tenant::remove(&app);
    }

    #[test]
    fn timestamp_reset_is_normalized() {
        let mgr = StreamManager::new(10);
        let stream = mgr.get_or_create("live", "test");
        let (_initial, _rx) = stream.subscribe();
        stream.push(Arc::new(FlvTag::new(9, 5000, vec![0x17, 1])));
        stream.push(Arc::new(FlvTag::new(9, 0, vec![0x17, 1])));
        let cache = stream.cache_snapshot();
        assert_eq!(cache.last().unwrap().timestamp, 5040);
        stream.leave();
    }

    #[test]
    fn cache_snapshot_skips_mid_gop_when_no_keyframe() {
        let mgr = StreamManager::new(3);
        let stream = mgr.get_or_create("live", "long-gop");
        stream.push(Arc::new(FlvTag::new(9, 0, vec![0x17, 1, 1, 1])));
        for i in 1..=70 {
            stream.push(Arc::new(FlvTag::new(9, i * 40, vec![0x27, 1, 1, 1])));
        }
        let cache = stream.cache_snapshot();
        assert!(cache.iter().all(|t| !t.is_video_keyframe()));
        assert!(cache.is_empty(), "cache={cache:?}");
        stream.leave();
    }

    #[test]
    fn idle_streams_are_removed() {
        let mgr = StreamManager::new(10);
        let _stream = mgr.get_or_create("live", "idle");
        assert_eq!(mgr.remove_idle(0), 0);
        assert_eq!(mgr.count(), 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(mgr.remove_idle(1), 1);
        assert_eq!(mgr.count(), 0);
    }

    #[test]
    fn paused_streams_are_not_idle_removed() {
        let mgr = StreamManager::new(10);
        let stream = mgr.get_or_create("live", "paused-idle");
        stream.push(Arc::new(FlvTag::new(9, 0, vec![0x17, 1])));
        stream.pause();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(mgr.remove_idle(1), 0);
        assert_eq!(mgr.count(), 1);
    }

    #[test]
    fn removing_stream_drops_aliases() {
        let mgr = StreamManager::new(10);
        mgr.get_or_create("live", "source-alias");
        assert!(mgr.set_alias("live/source-alias", "live/dest-alias"));
        assert!(mgr.get("live", "dest-alias").is_some());
        assert!(mgr.remove("live", "source-alias"));
        assert!(mgr.get("live", "dest-alias").is_none());
    }

    #[test]
    fn tag_reader_all_prepends_config_after_ring_eviction() {
        let mgr = StreamManager::new(2);
        let stream = mgr.get_or_create("live", "cfg-evict");
        let cfg = Arc::new(FlvTag::new(
            9,
            0,
            vec![
                0x17, 0, 0, 0, 0, 1, 0x42, 0, 0x1e, 0xff, 0xe1, 0, 4, 0x67, 0x42, 0, 0x1e, 1, 0, 4,
                0x68, 0xce, 6, 0xe2,
            ],
        ));
        stream.push(cfg);
        // More frames than the ring keeps, so the original config tag is
        // evicted from the ring while `configs` still retains it.
        for i in 1..=8 {
            stream.push(Arc::new(FlvTag::new(
                9,
                i * 40,
                vec![0x27, 1, 0, 0, 0, 0, 0, 0, 4, 0x41, 1, 2, 3],
            )));
        }
        let mut reader = stream.tag_reader_all();
        let first = reader.try_next().expect("reader must yield config first");
        assert_eq!(first.tag_type, 9);
        assert_eq!(first.data[1], 0, "first tag must be the AVC config");
        let mut duplicate_configs = 0;
        while let Some(tag) = reader.try_next() {
            if tag.tag_type == 9 && tag.data.len() > 1 && tag.data[1] == 0 {
                duplicate_configs += 1;
            }
        }
        assert_eq!(
            duplicate_configs, 0,
            "ring copies of config must be dropped"
        );
    }
}

#[cfg(test)]
mod json_number_tests {
    use super::Stream;

    #[test]
    fn push_u64_matches_decimal_display() {
        for v in [
            0u64,
            1,
            9,
            10,
            99,
            100,
            999,
            1000,
            65535,
            65536,
            84_210,
            12_345_678_901,
            u64::MAX - 1,
            u64::MAX,
        ] {
            let mut out = Vec::new();
            Stream::push_u64(&mut out, v);
            assert_eq!(String::from_utf8(out).unwrap(), v.to_string(), "v={v}");
        }
    }
}

#[cfg(test)]
mod latency_tests {
    use super::{LATENCY_CAPACITY, LatencySamples};

    fn sorted_p99(s: &LatencySamples) -> u64 {
        let Some(slots) = s.slots.get() else {
            return 0;
        };
        let mut sorted: Vec<u32> = (0..s.len())
            .map(|i| slots[i].load(std::sync::atomic::Ordering::Relaxed))
            .filter(|v| *v > 0)
            .collect();
        if sorted.is_empty() {
            return 0;
        }
        sorted.sort_unstable();
        let idx = (sorted.len() * 99 / 100).min(sorted.len() - 1);
        sorted[idx] as u64
    }

    #[test]
    fn select_p99_matches_full_sort_reference() {
        for n in [0usize, 1, 2, 5, 64, 100, 257, 1000, 4096, 5000] {
            let s = LatencySamples::new();
            for i in 0..n {
                // Mix duplicates, zeros (filtered) and varied positive values.
                let v = if i % 17 == 0 {
                    0
                } else if i % 5 == 0 {
                    777
                } else {
                    ((i * 7919) % 100_000) as u32 + 1
                };
                s.record(v);
            }
            assert_eq!(s.len(), n.min(LATENCY_CAPACITY), "n={n}");
            assert_eq!(s.p99(), sorted_p99(&s), "n={n}");
        }
    }
}
