# Changelog

All notable changes to m7s-rs. Versions follow semantic versioning.

## [1.38.0] - 2026-12-30

### A/B-driven `/api/streams` response buffer reuse pool (Windows physical-machine A/B passed; v1.37 rejected/reverted)
- `StreamManager::streams_json_into(brief, &mut Vec<u8>)`: same byte output as `streams_json`, clears and writes
  into a caller buffer (no realloc when retained capacity is sufficient); `streams_json` kept as a fresh-Vec wrapper.
- `src/http.rs` `/api/streams`: global response buffer pool (`STREAMS_JSON_BUFFERS: OnceLock<Mutex<Vec<Vec<u8>>>>`,
  max 4 buffers of capacity <=4 MB): take -> `streams_json_into` -> `respond_bytes` -> return (also on error).
  Removes the per-request ~2 MB (full) / ~1.2 MB (brief) Vec allocation/free; contents are never cached.
- Tests: `tests/stream_json_fast.rs` extended with dirty 3 MB reused-buffer full/brief byte-equality + capacity
  assertions (test function count unchanged 399 passed). New `examples/stream_json_reuse_bench.rs`.
- v1.37 atomic codec cache candidate was rejected (real HTTP full slower on both Kiri and Windows-native retests),
  reverted, no tag/release (see docs/AB_1_37_0_2026-12-30_REJECTED.md); this release is v1.38.0.
- Windows physical-machine A/B (no WSL/Kiri): Intel i5-4210M 2C/4T, 12 GB RAM, Rust 1.94.1 MSVC; baseline v1.36
  release 16m33s, candidate incremental 9m32s; 8,000 RTMP streams, no viewers, A-B-B-A x2, `tools/api_ab_windows.ps1`.
  Reuse microbench (8K, 5-round best): full fresh 5.31 -> reuse 4.97 ms (-6.4%); brief 2.98 -> 2.77 ms (-7.3%);
  bytes identical (2,048,031 / 1,304,044).
  Real HTTP run1 (`-Iters 12`, 24 samples/group): `/api/streams` median 16.6 -> **13.0 ms (-21.7%)**, p95 27.3 ->
  36.8; brief 10.5 -> 12.6 ms (+20%, attributed to noise, checked by run2); summary 2.3 -> 2.8 ms (noise); run
  full medians A1 18.1/A2 15.0 vs B1 13.7/B2 12.5; streams 7984/7980/7983/7982, errors 0.
  Real HTTP run2 (`-Iters 40`, 80 samples/group): full 16.7 -> **13.5 ms (-19.2%)** (min 6.8->7.2, p95 34.2->27.5);
  brief 12.7 -> **11.0 ms (-13.4%)** (min 6.6->4.9, p95 28.9->27.9); summary 2.7 -> 2.7 ms (0%); run full medians
  A1 17.9/A2 16.3 vs B1 15.3/B2 12.9; brief A1 13.4/A2 11.3 vs B1 11.3/B2 10.0; streams 7978/7971/7989/7971,
  errors 0, RSS ~707-722 MB.
- Verdict: both full runs clearly improved, larger-sample brief improved, summary unchanged -> keep and release
  v1.38.0. Docs: AB_1_38_0_2026-12-30.md, RELEASE_NOTES_1_38_0.md, DELIVERY_1_38_0.md; README/CHANGELOG/docs index.

## [1.36.0] - 2026-12-30

### A/B-driven fast RFC3339 byte writer for `/api/streams` `started` field (kept and released after A/B passed)
- `time::write_rfc3339(ms, &mut Vec<u8>)` now appends the quoted RFC3339 string directly: manual decimal for a
  positive 4-digit year (zero padded, longer years unchanged), `push_two` for month/day/hour/minute/second,
  literal `-`, `T`, `:`, `Z`, `"` separators; negative years fall back to `write!(out, "{y:04}")` for exact
  format. Date arithmetic (`secs/days/sod/civil`) and `rfc3339(ms) -> String` are unchanged. This removes
  one `std::fmt` timestamp formatting per stream (8,000 per 8K full response).
- Test `time::tests::write_rfc3339_matches_string_formatter` extended with negative-year/Python-epoch boundaries
  `-62_167_219_200_000`, `-62_167_219_200_001`, `-100_000_000_000_000`, 2100-01-01, 2024-02-29 leap day and a
  `-5000..5000` step-997 scan, each compared byte-for-byte with `serde_json::to_string(&rfc3339(ms))`;
  `tests/stream_json_fast.rs` 2 full/brief byte-identical tests still pass -> full suite **399 passed** (same count).
- Kiri WSL was reset (Alpine 3.24, 4 vCPU, 3.9 GB, no toolchain); reinstalled `rust cargo build-base bash curl`
  (Rust 1.96.1), rebuilt v1.35.0 baseline binary/examples/load generators from source: baseline
  `/root/m7s-ab/v1.35-m7s-rs` SHA256 84dd45159ca758d5e2ccca7c958d1748f94ccf03e058287e9ea11116bb45bf9d,
  `v1.35-stream_json_bench` SHA256 54dc5197b453a2767fb9c7f6100535a2934789d8e58f2cfc109816cb85621eaf.
- Micro A/B v1.35 vs v1.36 (8K synthetic, A-B-B-A, 5-round best, medians): new full 8.58 -> **6.72 ms
  (-21.7%)**; new brief 3.44 -> 3.40 ms (-1.2%, brief path unchanged/noise); byte sizes identical
  (2,048,031 / 1,304,044).
- Real HTTP A/B (8,000 RTMP streams, no viewers, 4 runs A-B-B-A x 12 samples = 24/group): `/api/streams`
  median 22.9 -> **17.1 ms (-25.3%)** (min 17.5->12.9, p95 42.1->21.0; candidate runs 17.2/17.0 vs baseline
  21.7/24.4); `?brief=1` (unchanged path) 15.3 -> 13.3 ms (-13.1% observation, B2 one 97.9 ms outlier);
  `/api/summary` (unchanged) 1.8 -> 1.5 ms (noise). All runs streams=8000, server_log_errors=0; body sizes
  full 1,886,431 B (baseline had 1,886,190 B on some samples from live value changes), brief 1,150,444 B,
  summary 124 B. Server CPU ticks delta medians A 62.5 vs B 51.5 (~-17.6%, whole-run auxiliary evidence).
- Verdict: full path exceeds previous version, brief unchanged/no stable regression -> keep and release
  v1.36.0; revert condition not triggered. Docs: AB_1_36_0_2026-12-30.md, RELEASE_NOTES_1_36_0.md,
  DELIVERY_1_36_0.md; README/CHANGELOG/docs index.

## [1.35.0] - 2026-12-21

### A/B-driven BTreeMap ordered stream table + p99 O(n) selection (kept and released after A/B passed)
- `StreamManager::streams`: `RwLock<HashMap<String, Arc<Stream>>>` -> `RwLock<BTreeMap<String, Arc<Stream>>>`
  so `values()` is already in key order; `streams_json()`, `list()`, `brief_list()` no longer run
  `sort_unstable_by(key)` on ~8K streams (≈100K string comparisons per poll). Lookup/insert become O(log n)
  (~13 comparisons at 8K); 8K create/push/API runs showed no regression.
- `LatencySamples::p99()`: replaces per-stream `Vec` allocation + `sort_unstable` with a thread-local
  `RefCell<Vec<u32>>` scratch buffer + `select_nth_unstable(idx)` (O(n) average); zero filtering, `len`,
  `idx = (len*99/100).min(len-1)` unchanged; identical values; `record()` unchanged.
- New `examples/p99_bench.rs` (old alloc+sort vs new scratch+select, 8K streams x sample counts 2/64/256/1024/4096):
  old->new 0.41->0.14 ms (-65.8%), 10.51->1.69 (-84.0%), 35.20->8.99 (-74.5%), 147.93->35.86 (-75.8%),
  621.17->138.65 ms (-77.7%); asserts equal results.
- New `stream::latency_tests::select_p99_matches_full_sort_reference` (n=0/1/2/5/64/100/257/1000/4096/5000 with
  zeros/duplicates) -> full suite **399 passed**.
- Micro A/B v1.34 vs v1.35 (8K synthetic, A-B-B-A, 5-round best, medians): new full 13.64 -> **8.75 ms
  (-35.8%)**; brief 6.75 -> **3.57 ms (-47.1%)**; byte sizes identical (2,048,031 / 1,304,044).
- Real HTTP A/B (8,000 RTMP streams, no viewers, 4 runs A-B-B-A x 12 samples = 24/group; baseline
  `/root/m7s-ab/v1.34-m7s-rs` sha256 263cebcc..., bench sha256 015a5308...): `/api/streams` median 36.8 ->
  **30.7 ms (-16.6%)** (min 29.6->20.0, p95 68.5->51.5); `?brief=1` 28.5 -> **15.4 ms (-46.0%)** (min
  18.4->8.8, p95 46.7->37.6); `/api/summary` 2.6 -> 1.7 ms (BTreeMap stats iteration observation, includes curl).
  Every run streams=8000, server_log_errors=0; sizes full 1,886,431 B (B1 first sample 1,886,188 while
  streams still settling), brief 1,150,444 B, summary 124 B; JSON fields/order/values unchanged.
- Verdict: exceeded previous version on p99 algorithm, microbenchmark and real HTTP (no stable regression) ->
  keep and release v1.35.0. Docs: AB_1_35_0_2026-12-21.md, RELEASE_NOTES_1_35_0.md, DELIVERY_1_35_0.md;
  README/CHANGELOG/docs index.

## [1.34.0] - 2026-12-21

### A/B-driven `/api/streams` fast JSON append (kept and released after A/B passed)
- `Stream::push_json_str`: fast path writes `"` + raw UTF-8 + `"` for strings without quotes/backslashes/control
  bytes (identical to serde_json default formatter); falls back to `serde_json::to_writer` otherwise.
- `Stream::push_u64`: manual decimal append (identical to Display) replaces `write!` for the 7 integer fields
  per full stream object (~56K fmt calls per 8K response).
- Tests: new `stream::json_number_tests::push_u64_matches_decimal_display`; `stream_json_fast` extended with
  newline/backslash/control-char names and a 70,001-byte tag (multi-digit bytes) -> full suite **398 passed**.
- New A/B tools: `tools/api_ab_micro_kiri.sh` (in-process example A-B-B-A) and `tools/api_ab_kiri.sh`
  (real HTTP 8K-stream A-B-B-A, 12 requests/endpoint/run). Baseline binaries preserved in Kiri `/root/m7s-ab/`
  (v1.33-m7s-rs SHA256 e884dd3b..., v1.33-stream_json_bench SHA256 41a8bbe9...).
- Micro A/B (8K synthetic streams, 2 runs each, A-B-B-A, 5-round best, median): baseline v1.33 new full
  20.46 ms -> candidate v1.34 **15.83 ms (-22.6%)**; brief 9.75 -> **7.92 ms (-18.7%)**; byte sizes identical
  (2,048,031 / 1,304,044).
- Real HTTP A/B (8,000 RTMP streams, no viewers, 4 runs A-B-B-A x 12 samples = 24/group): `/api/streams` median
  36.5 -> **35.9 ms (-1.6%)** (min 30.8 -> 23.5, p95 66.0 -> 64.6); `?brief=1` 31.5 -> **28.6 ms (-9.2%)**
  (min 19.2 -> 16.1, p95 54.3 -> 44.0; both candidate runs' medians 28.6/26.2 below both baseline runs 31.1/32.0);
  `/api/summary` (unchanged) 3.2 vs 3.1 ms (noise); all runs streams=8000, server_log_errors=0, response sizes
  identical per endpoint (full 1,886,431 B, brief 1,150,444 B, summary 124 B).
- Verdict: candidate >= baseline on both microbenchmark and real HTTP (no stable regression) -> keep and
  release v1.34.0; revert condition not triggered. Docs: AB_1_34_0_2026-12-21.md, RELEASE_NOTES_1_34_0.md,
  DELIVERY_1_34_0.md; README/CHANGELOG/docs index.

## [1.33.0] - 2026-12-19

### `/api/streams` serialization follow-up: no rfc3339 String, exact prealloc, shorter read lock
- `time::write_rfc3339(ms, &mut Vec<u8>)` writes the quoted RFC3339 JSON string directly into the response
  buffer; `write_json_to` uses it for `started` (saves 8K String allocations per full response). Original
  `rfc3339(ms) -> String` kept; new unit test covers 0/1/1700000000123/-1/-86400000/253402300799000.
- `StreamManager::streams_json`: preallocates 260 B/stream full, 165 B/stream brief (8K: 2.08 MB / 1.32 MB,
  matching measured 237-256 / 145-163 B) so the buffer no longer reallocates/copies once; snapshots
  `values().cloned()` (Vec<Arc<Stream>>) under the read lock and releases it before sorting/serializing
  (v1.32 held the read lock for the whole ~20 ms serialization, blocking stream create/remove write lock).
  `list()/brief_list()` likewise clone Arc refs under the lock and build Values after release.
- Output bytes unchanged: `tests/stream_json_fast.rs` 2 tests still byte-identical full/brief vs old `json!`;
  full suite **397 passed** (v1.32 396 + 1 time test); Node 55 assertions; fmt/clippy; gate READY.
- Microbenchmark (`examples/stream_json_bench`, 8K synthetic, 5-round best): old full 117.50 ms -> new
  full 13.64 ms (-88.4%, 8.6x); old brief 51.83 ms -> new brief 7.54 ms (-85.4%, 6.9x); identical bytes
  2,048,031 / 1,304,044. vs v1.32 new: full 20.10 -> 13.64 ms (-32.1%), brief 8.91 -> 7.54 ms (-15.4%).
- Real 8K streams + 8K viewers (EXTREME_GROUPS=80 EXTREME_API_BENCH=1, two runs): all 80 groups 100/100,
  0 failed/read errors, server_log_errors 0. Run1 (load 9.93): peak RSS 689,776 KB, CPU 2,206 ticks, api_s
  0.150 s, `/api/streams` 58.73/100.73/206.10 ms, brief 35.79/58.59/62.96 ms, summary 9.35/9.52/1.88 ms.
  Run2 (load 15.34): peak RSS 668,940 KB, CPU 2,087 ticks, api_s 0.133 s, `/api/streams` 48.71/46.41/53.12 ms,
  brief 52.17/49.90/36.00 ms, summary 11.64/12.86/3.91 ms. End-to-end HTTP timing fluctuates with machine
  load; no stable endpoint speedup or regression is claimed (v1.32's 82.6/34.8 ms kept as its own run).
- Docs: OPTIMIZATION_1_33_0_2026-12-19.md, RELEASE_NOTES_1_33_0.md, DELIVERY_1_33_0.md; README/CHANGELOG/docs index.

## [1.32.0] - 2026-12-19

### `/api/streams` direct byte serialization (4.8x full / 9.7x brief at 8K streams; byte-identical JSON)
- `Stream::codec_names()`: single configs read lock -> (&'static str, &'static str); `video_codec()/audio_codec()`
  keep their String-returning signatures; `json()/brief_json()` reuse it and borrow `self.key.as_str()`.
- `Stream::write_json_to(out, brief)`: writes each stream object directly to bytes (field order matches
  serde_json's alphabetical BTreeMap order; strings escaped via serde_json::to_writer, numbers via write!);
  avoids per-stream Value/BTreeMap, key clone, codec String allocations and repeated atomic loads.
- `StreamManager::streams_json(brief)`: one read lock, sort `Vec<&Arc<Stream>>` by key, preallocate and emit
  `{"code":0,"data":{"streams":[...]}}` (or `{"code":0,"data":{"brief":true,"streams":[...]}}`).
- `src/http.rs` `/api/streams`: responds with `respond_bytes(200, "application/json", &bytes)` directly (same
  status/headers/Connection close as before). `list()/brief_list()` also sort stream references by key before
  building Values (same order for MCP/legacy consumers).
- New `tests/stream_json_fast.rs` (2): empty + multi-stream (unicode/quotes/`<&>`, codecs, keyframes, latency)
  full and brief bodies are **byte-identical** to the old `json!` serialization; full suite **396 passed**.
- New `examples/stream_json_bench.rs` (8K synthetic, 5-round best): old full 121.20 ms -> new 20.10 ms (-83.4%);
  old brief 56.09 ms -> new 8.91 ms (-84.1%); identical byte sizes 2,048,031 / 1,304,044.
- Real 8K streams + 8K viewers (`EXTREME_GROUPS=80 EXTREME_API_BENCH=1`, default features): all 80 groups
  100/100, 0 failed/read errors, server_log_errors 0; peak RSS 664,668 KB (was 688,208, -3.4%), CPU 2,021 ticks
  (was 2,252, -10.3%), fd 8,020, api_s 0.130 s (was 0.638 s); `/api/streams` 82.59/61.58/122.39 ms (median 82.6,
  v1.23 398.5 ms -> 4.8x), `?brief=1` 33.23/34.82/35.21 ms (median 34.8, v1.23 336.6 ms -> 9.7x),
  `/api/summary` 2.62/11.00/4.49 ms; body sizes 1,894,431 / 1,158,444 (extra IDR fields since v1.24).
- Docs: OPTIMIZATION_1_32_0_2026-12-19.md, RELEASE_NOTES_1_32_0.md, DELIVERY_1_32_0.md; README/CHANGELOG/docs index.

## [1.31.0] - 2026-12-19

### Opt-in WHIP VP8->H264 transcoding (`M7S_WHIP_VP8=1`)
- `M7S_WHIP_VP8=1|vp8|true`: WHIP MediaEngine registers VP8(96, 90000) only (+ Opus/PCMU/PCMA audio); default stays
  H.264-only direct ingest.
- New `whip.rs::ingest_vp8_video`: Vp8Packet depacketize / RTP-marker frame assembly, wait first keyframe, parse
  14-bit VP8 keyframe dimensions (`vp8_frame_dims`), write IVF (DKIF/VP80, rate=1000 scale=1, ms timestamps from
  RTP ts/90) to `ffmpeg -f ivf -i pipe:0 -an -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p
  -g 25 -keyint_min 25 -sc_threshold 0 -bf 0 -b:v 800k -maxrate 1200k -bufsize 2400k
  -flvflags no_duration_filesize -f flv pipe:1`; parse FLV tags from stdout and `push_tag(9, ts, data)`; stderr drained;
  logs `WHIP VP8->H264 start/first keyframe/frames/end`.
- 2 unit tests `whip::vp8_tests` (keyframe dimension masks; inter/invalid/short -> None) -> full suite **394 passed**.
- E2E Chrome (`M7S_WHIP_VP8=1`, page `H264=0`): answer video only PT96 -> stream
  `{"video":"h264","audio":"aac","bytes":436216,"idr":4}`; FLV decode H264 (Constrained Baseline) 640x480 20 fps +
  AAC-LC 48000 Hz stereo; server `first keyframe 640x480 bytes=2326`.
- E2E Firefox 160 without OpenH264 (`OPENH264_ZIP=/nonexistent M7S_WHIP_VP8=1 FF_WHIP_VIDEO=1`): answer video
  PT120 (VP8) -> stream `{"video":"h264","audio":"aac","bytes":20522}`; FLV H264 320x240 30.30 fps + AAC-LC 48k;
  ffmpeg null decode 185 video frames / 6.23 s; occasional non-fatal `Discarding interframe without a prior keyframe!`
  warnings from VP8 decoder (documented).
- Default H264 path, v1.30 Firefox OpenH264, v1.29 capacity results unchanged (VP8 is opt-in; one ffmpeg/libx264
  process per VP8 publisher). Docs: OPTIMIZATION_1_31_0_2026-12-19.md, RELEASE_NOTES_1_31_0.md, DELIVERY_1_31_0.md;
  README/CHANGELOG/docs index/WEBRTC.

## [1.30.0] - 2026-12-19

### Firefox 160 full A/V E2E via Cisco OpenH264 GMP plugin (tools/docs; no server code change)
- Installed Alpine `openh264` (system libopenh264 2.6.0) and the Cisco OpenH264 GMP plugin 2.6.0 downloaded
  from `https://ciscobinary.openh264.org/openh264-linux64-652bdb7719f30b52b08e506645a7322ff1b2cc6f.zip`
  into Firefox profile `gmp-gmpopenh264/2.6.0/{gmpopenh264.info,libgmpopenh264.so}` with prefs
  `media.gmp-gmpopenh264.{enabled,version,lastUpdate}`, `media.ffmpeg.allow-openh264`,
  `media.peerconnection.video.h264_enabled`; Firefox offer then includes H264 PTs (126/105/97/98…).
- `tools/firefox_e2e_kiri.sh`: `OPENH264_ZIP` (default `/tmp/openh264plugin.zip`) present → defaults to full
  A/V (`WHEP_STREAM=e2e`, `FF_WHIP_VIDEO=1`); absent → falls back to audio-only (v1.28 behaviour).
- Firefox WHEP H264+AAC (`live/e2e`): status 201, connected, inbound 198,455 B / 435 packets / ms 3239;
  per-kind inbound: video {bytes 192,963, packets 385, framesDecoded 64, 320x240}, audio {bytes 5,492,
  packets 50}; answer m=video H264 126/105 sendonly + audio sendonly.
- Firefox WHIP full A/V: status 201, tracks audio+video, answer `m=audio ... 109 0 8 | m=video ... 126 105`,
  connected; stream `browser-opus {"video":"h264","audio":"aac","bytes":65921}`; FLV decodes H264
  (Constrained Baseline) 320x240 30 fps + AAC-LC 48000 Hz stereo.
- Tests **392 passed** (unchanged), Node 55 assertions, fmt/clippy, gate READY. Docs:
  OPTIMIZATION_1_30_0_2026-12-19.md, RELEASE_NOTES_1_30_0.md, DELIVERY_1_30_0.md; README/CHANGELOG/docs index/WEBRTC.
- Still out of scope: physical cameras/mics (fake devices), VP8/VP9/AV1-only WHIP video ingest, 100K multi-host.

## [1.29.0] - 2026-12-19

### Full-scenario benchmark retest and threshold update (no data-plane code changes)
- Environment: Kiri WSL2 4 vCPU / **10.9 GB RAM** (v1.22 report: 3.9 GB), default allocator, v1.28.0 default
  binary; tuned `somaxconn=65535, tcp_max_syn_backlog=65535, tcp_tw_reuse=1, ip_local_port_range=15000-65000`
  (60K widened to 1024-65535); restored 4096/256/2/32768-60999 afterwards.
- 30K viewers: 30000/30000, 0 errors, peak 433.7 MB, max connect 12.68 s, CPU 4,270 ticks, API 2.79 ms.
- 50K viewers: **50000/50000**, 0 errors, peak 640.5 MB, max connect 49.02 s, CPU 5,598 ticks, API 1.85 ms.
- 60K viewers with default ports (15000-65000): 53,886/60,000 (failed 6,114; 120 s run still 53,205) — client
  ephemeral-port ceiling, server 0 errors/read_errors. With `ip_local_port_range=1024-65535`: **60000/60000**,
  failed 0/read_errors 0, bytes 536,295,360, max connect 71.89 s, peak 580.9 MB, CPU 5,919 ticks, API 2.75 ms.
- 8K streams + 8K viewers: all 80 groups 100/100, 0 errors, peak 672 MB, fd 8,020; 24K high-bitrate fanout:
  24000/24000, 0 errors, 20.69 GB delivered, peak 689.8 MB, max connect 3.44 s.
- Evaluation: no data-plane regression/optimization needed; 50K safe; 60K achievable with client port range +
  tw_reuse + >=90 s window; 100K needs >=2 hosts; high-bitrate <=12-16K per host; keep default allocator.
- Tests **392 passed** (unchanged), Node 55 assertions, fmt/clippy, gate READY. Docs:
  THRESHOLD_1_29_0_2026-12-19.md, RELEASE_NOTES_1_29_0.md, DELIVERY_1_29_0.md; README/CHANGELOG/docs index updated.

## [1.28.0] - 2026-12-19

### Multi-browser E2E (Firefox 160 headless) + audio-only WHEP fix
- Installed Alpine `firefox-160.0-r0` (musl) and built `tools/firefox_e2e_kiri.sh`: root `XDG_RUNTIME_DIR`,
  fake media profile prefs, `media.peerconnection.ice.obfuscate_host_addresses=false` (real host candidates,
  no mDNS), `tools/result_sink.mjs` result POST, and same-origin proxy in `serve_tools.mjs` for Firefox CORS.
- Fixed audio-only WHEP: `has_video = offer.contains("m=video")` was true for Firefox even when pulling an
  audio-only stream (Firefox offers video VP8/VP9/AV1 without H264); WHEP still called
  `pc.add_track(video_track)` (H264) → Pion `ErrUnsupportedCodec` ("unable to start track, codec is not
  supported by remote") → WHEP 502. `whep.rs` now computes `stream_has_video = cache.iter().any(tag_type==9)`,
  adds the video track only when the stream has video, and answers the video transceiver inactive otherwise.
- Firefox WHEP (audio-only `live/ffaudio`): status 201, events fetch-done 271ms / ice connected 297ms,
  state connected, inbound_bytes 16065 / inbound_packets 150 / ms 2826.
  Firefox WHIP audio-only (`browser_opus_whip.html?video=0`): status 201, answer `m=audio ... 109 0 8`,
  connected; stream `video:"" audio:aac bytes:17720`; FLV decodes AAC-LC 48000 Hz stereo;
  server `WHIP Opus->AAC start ... mime=audio/opus`.
- Chrome regression: `adapter_browser_e2e_kiri.sh` prewarm 296 / play 154 / subscribe 155 ms, `errors: []`,
  RAW_WHEP ms 15, Zego/Agora 320x240 OK. Tests 392 passed (no new unit tests), Node 55 assertions, gate READY.
- Limits: Firefox Linux lacks H264 encode/decode (no OpenH264) so H264 video WHEP/WHIP in Firefox is not
  covered; physical cameras/mics still fake devices; VP8-only WHIP video ingest still unsupported.
  Docs: OPTIMIZATION_1_28_0_2026-12-19.md, RELEASE_NOTES_1_28_0.md, DELIVERY_1_28_0.md; README/CHANGELOG/docs index.

## [1.27.0] - 2026-12-19

### WHIP server-side codec restriction: direct SDP negotiates H.264 automatically
- `whip.rs::register_whip_codecs`: WHIP MediaEngine now registers only ingest-capable codecs — H.264
  (42001f/42e01f/640032, packetization-mode=1; other H264 profiles match by mime fallback and answers keep
  the offer's PT/fmtp) plus Opus(111)/PCMU(0)/PCMA(8); no VP8/VP9/AV1/G.722. `M7S_WHIP_ALL_CODECS=1`
  restores Pion defaults for legacy/debug.
- Result: standard browser `createOffer()` (VP8-first offer) now gets an H.264-only answer and publishes
  H.264 video without client `setCodecPreferences`; adapter preference is kept (harmless).
  Measured direct SDP (`H264=0`): answer video `102 108`, audio `111 0 8`;
  `browser-opus {"video":"h264","audio":"aac","bytes":172853,"idr":5}`; FLV decode H264 640x480 +
  AAC-LC 48000 Hz stereo. PCMU + filter: bytes=186462, same decode.
- Regression: ffmpeg WHIP H264+Opus → `video=h264 audio=aac idr_count=24`, FLV H264 320x240 + AAC-LC 48k;
  tcpdump/IDR pass; adapter E2E prewarm 221/play 183/subscribe 165 ms, `errors: []`, RAW_WHEP ms 19;
  whip_first_probe WHIP-first total 1156 ms, WHEP-after total 155 ms; tests **392 passed** (unchanged),
  Node 55 assertions; gate READY.
- Firefox multi-browser attempt: downloaded Firefox 162 Linux tarball (IPv4) and installed gcompat, but
  the glibc build fails under Alpine musl+gcompat (`__fprintf_chk` relocation error); `apk add firefox`
  failed on APKINDEX TLS/IO. Still only Chromium headless + fake device tested. Docs:
  OPTIMIZATION_1_27_0_2026-12-19.md, RELEASE_NOTES_1_27_0.md, DELIVERY_1_27_0.md; README/CHANGELOG/docs index.

## [1.26.0] - 2026-12-19

### WHIP PCMU/PCMA→AAC + capacity regression
- **G.711 → AAC**: new `crates/m7s-plugin-webrtc/src/g711.rs` decodes μ-law/A-law to s16le PCM;
  `whip.rs` routes `audio/pcmu` / `audio/pcma` (by mime or payload type 0/8; PCMU's TrackRemote mime was
  observed empty so payload-type fallback and first-RTP-packet detection are supported) into ffmpeg raw PCM
  → AAC 48 kHz stereo → ADTS→FLV AAC (ASC 0x11 0x90). 3 unit tests (known values/symmetry/payload).
- **E2E** (Chromium fake mic/camera, default v1.26 binary): PCMU `video=h264 audio=aac bytes=177279 idr=5`,
  PCMA `video=h264 audio=aac bytes=164419 idr=4`; FLV ffmpeg decode `H.264 640x480 + AAC-LC 48000 Hz stereo`;
  Opus regression `video=h264 audio=aac bytes=168419 idr=5`.
- **Benchmarks re-run with v1.26 default binary** (Kiri 4 vCPU/3.9 GB): 30K viewers `30000/30000`, 0 errors,
  peak 444,084 KB, CPU 4,270 ticks, API 2.786 ms; 8K streams + 8K viewers all 80 groups 100/100, 0 errors,
  peak 688,208 KB, fd 8020; 24K high-bitrate fanout `24000/24000`, 0 errors, 20.69 GB delivered, peak
  706,368 KB. WebRTC/adapter regression: WHEP 169 ms / WHIP 398 ms (fresh-browser probe), adapter E2E
  prewarm 171/play 162/subscribe 168 ms, `errors: []`; feature_1_24 regression passes (known ICE WARNs only).
- Tests: 392 passed (389+3), Node 55 assertions; docs OPTIMIZATION_1_26_0_2026-12-19.md,
  RELEASE_NOTES_1_26_0.md, DELIVERY_1_26_0.md; README/CHANGELOG/docs index updated.
- Out of scope: physical camera/multi-browser (Firefox install failed on Alpine mirror TLS; only Chromium
  headless fake device), direct-SDP VP8 WHIP video, 50K/60K/100K multi-host capacity limits.

## [1.25.0] - 2026-12-19

### WHEP 15 s root-cause fix + browser WHIP H.264/Opus→AAC end-to-end
- **WHEP ~15 s delay fixed**: the HTTP handler returned/flushed 201 but kept the response socket open while
  waiting up to 20 s for ICE Connected before spawning media feeds; the `/webrtc/whep` reverse proxy
  forwards `Connection: close` responses only at EOF, so the browser received the answer ~15 s late and
  could not start its own ICE checks (15 s fallback). Moved the post-connect wait + `audio_feed` + video
  feed into `tokio::spawn`; handler now returns immediately. Measured: fresh WHEP 17,668 → 2,659 ms
  (fetch-done 15,153 → 146 ms); WHIP-first→WHEP 15,129 → 152 ms; adapter E2E prewarm/play/subscribe
  15,241/15,155/15,157 → 165/155/142 ms; RAW_WHEP 9 ms; `errors: []`.
- **Browser WHIP A/V**: fixed codec preference to use `RTCRtpSender.getCapabilities("video")` (not the
  nonexistent `RTCPeerConnection.getCapabilities`) in `whipPublish` and the test page; Chromium fake camera
  now negotiates H.264 and server WHIP ingest pushes video while Opus audio is converted to AAC.
- **HTTP-FLV hub config preservation**: when a video config tag arrives, rebuild `config_batch` from
  `Stream::config_snapshot()` instead of keeping only the video config, preserving the AAC
  AudioSpecificConfig for late joiners and mid-stream config refreshes. New tests `tests/config_snapshot.rs`
  (2) → full suite **389 passed**.
- Measured browser A/V FLV (`browser_opus_whip_kiri.sh`): `video=h264 audio=aac bytes=162674 idr=4`;
  ffmpeg decode `Video: h264 640x480 20 fps` + `Audio: aac (LC), 48000 Hz, stereo`.
- Docs: OPTIMIZATION_1_25_0_2026-12-19.md, RELEASE_NOTES_1_25_0.md, DELIVERY_1_25_0.md; README/ADAPTERS/
  WEBRTC/FAQ/docs index updated. Still out of scope: physical camera/multi-browser E2E, direct-SDP VP8 WHIP
  video, PCMU/PCMA→AAC, multi-host 100K capacity.

## [1.24.0] - 2026-12-18

### Implemented previously-listed gaps: tcpdump, IDR index, Opus→AAC, error codes/Web Audio, jemalloc
- tcpdump: /debug/api/tcpdump is no longer a hard-coded 501. New src/tcpdump.rs runs host tcpdump
  (no shell, M7S_TCPDUMP override, bounded packets 1..5000/duration 1..30 s/snaplen/filter) behind admin
  auth; returns pcap binary (X-Pcap-Packets) or base64 JSON; missing binary → 501 + hint, permission → 403.
  Measured with tcpdump 4.99.6: JSON 8 packets/1071 B (pcap magic d4c3b2a1); binary 200 / 4 packets / 482 B.
- Independent IDR index: Stream.idr_index (≤64 (ts,bytes) entries, keyframes only), idr_count,
  last_idr_ts, idr_list(), latest_idr_ts(); exposed as idr_count/last_idr_ms in stream JSON and
  idr_count in brief; cache_snapshot() prefers the IDR index. Measured RTMP H264: idr_count=5,
  last_idr_ms=3960.
- Automatic Opus→AAC for WHIP: on_track now splits audio/video; Opus RTP → minimal Ogg Opus muxer →
  ffmpeg AAC (-f ogg pipe, stderr drained, nobuffer/probesize) → ADTS parser (correct FLV ASC:
  AAC-LC 48k stereo = 0x11 0x90) → FLV AAC tags. Fixes: ffmpeg_bin uses ffmpeg-static .exe only on
  Windows (WSL was spawning Windows ffmpeg.exe with broken pipes); HTTP-FLV hub seeds config_batch
  from Stream::config_snapshot() so late joiners get AAC ASC. Measured: H264+Opus WHIP → FLV decodes
  Audio: aac (LC), 48000 Hz, stereo + H264 320×240; browser audio-only WHIP → audio_codec=aac.
- Fine-grained adapter error codes: ERROR_CODES 0/1001..1012, classifyHttp/adapterError; Zego error
  event; Agora exception event. Web Audio gain: AgoraTrack.setVolume creates AudioContext→GainNode
  (gain=vol/100), mutes element to avoid double audio, clamps 0..100, close tears down; fallback el.volume.
  Node tests **55 assertions** (was 44).
- Optional jemalloc feature ([features] jemalloc; no new crates/lock change; Linux links system
  libjemalloc via GlobalAlloc; no-op elsewhere). Built with --features jemalloc and ran 30K viewers:
  30,000/30,000, 0 errors, peak RSS 461,412 KB, CPU 3,750 ticks — no improvement vs system/musl
  (421.5 MB / 3,409 ticks), so it stays off by default (documented).
- Tests: new tests/idr_list.rs (2), src/tcpdump.rs (3), ogg_opus.rs (3) → suite **387 passed**;
  Chromium adapter E2E errors: []; docs OPTIMIZATION_1_24_0_2026-12-18.md, RELEASE_NOTES_1_24_0.md,
  DELIVERY_1_24_0.md; README/ADAPTERS/COMPATIBILITY/FAQ/OPERATIONS/docs index updated.

## [1.23.0] - 2026-12-18

### Monitoring API optimization after the 8K-stream threshold
- StreamManager::stats() O(streams) atomic aggregate (no JSON Value per stream); /api/summary now uses it
  instead of list(); subscriber_count() reads atomics directly instead of s.json()["subscribers"].
- Added Stream::brief_json() / StreamManager::brief_list() and GET /api/streams?brief=1
  (rief=true/lite=1/lite=true): 8 compact fields (key/app/name/subscribers/bytes/video_codec/audio_codec/
  cached_tags), sorted by key; default /api/streams response unchanged.
- Tests: new 	ests/stream_brief.rs (3 tests) → suite **379 passed**.
- Bench at 8,000 streams + 8,000 viewers (80 groups all 100/100, 0 errors, RSS peak 655,740 KB, fd 8,020,
  CPU 2,142, load≈10.9): default /api/streams median 398.5 ms / 1,614,431 B; ?brief=1 median
  **336.6 ms (-15.5%)** / **1,038,444 B (-35.7%)**; /api/summary median **20.53 ms (~19× faster)** / 125 B
  (first run 2.39 ms; old path built the full list ~0.4 s class).
- 	ools/extreme_streams_kiri.sh: EXTREME_API_BENCH=1 measures the three endpoints (3 runs each).
- Docs: docs/OPTIMIZATION_1_23_0_2026-12-18.md, RELEASE_NOTES_1_23_0.md, DELIVERY_1_23_0.md;
  THRESHOLD_1_22_0 appendix, README, CHANGELOG, docs index updated.

## [1.22.0] - 2026-12-18

### Full business stress + per-device threshold tests + README rewrite
- Environment rebuilt (Kiri WSL2 Alpine 3.24, 4 vCPU / 3.9 GB; release binary built from current source with
  Alpine Rust 1.96.1; load generator co-located). New report: docs/THRESHOLD_1_22_0_2026-12-18.md.
- HTTP-FLV low-bitrate viewers (100 streams, 60 s connect window): 30K 30000/30000, 421.5 MB, 11.3 s;
  40K 40000/40000, 445.3 MB, 34.4 s; 50K 50000/50000, 350 MB, **57.6 s** (co-located 60 s saturation point);
  60K only 26,222 connected/13,110 headers (278 failed) → threshold ~50K co-located; server CPU only
  13–15%, 0 errors, API 1.35–1.56 ms → bottleneck is same-host load client/connection storm.
- High-bitrate fan-out (100 streams × 4 KB/40 ms): 4K 3.14, 8K 6.07, 12K 8.76, 16K 9.45, 20K 9.18,
  **24K 9.46 Gbps** all clean (0 read errors, peak 169 MB); 30K → **read_errors 4,004**, delivery 6.62 Gbps,
  peak RSS 1.41 GB → over-capacity boundary; clean upper bound 24K / ~9.5 Gbps on this device.
- Streams × viewers (1 viewer/stream): 1K 91.9 MB / API 14.8 ms; 4K 320.8 MB / 85.5 ms; 8K **646.8 MB /
  1,858 ticks / API 246.6 ms / fd 8,020**, all 100% success, 0 errors → verified upper bound 8,000 streams.
- Other business paths: WaitQueue FLV 200/797,668 B/20 s, missing 404@15.03 s; HLS 200/73 B/4.76 s,
  missing 404@15.05 s; HLS real decode 55 frames; SRT→FLV decode 38 frames; fullchain 100 push+100 pull
  100/100, RSS peak 146,032 KB, CPU 361 ticks, API 2.5→7.2 ms; all 0 errors.
- Tooling: extreme_streams_kiri.sh now generates dynamic group prefixes (g00..) for any EXTREME_GROUPS
  (previous hard-coded a–t limited to 20 groups).
- README.md fully rewritten from code/tests/features (capabilities, architecture/data path, threshold table,
  quick start, ports/config, API, WebRTC + Agora/Zego adapters, validation, limitations, docs, dev/test).
- No data-plane code change; no regression/leak/crash found in thresholds (no over-tuning for overload).
- Suite 376 passed; Node adapters 44 assertions; fmt/clippy; release gate READY.

## [1.21.0] - 2026-12-17

### WHEP track/transceiver order experiment (15 s persists; E2E functional)
- crates/m7s-plugin-webrtc/src/whep.rs: attach local video/audio tracks via pc.add_track BEFORE
  set_remote_description(offer) (then keep the existing Sendonly/Inactive direction setup).
- whip_first_probe_kiri.sh: WHIP first 1,104 ms connected; WHEP after WHIP 15,135 ms → hypothesis
  (post-remote sender-track mutation causing ICE delay) not confirmed.
- Adapter browser E2E: prewarmMs=15307, playMs=15157, subscribeMs=15161, RAW_WHEP ms=15006;
  errors:[]; Zego/Agora decode 320×240; Zego WHIP publish ok; events normal → no functional
  regression. Change kept as a neutral, excluded experiment (no performance gain).
- Excluded so far: prewarm, WHEP NAT 1:1, multi-interface/candidate count, track/transceiver order.
  Next: full debug logs / packet capture of Pion vs browser STUN timing for WHEP vs WHIP; Pion
  controlled agent checks with sendonly answer; early RTCP/RTP or ICE role/lite; browser-side policy.
- Suite 376 passed; Node adapters 44 assertions; docs OPTIMIZATION_1_21_0_2026-12-17.md,
  RELEASE_NOTES_1_21_0.md, DELIVERY_1_21_0.md; README/CHANGELOG/docs index updated.

## [1.20.1] - 2026-12-17

### WHEP vs WHIP direction probe: 15 s is WHEP-specific (not browser cold start)
- Fresh Chromium, WHIP publish first: status=201, respMs=2,260 ms / 2,505 ms (including 2.5 s gather),
  connected; immediately after, WHEP pull: espMs=15,132 ms / 15,129 ms.
- Answer SDP comparison: BUNDLE/setup/rtcp-mux/mid/ice-ufrag/candidate identical; only essential
  difference is =recvonly (WHIP answer, browser sendonly) vs =sendonly (WHEP answer, browser
  recvonly). Combined with v1.20 exclusions (prewarm, NAT 1:1, multi-interface candidates), the
  ~15 s ICE delay is **WHEP-direction specific**, not a browser per-process cold start; corrects
  the v1.19.2 attribution.
- Added 	ools/whip_first_probe.html, 	ools/whip_first_probe_kiri.sh, 	ools/diff_probe_sdp.cjs;
  docs OPTIMIZATION_1_20_1_2026-12-17.md, RELEASE_NOTES_1_20_1.md, DELIVERY_1_20_1.md.
- Next: set sender track/direction before set_remote_description in WHEP; full RUST_LOG=debug or
  packet capture of Pion/browser STUN timing; early RTP/RTCP or ICE role experiments.
- No Rust code change; suite 376 passed; adapters Node 44 assertions.

## [1.20.0] - 2026-12-17

### Client prewarm experiment + WHEP candidate defaults (15 s not resolved)
- Adapters: added optional M7SAdapters.prewarm(server, streamID, options), Zego engine.prewarm
  and Agora client.prewarm (dedup per stream; closed on logout/leave/destroy). Node tests
  **44 assertions**. E2E page records prewarmMs/playMs/subscribeMs.
- WHEP: set_nat_1to1_ips now only when M7S_WEBRTC_PUBLIC_IP is non-empty; default advertises
  real interface IPs (previously defaulted to 127.0.0.1, unreachable for remote browsers).
- Added pply_interface_filter: defaults to the Linux default-route interface from /proc/net/route
  (Kiri: eth0); M7S_WEBRTC_INTERFACE=eth0,eth1 overrides; non-Linux without default route keeps
  all interfaces. WHEP answer candidates drop from 4 to 2 (single eth0 port, comp1/2).
- Results (v1.20 E2E, errors:[], Zego/Agora decode 320×240, WHIP publish ok): prewarm 15,257 ms,
  play 15,155 ms, Agora subscribe 15,147 ms, raw WHEP 15,005 ms → **prewarm did not reduce WHEP
  latency**. Disabling NAT default and eth0-only candidates also kept 15 s. Re-checking v1.18 logs:
  the fast 7 ms connection was the WHIP publish, not a second WHEP; in this headless environment
  **every WHEP connection takes ~15 s**, while WHIP connects in 5–7 ms. Next: compare WHEP vs WHIP
  answer/forwarding paths and capture when the browser sends its first STUN Binding Request.
- Rust suite 376 passed; docs OPTIMIZATION_1_20_0_2026-12-17.md, RELEASE_NOTES_1_20_0.md,
  DELIVERY_1_20_0.md; ADAPTERS/WEBRTC/README/CHANGELOG/docs index updated.

## [1.19.2] - 2026-12-17

### WHEP 15 s cold start localized to the browser side (diagnostics only)
- Experiment A (	ools/warmup_probe_kiri.sh): after the same m7s-rs process had served many WHEP
  connections, three fresh Chromium profiles still took **15,005 / 15,006 / 15,005 ms** for their
  first raw WHEP → server warm-up does not help.
- Experiment B (	ools/warmup_concurrent_kiri.sh + warmup_concurrent.html): two concurrent first
  WHEPs in a fresh Chromium took **15,432 / 15,175 ms** → concurrent warm-up does not help; only a
  completed first connection makes subsequent sequential connections fast (~7 ms).
- Conclusion: the 15 s is a **browser-side (Chromium headless) per-process first-WHEP/ICE cold
  start**, not server Pion ICE candidate selection; link-local/UDP4-only filters cannot reduce it;
  adapters keep the 30 s signaling timeout. Real desktop Chrome/Edge was not tested.
- Added diagnostic scripts/pages and docs OPTIMIZATION_1_19_2_2026-12-17.md,
  RELEASE_NOTES_1_19_2.md, DELIVERY_1_19_2.md; no Rust code change; suite 376 passed;
  adapters Node 40 assertions.

## [1.19.1] - 2026-12-17

### Final full-scenario benchmark report (docs-only)
- Re-ran all scenarios on the v1.19.0 binary: 30K viewers **30000/30000, 0 errors, 403.4 MB peak**
  (max 17.06 s, CPU 4449, API 1.42 ms); fan-out 1K/2K/4K = 793.9 Mbps / 1.599 Gbps / **3.099 Gbps**
  (0 errors, peak 150.4 MB); 1K streams + 1K viewers 91.9 MB / 340 ticks; fullchain 100 push + 100 pull
  143.1 MB / 300 ticks; concurrency 1K/5K/10K all full, peak 35.8 MB; independent Windows 50K
  **50,000/50,000, 0 errors, 787.5 MB peak**, max 12.69–13.11 s (first run ~95 s after port-range
  change was partial 27,816/50K as documented; retry full).
- Head-to-head v6 (3-round medians): 100 viewers m7s CPU 3.41× less (280 vs 955), RSS 3.12× less
  (146.3 vs 457.2 MB); 1000 viewers CPU 4.67× less (799 vs 3735), RSS 3.77× less (148.5 vs 559.6 MB).
- Added docs/FINAL_BENCHMARK_1_19_0_2026-12-17.md, docs/RELEASE_NOTES_1_19_1.md,
  docs/DELIVERY_1_19_1.md; README/CHANGELOG/docs index updated. No Rust code change;
  suite 376 passed; adapters Node 40 assertions.

## [1.19.0] - 2026-12-17

### WHEP cold-start: UDP4-only candidate experiment (negative result)
- crates/m7s-plugin-webrtc: added pply_network_types (default [NetworkType::Udp4];
  M7S_WEBRTC_IPV6=1 adds Udp6) and applied it in whep.rs/whip.rs.
- Hypothesis: dual-stack UDP socket produced an unreachable IPv4-mapped candidate causing the
  15 s retry. Result: browser E2E still passes (errors:[], Zego 320×240 + WHIP publish, Agora
  subscribe/play 320×240, events populated) but RAW_WHEP ms=15004 and the answer still carries
  4 host candidates over 2 UDP ports (9064/9076) — **hypothesis not confirmed, 15 s not reduced**.
- Cold start remains the next target: warm-up WHEP connection experiment + two-port origin /
  first candidate-pair analysis. M7S_WEBRTC_IPV6=1 restores Udp6 (required for IPv6-only).
- Node adapters 40 assertions; Rust suite 376 passed; docs:
  OPTIMIZATION_1_19_0_2026-12-17.md, RELEASE_NOTES_1_19_0.md, DELIVERY_1_19_0.md.

## [1.18.1] - 2026-12-17

### Docs/diagnostics patch: WHEP 15 s cold-start timeline
- Debug timeline (RUST_LOG=info,webrtc_ice=debug): first WHEP after idle takes 15.004 s
  (offer 18.984 → Checking 18.995 → Connected 33.988), the immediately following overlapping
  second WHEP takes **7 ms**, and a third after ~10 s idle takes ~15 s again. This pinpoints the
  15 s as a cold-start/first-connection ICE issue (not gather and not all connections); link-local
  filtering in v1.18.0 only removed the fe80 warnings.
- Next step: WHEP warm-up connection / first candidate-pair & port selection analysis; adapters
  keep the 30 s signaling timeout (E2E errors:[]).
- Tools: dapter_browser_e2e_kiri.sh sets M7S_WEBRTC_PUBLIC_IP to the WSL eth0 IPv4 and accepts
  M7S_E2E_RUST_LOG; cdp_adapter_e2e.mjs prints raw WHEP nswerCandidates.
- No Rust code change; suite 376 passed; Node adapters 40 assertions; docs updated
  (RELEASE_NOTES_1_18_1.md, DELIVERY_1_18_1.md, OPTIMIZATION_1_18_0, ADAPTERS.md, WEBRTC.md).

## [1.18.0] - 2026-12-17

### WebRTC ICE link-local filter + adapter events/quality
- crates/m7s-plugin-webrtc: added pply_ip_filter (skip IPv4/IPv6 link-local during ICE gather;
  M7S_WEBRTC_IPV6=1 disables it) and applied it in whep.rs / whip.rs. fe80 binding warnings
  eliminated; total WARN 42 → 16. WHEP first answer remains ~15 s: logs show ICE
  checking → connected itself takes 15 s (retry/nomination), not gather; adapters keep the
  30 s signaling timeout. Goal of <1 s not achieved and documented.
- web/adapters/adapter_common.js: fixed listStreams to parse the real /api/streams shape
  {code:0,data:{streams:[...]}}; Zego oomStreamUpdate and Agora user-published now fire
  (E2E: streamEvents ADD e2e; published e2e video/audio + zego-browser-pub video).
- web/adapters/zego/index.js: added publishQualityUpdate / playQualityUpdate every 2 s via
  getStats (options.qualityMs), cleaned up on stop/destroy; Node tests **40 assertions**.
- Real Chromium E2E (v1.18 build) with fake camera/mic: errors:[]; Zego WHEP decoded 320×240,
  WHIP published zego-browser-pub; Agora subscribe/play decoded 320×240, local audio+video,
  cameras=1. Server app 0 ERROR/panic.
- Rust suite 376 passed; docs: OPTIMIZATION_1_18_0_2026-12-17.md, RELEASE_NOTES_1_18_0.md,
  DELIVERY_1_18_0.md, ADAPTERS.md; README/CHANGELOG/docs index updated.

## [1.17.0] - 2026-12-17

### Agora/Zego adapters: real-browser E2E + embedded same-origin assets
- Embedded adapter assets in src/http.rs: /adapters/adapter_common.js, /adapters/zego.js,
  /adapters/agora.js, /adapters/e2e.html (same-origin, no CORS preflight).
- Real-browser E2E (	ools/adapter_browser_e2e_kiri.sh): ffmpeg real H264/AAC live/e2e push +
  Chromium headless (fake camera/mic, mDNS local-IP hiding disabled) — **errors:[]**:
  Zego facade logged in, WHEP playback decoded **320×240** (audio+video), fake-camera WHIP
  publish zego-browser-pub succeeded; Agora facade joined (CONNECTING→CONNECTED→DISCONNECTED),
  subscribed/played **320×240**, local audio+video tracks, cameras=1.
- Root-caused first-run AbortError: server WHEP first answer took **15.0 s** on this multi-interface
  host (raw WHEP status 201, 3239 B, 15006 ms); adapter WHEP/WHIP signaling timeout raised
  **10→30 s**, waitConnected **8→15 s**. Chromium needs
  --disable-features=WebRtcHideLocalIpsWithMdns (mDNS candidates otherwise fail).
- Documented initial-stream event semantics (pre-existing streams are not re-emitted by
  oomStreamUpdate/user-published); quality telemetry / fine-grained codes / Web Audio gain
  remain gaps (docs/ADAPTERS.md).
- Allocator evaluation: Kiri binary is musl, no libjemalloc / offline jemalloc crate; current
  30K 410 MB / independent 50K 789 MB are within targets; switching to jemalloc deferred.
- Remaining items recorded: 100K requires ≥2 independent load hosts; auto Opus→AAC not implemented;
  independent IDR list not introduced. Rust suite **376 passed**; adapter Node tests 38 assertions.
- Docs: docs/OPTIMIZATION_1_17_0_2026-12-17.md, docs/DELIVERY_1_17_0.md,
  docs/ADAPTERS.md; README/CHANGELOG/docs index updated.

## [1.16.0] - 2026-12-17

### Adaptive slow-viewer bound + out buffer pool (30K root cause)
- Fixed-cap experiments on v1.15: 256 KB → 514 MB peak, 32 KB → 506 MB, 16 KB → **360–371 MB**
  (30K full, 0 read errors, mid-run ~28.9K subscribers) but 16 KB degraded high-bitrate 4,000-viewer
  fan-out from 7.85 GB to 1.39 GB. Root cause of the 30K peak is the per-viewer live out queue
  (16–32 KB during the 15 s connection storm), not connection futures or pending backlog.
- src/http_flv.rs: per-hub bitrate EMA (batch bytes/dt, α=0.5) → cap = clamp(rate*3, 16 KiB, 256 KiB);
  M7S_FLV_HUB_MAX_BUFFER still overrides with a fixed cap. Added hub-local ree_out object pool
  (≤8 Vec buffers, capacity ≤64 KB) reused by later joiners.
- Results: 30K viewers peak RSS 514 → **410 MB (-20.3%)**, 30,000/30,000, 0 errors;
  independent Windows 50K peak RSS 1.01 GB → **789 MB (-22.3%)**, 50,000/50,000, 0 errors;
  4,000-viewer fan-out held **3.14 Gbps** (RSS 144 MB); 1K/2K fan-out 781 Mbps / 1.61 Gbps.
- Windows dynamic port-range activation took ~1–2 min (a 90 s run reached 30,828/50K; retry full 50K).

### Agora / Zego browser adapters + difference assessment
- Added web/adapters/: dapter_common.js (WHEP/WHIP signaling, ICE, /api/streams polling),
  zego/ (@monibuca/adapter-zego, ZegoExpressEngine facade) and gora/ (@monibuca/adapter-agora,
  AgoraRTC facade), with room WebSocket events, local/remote tracks, devices, broadcast, destroy/leave.
  
ode web/adapters/test/adapters.test.cjs → **38 assertions passed** (mock WebRTC/WebSocket/fetch).
  Real browser/camera E2E not run; quality telemetry/error-code granularity/Web Audio volume are
  documented gaps (docs/ADAPTERS.md).
- Independent IDR list evaluated and not added (allocation-free 256-slot scan already sufficient);
  automatic Opus→AAC not implemented (needs Opus/AAC codec deps and a transcoding pipeline) — documented.
- Full suite 376 passed; docs: OPTIMIZATION_1_16_0_2026-12-17.md, ADAPTERS.md,
  RELEASE_NOTES_1_16_0.md, DELIVERY_1_16_0.md; README/CHANGELOG/docs index updated.

## [1.15.0] - 2026-12-17

### Connection future shrink (handle 4,872 → 1,728 B)
- http::handle: request-head scratch buffer [0u8; 4096] → [0u8; 1024] and prefix Vec
  capacity 4096 → 512; head loop/replay/auth fast path unchanged. Measured http::handle future
  **4,872 → 1,728 B (-64.5%)**; ordinary HTTP-FLV in-flight state handle + boxed serve
  ~5.5 → **~2.3 KB** (original ~79.3 KB, -97.1%); http_flv::serve stays 592 B,
  serve_ws 680 B.
- Re-tested v1.15: 30K viewers 30,000/30,000, peak RSS **514 MB** (v1.14 517 MB), max 15.58 s,
  CPU 4,351 ticks, 0 errors — connection futures are no longer the dominant 30K peak source;
  independent Windows 50K **50,000/50,000**, 0 errors, peak RSS **1.01 GB**
  (v1.14 1.06 GB, v1.13 1.09 GB), max 11.5–13.4 s.
- Documented Windows dynamic-port-range activation delay (~30–60 s): an immediate first run after
  restoring 55,000 ports behaved like the old 16K pool (17,267 connections); after ~2 min the
  retry reached 50K full.
- Full suite 376 passed; WaitQueue/auth/tenant/WS tests remain green; v1.12–v1.14 data-plane
  benchmarks remain applicable. Docs: docs/OPTIMIZATION_1_15_0_2026-12-17.md,
  docs/RELEASE_NOTES_1_15_0.md, docs/DELIVERY_1_15_0.md.

## [1.14.0] - 2026-12-17

### Auth/WS-FLV fast path + RTMP WaitQueue audit
- Extracted shared esolve_auth (query token / Bearer / X-API-Token / JWT / tenant token) from
  handle_inner; the connection fast path now covers **all GET HTTP-FLV and WS-FLV viewers,
  including authenticated/tenant ones**, with identical signed-URL, tenant isolation (403) and
  max_viewers quota (429) behavior. Authenticated FLV/WS viewers no longer allocate the ~77 KB
  handle_inner future.
- Added 	ests/flv_auth_fast_path.rs (2 tests): token-authenticated FLV returns 200 +
  ideo/x-flv; tenant max_viewers=1 rejects the second viewer with 429 and cross-app with 403.
  Full suite **374 → 376 passed**.
- RTMP subscribe-before-publish audited: RTMP play uses StreamApi::stream →
  StreamManager::try_get_or_create and play_loop, so a player creates/obtains the stream and
  waits for live tags; no wait_timeout/404 change needed (documented).
- Re-tested on v1.14: 30K viewers 30,000/30,000, peak RSS 517 MB, max 15.34 s, CPU 4,307 ticks;
  independent Windows 50K **50,000/50,000**, 0 errors, peak RSS 1.06 GB, max 7.5–9.2 s;
  WaitQueue FLV+HLS E2E passed (FLV 200/545,001 B, missing 404 @15.01 s; HLS 200 #EXTM3U,
  missing 404 @15.05 s); v1.12/v1.13 data-plane benchmarks remain applicable.
- Docs: docs/OPTIMIZATION_1_14_0_2026-12-17.md, docs/RELEASE_NOTES_1_14_0.md,
  docs/DELIVERY_1_14_0.md.

## [1.13.0] - 2026-12-17

### Independent load generator & HLS WaitQueue close-out
- Added independent load-generator tooling for the Windows host against the Kiri WSL server
  (	ools/independent_viewers_kiri_server.sh, _status.sh, _sample.sh,
  independent_viewers_windows.ps1, hybrid_viewers_kiri.sh): WSL target IP aliases
  172.30.144.59–65, Windows dynamic port range temporarily expanded to 55,000 (restored to
  49152/16384 afterwards).
- Independent Windows **50,000/50,000** HTTP-FLV viewers connected and received headers,
  0 failed/0 read errors, max connect 5.24–6.23 s (v1.12 build 8.4–10.1 s), peak server RSS
  **1.11 GB** (v1.12 1.09 GB), 0 server errors. Default Windows 16,384 ports only reached
  15,697/50K; 50K ports reached 48,994/50K; 55K ports after TIME_WAIT drain reached 50K full.
- Hybrid 100K attempt (Windows 4×12,500 + WSL 2×25,000): ~47K total connections, 2,584 Windows
  read errors, host's 2-core/4-thread CPU saturated; 100K full requires ≥2 independent load hosts.
- serve_hls: with wait_timeout > 0, a .m3u8 request for a still-missing stream now returns
  **404 stream not found** after the wait (was legacy 200 empty playlist); wait_timeout=0
  behavior unchanged; edirect_hls and .ts unchanged.
- E2E: FLV 200 + 704,866 B, missing 404 @15.01 s; HLS 200 #EXTM3U @4.76 s, missing 404 @15.02 s.
- 30K viewers on v1.13: 30,000/30,000, peak RSS 514 MB, max 15.50 s, CPU 4,350 ticks, 0 errors.
- Docs: docs/OPTIMIZATION_1_13_0_2026-12-17.md, docs/RELEASE_NOTES_1_13_0.md,
  docs/DELIVERY_1_13_0.md.

## [1.12.0] - 2026-12-17

### Performance (serve future 9,336 → 592 B)
- Boxed awaited sub-futures in `http_flv::serve` (`ensure_relay`, `wait_for_stream`,
  `respond_redirect`, `respond_json`, `tx.send`) and added a non-async `boxed_fallback` helper:
  `http_flv::serve` future **9,336 → 592 B (-93.7%)**; ordinary HTTP-FLV in-flight state
  ~14.2 → **~5.5 KB** (original ~79.3 KB, -93.1%).
- 30K viewers peak RSS 535 → **513 MB**; 10K concurrency peak RSS 43.4 MB; all 30K/10K runs
  0 failed/0 read errors.

### Feature (WaitQueue extended to HLS playlists)
- `serve_hls`: when `[server] wait_timeout > 0`, `.m3u8` requests wait for a publisher using
  `http_flv::wait_for_stream`; `redirect_hls` still redirects immediately; `.ts` segments do not wait.
- E2E `tools/wait_queue_e2e_kiri.sh`: FLV 200 + 699,697 B, missing 404 @15.03 s; HLS `.m3u8`
  subscribe-before-publish 200 `#EXTM3U` @4.76 s; HLS missing stream waits 15.03 s then falls
  through to the existing 200 empty playlist (documented).
- Web SDK adapters clarified: `@monibuca/adapter-agora`/`-zego` are client npm packages over
  `@monibuca/sdk` WHIP/WHEP/RoomService, not server `/zego/api` routes; server provides the
  WHIP/WHEP/room baseline, npm adapters are not shipped.

### Full re-benchmark
- 8-destination ×12,500 100K attempt: 64,270 connected/headers, 0 read/server errors, peak RSS
  2.29 GB, loadavg 15.4 — same ~65K co-located host ceiling as 4×25K runs (65,434 / 64,374);
  50K full-success remains v1.9.
- Fan-out 1K/2K/4K: 811 Mbps / 1.60 Gbps / **3.12 Gbps**; 1,000 streams CPU 330 / RSS 91 MB;
  100 push+100 pull CPU 295/298 ticks, RSS 146 MB; 1K/5K/10K all successful;
  v6 medians: 100 push CPU 291 vs 984, RSS 142 vs 444 MB; 1K CPU 802 vs 3724, RSS 143 vs 544 MB;
  10-minute soak peak RSS 147.0 MB, end 144.5 MB, fd 1120, CPU 27,936 ticks, 0 errors.

## [1.11.0] - 2026-12-17

### Performance (connection-storm future footprint)
- Measured `http::handle` future at **79,264 B** and `http_flv::serve` at 9,488 B; the 77 KB router
  state per in-flight connection explained the 30K viewer RSS peak.
- Added an HTTP-FLV connection fast path in `http::handle`: plain unauthenticated
  `GET /flv/{app}/{name}.flv` goes straight to `Box::pin(http_flv::serve(...))`; all other
  requests (credentials, WebSocket, APIs, HLS) are replayed byte-for-byte via `ReplayStream` to
  the unchanged `handle_inner`. Subscription signature checks still run on the fast path.
- Boxed the non-hub `serve_fallback`; `handle` future 79,264 → **4,872 B** (-93.9%), ordinary FLV
  in-flight state ~79.3 → **14.2 KB** (-82%).
- Results: 30K viewers peak RSS 1,061 → **535 MB** (-48.4%, below the 700 MB goal),
  max connect 17.30 → **13.36 s** (-22.8%), CPU 4,684 → 3,987 ticks; 20K RSS 351 → **155 MB**
  (-55.8%); 10K concurrency peak RSS 123.5 → **40.1 MB** (-67.5%); 4,000-viewer fan-out held
  **3.14 Gbps**; 1K streams 288 ticks / 92 MB; 100 push+100 pull 274/265 ticks / 146 MB;
  v6 medians: 100 push CPU 274 vs 909, RSS 143 vs 443 MB; 1K CPU 743 vs 3539, RSS 145 vs 549 MB.`n  10-minute soak peak RSS 148.1 MB, fd 1120, CPU 25,988 ticks, 0 errors.
- `examples/flv_pull_load.rs`: `M7S_CONNECT_TIMEOUT_MS`, `M7S_FLV_LOAD_BUF_KB` (Vec buffer);
  100K multi-destination attempt reached 64,374 connections with 0 errors (same ~65K co-located
  host ceiling as v1.10's 65,434; 50K full-success remains v1.9).
- Docs: `docs/OPTIMIZATION_1_11_0_2026-12-17.md`, `docs/RELEASE_NOTES_1_11_0.md`, `docs/DELIVERY_1_11_0.md`.

## [1.10.0] - 2026-12-17

### Feature (difference implementation from Monibuca stream management)
- Added **WaitQueue**-style subscribe-before-publish: `[server] wait_timeout` (seconds, default 0;
  `M7S_WAIT_TIMEOUT` override) makes HTTP-FLV / WS-FLV requests wait for a publisher before
  307/404; exposed in config schema and `config/server.toml`; test `tests/flv_wait_queue.rs`
  (suite 373 → **374**) and Kiri E2E `tools/wait_queue_e2e_kiri.sh` (200 + FLV + 610,983 B;
  missing stream 404 after 15 s).
- Documented architecture / stream-management comparison: Zego `/zego/api`, auto Opus→AAC,
  independent IDR list, global object pool remain unimplemented; reconnect-continue exists via
  stream retention; WaitQueue covers FLV/WS only.

### Extreme scaling & full re-benchmark
- Multi-destination viewer tests: 80K (4×20K) reached 63,629 connected/headers; 100K (4×25K)
  reached 65,434 connected/headers; 5 s client connect timeout + shared 4 vCPU saturation caused
  the rest to fail; server stayed alive with 0 errors (peak RSS 1.80/1.86 GB, loadavg 22/34).
  50K (2×25K) remains the verified full-success milestone from v1.9.
- Re-ran all scenarios on v1.10: 4,000-viewer fan-out 3.13 Gbps; 1,000 streams at 346 CPU ticks /
  91 MB; 100 push+100 pull 289/283 ticks, RSS 145.7 MB; 1K/5K/10K all successful (max 88/397/769 ms);
  v6 medians: 100 push CPU 303 vs 968, RSS 143 vs 445 MB; 1K CPU 805 vs 3757, RSS 143 vs 545 MB;
  10-minute soak peak RSS 147.7 MB, fd 1120, 0 errors.

## [1.9.0] - 2026-12-16

### Performance (executing v1.8 recommendations, Monibuca tuning guide)
- HTTP-FLV hub now owns the read half and detects disconnects via `poll_read` during its 2 s
  sweep; removed the per-viewer read task (30K viewers: 30K fewer tokio tasks).
- Slow-viewer bound lowered from 1 MB to **256 KB** (`M7S_FLV_HUB_MAX_BUFFER` overridable);
  drained per-client `out` buffers over 8 KB are released.
- Extreme tests tuned per Monibuca's performance guide (somaxconn/tcp_max_syn_backlog/
  tcp_tw_reuse/tcp_fin_timeout/ip_local_port_range) and restored defaults afterwards.
- New `tools/extreme_viewers_multi_kiri.sh` (two destination IPs, independent ephemeral pools):
  **50,000/50,000** HTTP-FLV viewers connected and received headers, 0 failed/0 read errors,
  peak RSS 1.86 GB, max connect 4.4/4.3 s, API 34 ms.
- 30K viewers peak RSS 1,173 MB → **1,061 MB** (-9.5%); 20K max connect 2.06 s → **1.45 s**;
  4,000-viewer fan-out **3.15 Gbps** (-16% CPU); 10K max connect 1011 → **576 ms**, RSS 85.3 MB;
  10-minute full-chain soak peak RSS 148.0 → **146.1 MB** (fd 1120, 0 errors).
  v6 head-to-head medians: 100 push CPU 283 vs 862, RSS 143 vs 446 MB; 1K CPU 717 vs 3309,
  RSS 144 vs 547 MB.
- Re-read Monibuca performance tuning / stream management pages; documented IDR list, WaitQueue,
  reconnect-continue and Opus→AAC differences in `docs/OPTIMIZATION_1_9_0_2026-12-16.md`.

## [1.8.0] - 2026-12-16

### Performance (Monibuca ring/dispatcher-inspired zero-copy)
- HTTP-FLV late joiners now share one `Arc<Vec<u8>>` snapshot of the config/keyframe backlog
  instead of copying it per viewer; pending viewers hold only an Arc + offset, live batches queue
  behind the backlog while preserving byte order and the 1 MB slow-client bound.
- Added `RingBuffer::for_each_recent` and `Stream::cached_video_flags`, removing the per-viewer
  GOP snapshot clone (256 Arc clones) from the HTTP-FLV join path.
- Results: 20K-viewer peak RSS 663 MB → **297 MB** (-55%), max connect 11.8 s → **2.06 s** (-82%);
  10K-viewer peak RSS 123.9 MB → **87.2 MB** (-30%); 1K-viewer benchmark RSS 175 MB → 145 MB (-17%);
  100 push+100 pull CPU 329/333 → **247/267** ticks; 4,000-viewer fan-out held **3.11 Gbps**;
  10-minute full-chain soak peak RSS 186.7 MB → **148.0 MB** (-20.7%).
- Re-ran viewers (20K/30K), fan-out (1K/2K/4K), streams (500/1K), fullchain, concurrency,
  v6 head-to-head (3 rounds) and a 10-minute soak; real H.264/AAC late-joiner FLV decode verified.
- Docs: `docs/OPTIMIZATION_1_8_0_2026-12-16.md` (Monibuca RingBuffer/Dispatcher comparison and
  optimization evaluation), `docs/RELEASE_NOTES_1_8_0.md`, `docs/DELIVERY_1_8_0.md`,
  `tools/flv_latejoin_check_kiri.sh`.

## [1.7.4] - 2026-12-16

### Performance
- HTTP-FLV hub late joiners now write the cached config/keyframe backlog straight to the socket
  (`write_direct`) and only buffer the pending tail; drained slow-client buffers over 64 KB are
  released. 20K-viewer peak RSS dropped from 1.06 GB to 663 MB (-37.6%) and max connect from
  14.6 s to 11.8 s.

### Extreme stress (Kiri 4 vCPU, co-located client)
- Viewers: **30,000/30,000** concurrent HTTP-FLV viewers all connected and received headers
  (0 failed / 0 read errors, RSS peak 1.22 GB, max connect 16.7 s); 50K requests saturate the
  shared 4 vCPU host (25,919 connected / 12,762 headers, server alive, no errors).
- High-bitrate fan-out: 100 push (10 MB/s) + 4,000 viewers delivered **3.12 Gbps** with 0 errors,
  RSS 146 MB, API 1.6 ms; 1K/2K reached 780 Mbps / 1.60 Gbps.
- High stream count: 500 and 1,000 streams with 1 viewer each, 0 errors; 1,000 streams at 92 MB
  RSS, 1,020 fds, 366 CPU ticks.
- Added `tools/extreme_viewers_kiri.sh`, `tools/extreme_fanout_kiri.sh`,
  `tools/extreme_streams_kiri.sh` and `docs/EXTREME_1_7_4_2026-12-16.md`.

## [1.7.3] - 2026-12-16

### Added / Verified
- Full-chain stress on a clean Kiri environment: 100 RTMP push + 100 HTTP-FLV pull (2 rounds),
  1K/5K/10K viewers, and a 15-minute 100-push/1,000-viewer soak; all 0 failed / 0 read errors,
  no `ERROR`/`WARN`/`panic` in server logs.
- Re-ran head-to-head against Monibuca v6.0.0 beta (3 alternating rounds):
  100 push+pull CPU 272 vs 987 ticks (3.6× lower), RSS 146 vs 445 MB;
  1,000 viewers CPU 806 vs 3759 ticks (4.7× lower), RSS 175 vs 547 MB.
- Added `tools/fullchain_soak_kiri.sh` and `docs/FULLCHAIN_1_7_3_2026-12-16.md`;
  README performance/verification tables refreshed.

## [1.7.2] - 2026-12-16

### Fixed / Changed
- README audited against code and multi-round test results: corrected gRPC/QUIC/ONVIF/GB28181
  port rows, env var list, and 10K concurrency ranges (CPU 960–1329 ticks, peak RSS 71–231 MB).
- `M7S_GB28181_ENABLED` now overrides `[gb28181] enabled`; `M7S_ONVIF_ENABLED=0|false` disables
  the ONVIF listener.
- The v6 `/webrtc/whip` / `/webrtc/whep` proxy resolves the upstream host/port from
  `[webrtc] whip_bind` / `whep_bind` instead of hard-coding 8081/8082; wildcard binds use loopback.
- `tests/webrtc_compat.rs` uses custom ports 18081/18082 to prove config-driven forwarding.

## [1.7.1] - 2026-12-16

### Fixed
- HTTP `Content-Length` parsing is now case-insensitive and tolerates arbitrary whitespace in
  `src/http.rs`, the WHEP/WHIP listeners, ONVIF and the license server. Previously browser-style
  lowercase or no-space headers could truncate SDP offers (missing `a=candidate`), leaving WHEP
  stuck in `connecting`.
- Regression test: `tests/webrtc_compat.rs` sends a lowercase `content-length` header in two
  writes with a trailing `a=candidate` and asserts the full SDP reaches the upstream.

### Cleanup
- Removed all `#[allow(dead_code)]` in `src/` and `crates/*/src`; deleted unused RTSP RTCP fields
  and the never-constructed customer-service `Online` state.
- Added `tools/webrtc_v6_proxy_e2e_kiri.sh` + `tools/whep_v6_probe.html`; verified WHIP/WHEP through
  the v6-style HTTP 8180 routes (WHEP connected, 142,893 bytes / 256 packets).

## [1.7.0] - 2026-12-16

### Performance
- `server.dispatcher_workers = 0` now means **auto**: one sharded dispatcher worker per CPU core (capped at 16), matching Monibuca v6 semantics; `N` selects an exact worker count.
- Dispatcher pool startup logs the resolved worker count (`DispatcherPool: N workers (auto CPU cores)`).
- Head-to-head benchmark against Monibuca v6.0.0 beta on the same Kiri host (100 push + 100 pull, 1K viewers); see `docs/PERFORMANCE_1_7_0_2026-12-16.md`.

### Cleanup
- Removed dead legacy code (`stdin_wait`, `require`, `LEGACY_POLL_INTERVAL`, unused TLS DER helper, unused GB session counter).
- Archived superseded historical reports (18 docs) to `docs/archive/`; rewrote `docs/README.md` and `README.md`.
- Added delivery files: `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`, `SUPPORT.md`, `docs/DELIVERY_1_7_0.md`, `docs/COMPATIBILITY.md`.

### Compatibility
- Added Monibuca v6 quickstart WebRTC routes on HTTP 8180: `POST /webrtc/whip?app=&stream=`,
  `POST /webrtc/whep?app=&stream=` and `/webrtc/{whip,whep}/{app}/{name}` forwarding to the
  existing WHIP/WHEP listeners; regression test `tests/webrtc_compat.rs`.
- Verified documented capabilities against monibuca.com (introduction/quickstart/ports/config/
  performance/API): `docs/MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md`.

### Docs
- Rewrote README with current capabilities, ports, config, API surfaces, verification and limits.
- Added compatibility matrix for Monibuca v5 (`/api`) and v6 (`/v6/api`, `/config/`).

## [1.6.0] - 2026-12-15
- Implemented `/v6/api/proxies/pull|push` CRUD + start/stop/enable/disable.
- Implemented `/v6/api/tasks/tree` and `tasks/{id}/stop|restart`.
- Implemented alias enable/disable and `/config/page` HTML view.
- Extended `tests/http_v6.rs` and `tools/v6_api_e2e_kiri.sh`.

## [1.5.0] - 2026-12-15
- Implemented Monibuca v6 REST core: streams (pagination/detail/DELETE/subscribers/tracks/secret), system info/summary/health, plugins, aliases.
- Implemented `/config/` framework: read/write, schema, validate, reset, debug.
- Executed Monibuca v6 beta hands-on test and same-host performance comparison.

## [1.4.0] - 2026-12-15
- Implemented built-in `/stress/api/push|pull|stop|count|status`; 501 endpoints reduced to 1 (`tcpdump`).
- Gap review and performance regression.

## [1.3.0] - 2026-12-15
- Implemented `/rtp/send/ps` and `/rtp/receive/ps` (+ list/stop).
- Fixed PS pipeline: PTS/DTS parsing, continuous PES, ADTS prefix/length, ASC, Annex-B splitting, access-unit aggregation.
- Rewrote PROTOCOL_MATRIX and API_UNSUPPORTED docs.

## [1.2.0] - 2026-12-15
- Fixed HLS missing SPS/PPS after ring eviction and non-keyframe segment starts; added keyframe-aligned segmentation and regression tests.
- Archived historical docs, removed tracked build artifacts (`plugins/hello/target`), rewrote stale protocol/license docs.

## [1.1.0] - 2026-12-15
- Rewrote README from monibuca.com review; fixed SRT/WebRTC UDP 9000 conflict (SRT default 6000).
- Added `server.dispatcher_workers` to TOML config.

## [1.0.1] - 2026-12-14
- Real H.264/AAC end-to-end (HLS/RTSP/ffmpeg/browser hls.js playback) and clean 4-vCPU retest.

## [1.0.0] - 2026-12-14
- First 1.0 release: 24 h soak (100 push + 1,000 pull), 360 tests, release gate, MIT license.

## Earlier
- 0.1.0–0.8.x development history is summarized in `docs/archive/` (old delivery/parity reports).
