# Monibuca v5 → m7s-rs: Source-Backed Gap Matrix and Implementation Plan

> **Goal**: make `m7s-rs` *business functionality* 1:1 with Monibuca v5, with Monibuca v6 Rust performance claims as an explicit (but vendor-claimed, unverified) yardstick.
>
> **Method**: every claim below was read out of the two working trees or the official v6 docs on `monibuca.com`. No feature is inferred from names alone; where only a name exists (e.g. a crate that is a stub), that is stated. Line numbers are pinned to the commits in §0.1.

---

## 0. Scope, provenance, evidence legend

### 0.1 Pinned revisions

| Side | Path | Version / commit | Size |
|---|---|---|---|
| Monibuca **v5** (Go, AGPL) | `…\default-workspace\monibuca` | module `m7s.live/v5`, `go 1.24`; commit `3c33109e34209c3ed4925c617d6b290b100185fc` (2026-09-22) | 517 `.go` files / 149,066 lines total; 472 files / **104,049 lines excluding generated `*.pb.go` / `*.pb.gw.go` / `*_grpc.pb.go`**; **24 plugin directories** |
| m7s-rs (Rust, MIT) | `…\default-workspace\m7s-rs` | commit `005b09dd422bf4a09f8338ed8b412200cd7fa97d` (2026-12-09, *"feat(api): add Annex-B stream endpoint; Monibuca parity plan"*) | 180 `.rs` / **24,347 lines** (src 8,076; crates 10,189; tests 5,578); **31 crates = 5 foundation + 26 plugin crates**; 78 integration test files |

> ⚠️ The m7s-rs tree is being actively edited by other agents (HEAD moved during this analysis). All m7s-rs line references are valid **at `005b09d` only**.

### 0.2 Evidence legend

- **✔ read** — I read the cited file/lines.
- **◐ name-only** — symbol/route exists, body is a stub or thin wrapper (called out).
- **✗ absent** — searched the tree; nothing found.
- Severity for the business goal: **S1** = blocks a v5 business scenario, **S2** = degrades/deviates, **S3** = cosmetic/nice-to-have.

### 0.3 v6 vendor claims used (fetched from monibuca.com only)

| Claim | Source |
|---|---|
| Rust rewrite, *"Memory Safe · Lock-Free · Zero Copy"*, **~100 ns frame write**, **10K+ concurrent streams**, **25+ built-in plugins**, **8+ protocols** | `https://monibuca.com/` hero |
| RingBuffer: write **~100 ns**, read **~50 ns**, seek IDR **~100 ns**, add IDR **~200 ns**; VideoTrack 1024 slots / AudioTrack 64 slots; Arc zero-copy; per-slot version + IDR list | `https://monibuca.com/concepts/ringbuffer/` |
| Per-stream **Dispatcher**; plugin lifecycle Created→Initialized→Running→Stopped/Disabled; built-in / dynamic `.so` / experimental WASM plugin loading | `https://monibuca.com/guides/introduction/`, `https://monibuca.com/plugins/overview/` |
| v6 plugin count: 8 protocol (RTMP, RTSP, HTTP-FLV, HLS, WebRTC, SRT, WebTransport, GB28181) + 11 tool (mp4, snap, ffmpeg_transcode, logrotate, debug, sei, crontab, mix, crypto, report, test) + 4 room (room built-in, live, meeting, customer-service) + 3 device (onvif, v4l2, alsa) + 1 other (homekit) = **26 plugins + built-in Room service** | `https://monibuca.com/plugins/overview/` |
| Monitoring: three-level reporting (heartbeat / leave-room / KV), three dashboards (stream detail, room quality, live ops) | `https://monibuca.com/guides/introduction/` |
| Stress tool: independent, native multi-protocol, MP4/FLV loop source, `:8787` console, `POST /api/stress/push/{count}` etc. | `https://monibuca.com/guides/stress/` |

Everything in this table is **vendor-claimed and NOT independently verified here**. m7s-rs's own record of trying to drive the official stress tool is mixed — push worked, pull never spawned (`docs/MONIBUCA_STRESS_COMPARISON.md`).

---

## 1. Executive summary

**Headline numbers**

| Dimension | Monibuca v5 | m7s-rs | Ratio / delta |
|---|---:|---:|---:|
| Hand-written LOC (serving surface) | ~104 k Go | ~18.3 k Rust (src+crates, excl. tests) | 5.7× smaller |
| Plugin units | 24 dirs, compile-time `InstallPlugin` | 31 crates (5 foundation + 26 plugin); **11 of the 26 plugin crates are surfaced by `/api/plugins`, 15 are not**, and **9 plugin crates are `<1 KB` stubs** | structural mismatch |
| HTTP API routes | **182 gRPC-gateway RPCs** (46 global + 3 auth + 133 plugin) + 6 core raw handlers + 56 reflection handlers + per-plugin `RegisterHandler` maps | 125 unique path literals on the main port (91 `/api*`) + a handful in plugin listeners | ~1.5–2× fewer, **and GET-only** |
| Accepted HTTP verbs (main API port) | GET/POST/PUT/DELETE via grpc-gateway + mux | **GET only** — everything else returns `405` (`src/http.rs:108`) | S1 contract break |
| Recording containers | mp4, fmp4, flv, hls(ts), raw; DB-indexed; 5 storage backends (local/mmap/s3/oss/cos) | FLV only (raw file append); "mp4" = external `ffmpeg` subprocess over a localhost RTSP loop | S1 |
| Codecs | H264, H265, AV1, VP9, VP8, AAC(MP4A), Opus, ALaw, ULaw (`pkg/codec/video.go:13-21`) | **H264 + AAC only** (`crates/m7s-codec`, no H265/AV1/Opus symbols) | S1 for surveillance/interop |
| Stream control (pause/resume/speed/seek/stop-publish/subscribers/alias) | Full `pb/global.proto` API + `Publisher.Pause/Resume/Seek` | ✗ absent at core; only GB28181 playback control | S1 |
| Pull/Push proxy with DB + status + idle stop + retry + record | `pull_proxy.go`, `push_proxy.go`, `/api/proxy/*`, `/api/device/*` | ad-hoc `GET /api/rtsp/pull`, `/api/onvif/pull` spawn-and-forget, no state, no DB | S1 |
| Hooks / webhooks / alarms | 15 hook types, queued webhook worker with retry + DB, `/api/alarm/list`, arming | ✗ (only boolean `alerts.rs` thresholds; no webhook, no DB alarms) | S1 |
| Per-viewer authorization | `OnAuthSub` / `conf.Subscribe.Key` + `md5(key+path+expire)` + `/api/secret/...` | ✗ — FLV/HLS viewers need only tenant token | S1 (security) |
| Config system | 4-layer merge, env overrides, per-plugin sections, live modify + Formily schema | single `deny_unknown_fields` TOML, 8 sections (`src/config.rs:6-17`) | S1 |
| Performance claims | v6: ~100 ns write, 10K+ streams (vendor) | measured **117.2 ns** ring write; **10K viewers 10000/10000**; 10K real RTMP streams; 1,000 official-stress pushes OK | comparable write latency; capacity evidence asymmetric |

**Six headline findings**

1. **The data-plane core is in decent shape, the *business* plane is mostly missing.** m7s-rs has a real lock-free ring (`src/ring.rs`), a per-stream Dispatcher with dropped-counting (`src/dispatcher.rs`), DispatcherPool sharding, 10 protocol paths and 78 integration tests — but Monibuca's commercial value (recording/playback, snapshot, device proxies, hooks, auth, stream control, config/admin) is largely absent or emulated by shelling out to `ffmpeg`.
2. **The HTTP contract is incompatible by construction.** Monibuca's entire v5 admin/UI surface is POST/grpc-gateway (`pb/global.proto:10-277`); m7s-rs rejects non-GET on its API port (`src/http.rs:108`). Any v5 client, SDK or Admin build must be rewritten, not merely repointed.
3. **"26 plugins" in m7s-rs is a name list, not 26 features.** `src/plugins.rs:63-94` registers 26 pseudo-plugins (`onvif-device`, `mpegts-demux`, `avc-config`, …); only **11 of the 26 real crates** appear (rtmp, flv, hls, rtsp, gb28181, webrtc, srt, webtransport, onvif, cluster, snap), **15 are omitted** (`live`, `meeting`, `mix`, `crypto`, `crontab`, `logrotate`, `report`, `debug`, `test`, `transcode`, `sei`, `mp4`, `homekit`, `v4l2`, `alsa`), and **9 crates are <1 KB stubs** (`m7s-plugin-{homekit,v4l2,alsa,crontab,report,debug,test,crypto,mp4}`), i.e. `/api/plugins` does not describe the binary.
4. **Several "plugins" are FFmpeg wrappers on a loopback RTSP URL** — MP4 record (`crates/m7s-plugin-mp4/src/lib.rs:3-17`), snap (`crates/m7s-plugin-snap/src/lib.rs:21-46`), transcode (`crates/m7s-plugin-transcode/src/lib.rs:6-30`), mix (`crates/m7s-plugin-mix/src/lib.rs:31-…`). This breaks when RTSP is disabled, adds a process per operation, cannot fragment, cannot record from a pull-proxy, and cannot produce a DB catalog.
5. **Monibuca's *semantics* are the real target, not its routes.** The important v5 behaviours are: publish/subscribe config knobs (`MaxCount/KickExist/PublishTimeout/IdleTimeout/DelayCloseTimeout/BufferTime/Speed/RelayMode`), on-demand pull (`onsub.pull`), record job lifecycle, alias streams, per-protocol redirect, and the hook/webhook pipeline (`plugin.go:550-649`, `pkg/config/types.go:64-182`).
6. **v6 performance parity is plausible but unproven.** m7s-rs's measured ring write (117.2 ns) is ~17% off the v6 claim, and its 10K-viewer / 10K-stream / 1K-push results are self-measured and repeatable via in-repo scripts; v6's numbers are vendor claims that this repo has **not** been able to reproduce with the official stress tool (pull side never spawned).

---

## 2. Control-plane / API surface comparison

### 2.1 How each side exposes HTTP

**Monibuca v5** — three stacked surfaces:

1. **grpc-gateway** over 15 proto files: `pb/global.proto` (46 RPCs), `pb/auth.proto` (3), 13 plugin protos (133 RPCs). Routes look like `GET /api/stream/list`, `POST /api/stream/stop/{streamPath=**}`, `POST /api/record/{type}/delete/{streamPath=**}` (`pb/global.proto:51-127, 229-259`).
2. **Reflection auto-registration**: every plugin method with signature `func(http.ResponseWriter, *http.Request)` becomes `/<plugin>/<method-name-with-_-as-/>` (`plugin.go:824-872`). 56 such methods exist (e.g. `/gb28181/api/device/add` is also reachable as `/gb28181/api_adddevice`).
3. **Explicit `RegisterHandler()` maps**, e.g. `plugin/hls/index.go:59-66` (`/vod/{streamPath...}`, `/download/{streamPath...}`, `/api/record/start/…`, `/api/record/stop/{id}`), `plugin/mp4/index.go:52-58` (`/download`, `/extract/compressed`, `/extract/gop`, `/snap`), `plugin/webrtc/index.go:78-84` (`/push/{streamPath...}`, `/play/{streamPath...}`, `/test/{name}`), `plugin/mcp/index.go:218-225` (`/sse`, `/message`), `plugin/room/index.go:126` (WS at `/{roomId}/{userId}`), `plugin/webtransport/index.go:41-42`, `plugin/rtp/index.go:36-40`.

Plus: SPA `admin.zip` at `/admin` with hot reload (`server.go:196-205`, `server_http.go:130-163`), regex `location` rewrite (`server.go:68`, `server_http.go:118-128`), and `/api/metrics` Prometheus (`server.go:435-443`).

**m7s-rs** — one monolithic `match route.as_str()` in `src/http.rs:445-1367` plus `parse_flv_path`/`parse_hls_path`/`/fmp4/` branches (`src/http.rs:200-421`). Plugin protocol listeners are separate servers with fixed ports (`src/main.rs:184-262`: WHEP `:8081`, WHIP `:8082`, ONVIF `:8083`, WebTransport `:4443`, SRT `:9000`, gRPC `:50051`). Auth: bearer token / JWT / tenant token (`src/http.rs:117-192`), admin-only path list (`src/http.rs:176-184`).

### 2.2 Core global API (`pb/global.proto`) → m7s-rs status

| # | Monibuca RPC (route) | Source | m7s-rs | Sev |
|---|---|---|---|---|
| 1 | `SysInfo` `GET /api/sysinfo` | global.proto:11-15 | partial `/api/system/info` (node/streams/subscribers only; no version/os/arch/cpus/plugins/startTime) | S2 |
| 2 | `DisabledPlugins` `GET /api/plugins/disabled` | :16-20 | ✗ (`/api/plugins` merges state) | S3 |
| 3 | `Summary` `GET /api/summary` | :21-25 | ✗ (memory/cpu/harddisk/network/pull/push/record/transform counts absent) | S2 |
| 4 | `Shutdown` `POST /api/shutdown` | :26-30 | ✗ | S3 |
| 5 | `Restart` `POST /api/restart` | :31-35 | ✗ | S3 |
| 6 | `TaskTree` `GET /api/task/tree` | :36-40 | ✗ (no task tree; tokio tasks unnamed) | S2 |
| 7 | `StopTask` `POST /api/task/stop/{id}` | :41-45 | ✗ | S2 |
| 8 | `RestartTask` `POST /api/task/restart/{id}` | :46-50 | ✗ | S2 |
| 9 | `StreamList` `GET /api/stream/list` | :51-55 | `/api/streams` — different shape (`data.streams` vs paged `total/pageNum/data`) | S1 |
| 10 | `WaitList` `GET /api/stream/waitlist` | :56-60 | ✗ (no waiting-subscriber manager; `wait_stream.go` equivalent) | S3 |
| 11 | `StreamInfo` `GET /api/stream/info/{streamPath=**}` | :61-65 | ✗ (only `/api/media/info` SPS probe) | **S1** |
| 12 | `PauseStream` `POST /api/stream/pause/…` | :66-71 | ✗ | **S1** |
| 13 | `ResumeStream` `POST /api/stream/resume/…` | :72-77 | ✗ | S1 |
| 14 | `SetStreamSpeed` `POST /api/stream/speed/…` | :78-83 | ✗ | S2 |
| 15 | `SeekStream` `POST /api/stream/seek/…` | :84-89 | ✗ (only GB28181 PS playback seek) | S2 |
| 16 | `GetSubscribers` `GET /api/subscribers/{streamPath=**}` | :90-94 | ✗ (only aggregate count) | S1 |
| 17 | `AudioTrackSnap` `GET /api/audiotrack/snap/…` | :95-99 | ✗ | S2 |
| 18 | `VideoTrackSnap` `GET /api/videotrack/snap/…` | :100-104 | ✗ | S2 |
| 19 | `ChangeSubscribe` `POST /api/subscribe/change/{id}/…` | :105-110 | ✗ | S2 |
| 20 | `GetStreamAlias` `GET /api/stream/alias/list` | :111-115 | ✗ | **S1** |
| 21 | `SetStreamAlias` `POST /api/stream/alias` | :116-121 | ✗ | S1 |
| 22 | `StopPublish` `POST /api/stream/stop/{streamPath=**}` | :122-127 | partial: `GET /api/stream/delete?stream=…` deletes the registry entry | S1 |
| 23 | `StopSubscribe` `POST /api/subscribe/stop/{id}` | :128-133 | ✗ | S2 |
| 24 | `GetConfigFile` `GET /api/config/file` | :134-138 | ✗ (config file content not exposed) | S2 |
| 25 | `UpdateConfigFile` `POST /api/config/file/update` | :139-144 | ✗ | S2 |
| 26 | `GetConfig` `GET /api/config/get/{name}` | :145-149 | ✗ | S2 |
| 27 | `GetFormily` `GET /api/config/formily/{name}` | :150-154 | ✗ (Formily schema generator `pkg/config/formily.go` 31 KB) | S3 |
| 28 | `SetArming` `POST /api/arming/set` | :155-160 | ✗ (`Armed` gates recording + webhooks in v5) | S2 |
| 29 | `ModifyConfig` `POST /api/config/modify` | :161-166 | partial: `GET /api/config/reload` re-reads file, cannot modify | S2 |
| 30 | `GetPullProxyList` `GET /api/proxy/pull/list` (+`/api/device/list`) | :168-175 | ✗ | **S1** |
| 31 | `AddPullProxy` `POST /api/proxy/pull/add` (+`/api/device/add`) | :176-185 | ✗ (only `GET /api/rtsp/pull?stream=&url=`, `GET /api/onvif/pull`) | S1 |
| 32 | `RemovePullProxy` `POST /api/proxy/pull/remove/{id}` | :186-195 | ✗ | S1 |
| 33 | `UpdatePullProxy` `POST /api/proxy/pull/update` | :196-205 | ✗ | S1 |
| 34 | `GetPushProxyList` `GET /api/proxy/push/list` | :206-210 | ✗ | S1 |
| 35 | `AddPushProxy` `POST /api/proxy/push/add` | :211-216 | partial: `GET /api/srt/push`, `/api/webtransport/push` one-shot egress | S1 |
| 36 | `RemovePushProxy` `POST /api/proxy/push/remove/{id}` | :217-222 | ✗ | S1 |
| 37 | `UpdatePushProxy` `POST /api/proxy/push/update` | :223-228 | ✗ | S1 |
| 38 | `GetRecording` `GET /api/record/list` (live jobs) | :229-233 | ✗ | S1 |
| 39 | `GetTransformList` `GET /api/transform/list` | :234-238 | ✗ | S2 |
| 40 | `GetRecordList` `GET /api/record/{type}/list/{streamPath=**}` | :239-243 | partial: `/api/recordings` lists files by dir scan, no stream filter/paging | S1 |
| 41 | `GetEventRecordList` `GET /api/record/{type}/event/list/…` | :244-248 | ✗ | S2 |
| 42 | `GetRecordCatalog` `GET /api/record/{type}/catalog` | :249-253 | ✗ | S1 |
| 43 | `DeleteRecord` `POST /api/record/{type}/delete/{streamPath=**}` | :254-259 | ✗ | S1 |
| 44 | `GetAlarmList` `GET /api/alarm/list` | :260-264 | ✗ (`/api/alerts` = threshold snapshot, not stored alarms) | S1 |
| 45 | `GetSubscriptionProgress` `GET /api/stream/progress/…` | :265-269 | ✗ (pull job step machine `pkg/steps.go` absent) | S3 |
| 46 | `StartPull` `POST /api/stream/pull` | :271-276 | partial (two protocol-specific GETs) | S1 |
| + | `Auth` `Login`/`Logout`/`GetUserInfo` `POST /api/auth/login`, `/api/auth/logout`, `GET /api/auth/userinfo` | auth.proto:47-65 | partial: `GET /api/login` only; no logout/userinfo; JWT secret via env (`src/http.rs:1079-1112`) | S1 |
| + | `/api/config/json/{name}`, `/api/config/yaml/all`, `/api/stream/annexb/{streamPath...}`, `/api/videotrack/sse/…`, `/api/audiotrack/sse/…`, `/annexb/{streamPath...}`, `/api/storage/schemas` | server.go:289-297 | **only** `/api/stream/annexb/…` + `/annexb/…` (added in HEAD commit, src/http.rs:195-198, 1670) | S2 |
| + | `/api/summary/sse`, `/api/stream/position/sse`, `/api/videotrack/sse`, `/api/audiotrack/sse` | api.go:366,399,657,664 | ✗ (m7s-rs SSE: `/events`, `/api/events/stream`, `/api/alerts/stream`) | S2 |
| + | `/api/metrics` Prometheus (server + per-plugin collectors) | server.go:425-443, prometheus.go | partial: hand-written 8-metric text at `/metrics` (src/http.rs:464-495) | S2 |
| + | `/api/secret/{type}/{streamPath...}` (sign publish/subscribe secrets) | plugin.go:843-867 | ✗ | S1 |

**Score: 46 global RPCs → 0 full matches, ~10 partials, 36 absent.** Plus the auth trio and the 9 raw core handlers.

### 2.3 Plugin API surface (133 RPCs + raw handlers)

| Plugin | v5 routes/handlers (count) | m7s-rs counterpart | Sev |
|---|---|---|---|
| `rtmp` | 1 RPC `/rtmp/api/push/{streamPath=**}` + TCP publish/play + RTMPS | ingest/play only; **no push-out**, no RTMPS (`crates/m7s-plugin-rtmp`) — actually there is `tests/rtmps.rs`, see note | S1 |
| `rtsp` | 1 RPC `/rtsp/api/playback/speed/{streamPath=**}` + TCP/UDP/Digest/multicast/backchannel/push-out/pull | server+client pull+backchannel; **playback speed API absent** | S2 |
| `flv` | 5 RPCs (`/flv/api/list/{streamPath=**}`, `/catalog`, `/delete/…`, `/start/…`, `/stop/…`) + `Download_` + GoP/record | `/flv/{app}/{name}.flv` only; **no FLV record API, no download/export, no WebSocket-FLV** | S1 |
| `hls` | `RegisterHandler`: `/vod/{streamPath...}`, `/download/{streamPath...}`, `/api/record/start/…`, `/api/record/stop/{id}`; HLS from memory/file; hls.js embedded; **separate `LLHLSPlugin`** (`plugin/hls/llhls.go:24-181`, transform to gohlslib LowLatency, `/llhls/{streamPath}/index.m3u8`) | `/hls/{app}/{name}/index.m3u8` + `master.m3u8` + `seg-N.ts` + `key.bin`; LL-HLS blocking via `_HLS_msn/_HLS_part` in `/fmp4/…` (`src/http.rs:308-401`); **no VOD, no download, no record API, no `/llhls/` URL** | S1 |
| `mp4` | 10 RPCs (list/catalog/delete/event-start/start/stop/tag CRUD) + `/mp4/download/…`, `/mp4/extract/compressed/…`, `/mp4/extract/gop/…`, `/mp4/snap/…`; native MP4/fMP4 muxer & demuxer (`plugin/mp4/pkg/`) | `/api/record/mp4?stream=&secs=` = **ffmpeg subprocess** writing `data/mp4/{app}_{name}.mp4`; no tags, no catalog, no extract, no per-stream fragment | **S1** |
| `snap` | `plugin/snap/api.go` 34 KB: `doSnap`, `querySnap`, `batchSnap`, `batchPlayBack`, `snapFromMP4`, watermark, per-transform timers (config keys `watermark`, `timeinterval`, `savepath`, `iframeinterval`, `querytimedelta`); DB `SnapRecord` | `/api/snapshot?stream=` = ffmpeg `-frames:v 1` from `rtsp://127.0.0.1:8554/...`, 5 s timeout, fixed path; **no watermark, no batch, no query-by-time, no MJPEG** | **S1** |
| `transcode` | 4 RPCs (`/transcode/api/launch`, `/close`, `/list`, `/exist`) + `TransTwin` config; FFmpeg transform into a **new stream** | `/api/transcode?stream=&secs=&width=` = ffmpeg into a file; **no launch/close/list/exist, no transform-to-stream** | S1 |
| `sei` | 1 RPC `/sei/api/insert/{streamPath=**}` + transformer with `type`/`format`(json/string/base64)/`targetStreamPath` | `/api/sei?stream=&text=` injects one UUID-7 SEI **into the live stream** (not a transform, no target stream) | S2 |
| `rtp` | 3 RPCs `/rtp/receive/ps`, `/rtp/send/ps`, `/rtp/forward` + `/rtp/replay/ps/{streamPath...}` + PS receiver/sender/forwarder | ✗ as a plugin (no `/rtp/*` endpoints; GB28181 crate has internal PS) | S2 |
| `webrtc` | `/webrtc/push/{streamPath...}`, `/webrtc/play/{streamPath...}`, `/webrtc/test/{name}`; TCP/UDP/range ICE mux, NATE 1:1, `EnableDC` DataChannel fallback, H265 in SDP, PLI ticker, `BatchV2` (`plugin/webrtc/batchv2.go`), pull proxy | **WHEP `:8081` / WHIP `:8082` only** (`crates/m7s-plugin-webrtc/src/whep.rs:77` `POST` only, `whip.rs:64`); TWCC/simulcast rid/REMB per docs; **no `/webrtc/play|push` paths, no DataChannel fallback, no H265, no batch API, no DELETE session teardown** | S1 |
| `srt` | `listenaddr`/`passphrase`; publish+subscribe streamid; puller/pusher | listener + egress + AES (`crates/m7s-plugin-srt`, 15.5 KB); push via `/api/srt/push` | S3 |
| `webtransport` | `/webtransport/play/`, `/webtransport/push/`, `RegisterHandler /test/{name}`; TLS cert config | `:4443` play/push (`crates/m7s-plugin-webtransport`) | S2 |
| `gb28181` | **79 RPCs**: devices/channels/groups/platforms/PTZ/preset/cruise/scan/wiper/auxiliary/broadcast/talk/download/record-query/playback pause-resume-seek-speed/alarm receive; SIP UDP/TCP/TLS; single-port & port-bitmap; PS forwarder; `/gb28181/download` | `crates/m7s-plugin-gb28181` (45.7 KB code + 21.5 KB PS): SIP REGISTER/Catalog/INVITE/PLAY/PLAYBACK control/PTZ subset/record list/PS demux; **no platform cascade, no broadcast/talk, no groups, no wiper/auxiliary/scan/cruise APIs, no download dialog, no SIP/TLS, no port bitmap/single-port** | **S1** |
| `onvif` | 14 raw handlers `/onvif/api/{list,adddevice,deldevice,pull,close,status,capability,imageProfile,setImageProfile,ptzPreset,setPtzPreset,gotoPtzPreset,removePtzPreset,ptz}` + discovery/autopull/autoadd/interfaces config | server `:8083` (Device/Media2/PTZ/Events) + discovery + client pull (`src/onvif_pull.rs`) — **but no per-device registry/API surface, no image-profile/PTZ-preset endpoints, no global autoadd map** | S1 |
| `cascade` | `CascadeServerPlugin` (QUIC `:44944`, DB `Instance`, `/cascadeserver/api/{list,create,update,delete}`) **and** `CascadeClientPlugin` (multi-server master/backup with priority, `AutoPush`, pull-proxy sync) | `m7s-plugin-cluster` = HTTP-FLV relay + `/cluster/api/*` + QUIC relay + shard allocation/redirect (docs admit "functional subset"; no cascade up/down hierarchy) | S2 |
| `crontab` | 10 RPCs: record plans (`/plan/api/*`), plan-streams (`/planstream/api/*`), `/plan/api/parse/{plan}`, `/crontab/api/status`; DB models `RecordPlan`, `RecordPlanStream`; retry watcher | `m7s-plugin-crontab` = **12-line interval timer** (`Every`); not registered in `/api/plugins` | **S1** |
| `debug` | 6 RPCs (heap, heap graph, cpu, cpu graph, task search by session, session list) + `Pprof_*`, `Charts_*`, `Grf`, `EnvCheck`, chart WebUI, task history DB | `m7s-plugin-debug` = 12-line PID/uptime snapshot; `/api/debug/stream`; `/debug/pprof` is a JSON note (`src/http.rs:455-470`) | S2 |
| `logrotate` | 2 RPCs `/logrotate/api/list`, `/logrotate/api/get/{fileName=**}`; size/days/formatter/maxfiles/level | `m7s-plugin-logrotate` = `RotatingWriter` only; **not wired to the tracing/log pipeline**, no API | S2 |
| `report` | not in v5 `plugin/` (v5 has no report dir) — **v6 feature** | `m7s-plugin-report` counters | n/a |
| `test` | 7 RPCs: `/test/api/cases`, `/cases/execute`, `/test/api/stress/push/{protocol}/{pushCount}`, `/pull/{…}`, `/count`, `/stop/push`, `/stop/pull` + JSON test-case runner + SSE log | `/api/debug/stream`-style ad-hoc; no case runner, no stress API | S2 |
| `vmlog` | VictoriaLogs embedded (`vlstorage/vlinsert/vlselect`) + handler; `ServeHTTP` proxies VL API | ✗ | S3 |
| `mcp` | MCP SSE server `/sse` + `/message` with 7 tools (sysinfo, summary, stream list/info, config file, snapshot) | ✗ (no MCP endpoint) | S3 |
| `preview` | embedded UI listing live streams + pullable paths, player page | `/dashboard` + `/player` (different, static) | S3 |
| `room` | WS `/{roomId}/{userId}`, `AppName`/`Size`/`Private`/`Verify` config, token `room:user:uuid`, broadcasts `userjoin/userleave/msg/publish` over the room stream | `/api/live/*` (20 routes: rooms/seats/mute/kick/gift/PK/robots/bot/chat/status) — **different model**: no WS room channel, no verify-URL hook, no private-room password, no publish-token binding | S1 |
| `hiksdk` | Hikvision SDK (HCNetSDK) puller/pusher, `Clients` config | ✗ | S3 (optional vendor SDK) |

> Note on RTMPS: `tests/rtmps.rs` exists in m7s-rs, so RTMPS ingest is likely covered; the *push-out* client is the confirmed gap.

### 2.4 Route-shape mismatches that break drop-in clients (v5 clients → m7s-rs)

| v5 client expects | m7s-rs serves | Impact |
|---|---|---|
| `GET /hls/live/test.m3u8` | `GET /hls/live/test/index.m3u8` | every v5 HLS URL 404s |
| `ws://host/flv/live/test` (WS-FLV) | nothing (no `Upgrade` handling) | browser WS-FLV players fail |
| `GET /flv/live/test.flv` | same ✔ | ok (`src/http.rs:200`) |
| `POST /api/stream/stop/live/test` | `GET /api/stream/delete?stream=live/test` → 405 on POST | admin UI writes fail |
| `GET /api/stream/list?pageNum=1&pageSize=10` | `GET /api/streams` (`{data:{streams:[…]}}`) | response schema differs |
| `POST /api/auth/login` (`{username,password}` JSON) | `GET /api/login?username=&password=` | auth flow unusable |
| `GET /mp4/download/live/test.mp4?id=…` | `GET /recordings/{name}` | playback links break |
| `GET /snap/live/test/latest.jpg` | `GET /api/snapshot?stream=live/test` | different |

---

## 3. Business-capability gap matrix (grouped, with evidence)

Legend: **S1** blocks a v5 business scenario · **S2** deviates · **S3** cosmetic. **✔/◐/✗** per §0.2.

### A1. Stream lifecycle & publish/subscribe semantics — **largest semantic gap**

| Capability | Monibuca v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| Publisher state machine `Init→TrackAdded→Subscribed→WaitSubscriber→Disposed` | `publisher.go:19-27` | ✗ — `Stream` is a registry entry created on demand; no publisher object, no state | S2 |
| Publisher config knobs (`MaxCount`, `PubAudio/PubVideo`, `KickExist`, `PublishTimeout=10s`, `WaitCloseTimeout`, `DelayCloseTimeout`, `IdleTimeout`, `PauseTimeout=30s`, `BufferTime`, `Speed`, `Scale=1`, `MaxFPS=60`, `Key`, `RingSize=20-1024`, `RelayMode=remux/relay/mix`, `PubType`, `Dump`) | `pkg/config/types.go:64-83` | `gop_cache` + `publish_key` only (`src/config.rs:51-57`, 75-80) | **S1** |
| Subscriber config knobs (`MaxCount`, `SubAudio/SubVideo`, `BufferTime`, `SubMode`, `SyncMode`, `IFrameOnly`, `WaitTimeout=10s`, `WaitTrack=video`, `WriteBufferSize`, `Key`, `SubType`) | `types.go:84-97` | ✗ — all viewers get full A/V from current GOP | **S1** |
| Publish takeover/kick-existing | `plugin.go:703-712` (`takeOver`), `publisher.go:618-640` | ✗ | S1 |
| Pause/resume with pause timeout | `publisher.go:687-707`, `api.go:517-530` | ✗ | S1 |
| Seek (time-based, VOD) | `publisher.go:709-723`, `api.go:563-577` | ✗ at core | S2 |
| Per-track ring with delay/BPS/FPS and `BufferTime` start position | `pkg/ring-reader.go`, `pkg/track.go`, `api.go:113-181` | single FLV-tag ring, `last_ts` monotonic fix, GOP replay (`src/stream.rs:117-190`) | S2 |
| Alias streams (`autoRemove`, args) + DB table `stream_alias` | `alias.go:14-123`, `api.go:111-121` | ✗ | S1 |
| On-demand pull on subscribe (`onsub.pull` regex → stream path) | `plugin.go:607-649`, example config `flv.onsub.pull` | ✗ (HLS only tries cluster relay, `src/http.rs:1405-1407`) | **S1** |
| On-publish automation (`onpub.push/record/transform` regex maps) | `plugin.go:550-591`, `types.go:146-154` | ✗ | S1 |
| Subscribe wait/timeout + waiting list | `subscriber.go:105-141`, `wait_stream.go`, `api.go:603-613` | ✗ | S2 |
| Stream redirect advice (cluster/edge) | `server_http.go:16-80`; consumed in `plugin/flv`, `plugin/hls`, `plugin/webrtc`, `plugin/rtsp/server.go:121-122`; **no v5 implementation in-tree** (implemented by enterprise plugin) | m7s-rs has its own shard redirect via `allocate_play` (`src/cluster.rs:63-90`) | S3 (v5 impl absent anyway) |
| Publish/subscribe auth callback + md5 key scheme + `/api/secret` | `plugin.go:593-605, 663-679, 720-738, 843-867` | publish key only on RTMP; **no viewer auth** | **S1** |

### A2. Pull/Push proxies & device management (v5's "device list" business)

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| `PullProxyConfig`: ID, Name, StreamPath, PullOnStart, Audio, StopOnIdle, embedded `Pull`+`Record`, ParentID, Type, **Status** (offline/online/pulling/disabled), Description, CheckInterval=10s, ReadTimeout=10s, RTT | `pull_proxy.go:34-84` | ✗ | **S1** |
| DB persistence + auto-migrate `PullProxyConfig`/`PushProxyConfig` | `server.go:311`, `server.go:493-590` | ✗ (SQLite meta DB only stores streams/rooms/KV: `src/meta_db.rs`) | S1 |
| Push proxy manager with status/retry/`pushOnStart` | `push_proxy.go:1-215`, `api.go` RPCs 34-37 | ✗ (one-shot egress calls) | S1 |
| Retry policy (`MaxRetry`, `RetryInterval=5s`, `StopRetryOnAuthFail`), loop (`Loop=-1`), headers, proxy | `types.go:99-117` | RTSP pull has `pull_with_retry` (`src/rtsp_pull.rs:17`), others don't; no config surface | S2 |
| Pull job step machine + progress API | `puller.go:82-260`, `pkg/steps.go`, `api.go:615-655` | ✗ | S3 |
| RTT/health probing per proxy | `pull_proxy.go` (RTT field), `IsAuthFailed` | onvif/rtsp pull fire-and-forget | S2 |

### A3. Recording / storage / playback (commercial core)

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| `RecordJob` lifecycle + `DefaultRecorder.CreateStream/WriteTail` + fragment/append/realtime | `recoder.go:27-60, 71-205` | FLV append via broadcast subscribe (`src/record.rs:59-96`); no fragment/append; **no start/stop API** | **S1** |
| Record config: `Mode` auto/event/test, `Type` mp4/fmp4/flv/hls/hlsv7/raw, `FilePath` templating, `Fragment`, `Append`, `Event{Before/AfterDuration, EventLevel, EventName}`, `Storage` map, `SecondaryFilePath` | `types.go:118-136` | `record.enabled`+`dir` only (`src/config.rs:44-47`) | **S1** |
| Record DB model `RecordStream` (StartTime/EndTime/Duration/Filename/Type/FilePath/StreamPath/AudioCodec/VideoCodec/RecordLevel/StorageLevel/StorageType) + `EventRecordStream` | `recoder.go:23-60` | ✗ | S1 |
| Catalog / list / delete / event list APIs | `api.go:1043-1297` | ✗ | S1 |
| Storage abstraction: local, mmap, S3, OSS, COS (`Storage` interface: CreateFile/OpenFile/Delete/Exists/GetSize/GetURL/List/Close/GetKey) | `pkg/storage/storage.go:14-101`, `pkg/storage/{local,mmap,s3,oss,cos}.go` | local FS only | S1 |
| Disk guard: `DiskMaxPercent=90`, `OverwritePercent`, `RecordFileExpireDays`, storage-management task | `plugin/mp4/index.go:22-30, 60-90` | ✗ | S2 |
| Record recovery + exception reporting (`AutoRecovery`, `Exception` table, `ExceptionPostUrl`) | `plugin/mp4/index.go`, `plugin/mp4/recovery.go`, `plugin/mp4/exception.go` | ✗ | S2 |
| HLS VOD from DB by time range + `/vod/{streamPath}.m3u8` | `plugin/hls/index.go:68-180, 224-276` | ✗ | S1 |
| HLS/MP4/FLV **download/export** (`/download/{streamPath...}`, mp4→ts, mp4→flv) | `plugin/hls/download.go`, `plugin/mp4/api.go:299`, `plugin/flv/download.go` | ✗ (only raw `/recordings/{file}`) | S2 |
| MP4 tags (index bookmarks) CRUD | `plugin/mp4/pb/mp4.proto` (`CreateTag/UpdateTag/DeleteTag/ListTag`), `plugin/mp4/pkg/tagsmodel.go` | ✗ | S3 |
| Event (alarm-driven) recording start | `plugin/mp4/api.go` `EventStart`, `EventRecordStream` | ✗ | S2 |

### A4. Snapshot service

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| Native JPEG from publisher GOP (no external process) | `plugin/snap/api.go:52-110`, `plugin/snap/pkg/transform.go` | ◐ ffmpeg subprocess over loopback RTSP (`src/snap.rs`) | **S1** |
| Watermark (text/font/color/size/offset) + time/iframe interval + save path via `onpub.transform` config | `plugin/snap/pkg/watermark.go` (9.5 KB), example config `snap.onpub.transform` | ✗ | S1 |
| Query snapshot by time (`QUERY_TIME_DELTA`), DB `SnapRecord`, batch snap, playback-batch snap from MP4, MJPEG output | `plugin/snap/api.go:110-1038` (34 KB) | ✗ | S1 |
| FFMPEG fallback + path config | `plugin/snap/index.go:15-20` (`FFMPEGPath`, `QueryTimeDelta`) | only ffmpeg | S2 |

### A5. Media processing (transcode / mix / SEI / crypto)

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| Transcode as **transform to a new stream**, `launch/close/list/exist`, `TransTwin` (`streamPath`+`target`), per-output conf, FFmpeg args, log-to-file | `plugin/transcode/api.go` (9.9 KB), `plugin/transcode/pkg/transform.go` (6.3 KB) | ◐ ffmpeg file export (`crates/m7s-plugin-transcode`), `/api/transcode` | S1 |
| Mix: multiple inputs → single stream via transform (v6 `mix`; v5 has `room` mix inside live/room? — v5 has no `mix` plugin dir) | v5: no `mix` plugin (`plugin/` list) | `/api/mix` (ffmpeg xstack to file), `crates/m7s-plugin-mix`, `src/room_mix.rs` | n/a (v6 parity item) |
| SEI: transformer, target stream, `type`, `format` json/string/base64 | `plugin/sei/api.go`, `plugin/sei/pkg/transform.go` | ◐ native SEI builder/parser (`crates/m7s-plugin-sei`, 3 KB) + one-shot inject into live | S2 |
| Crypto: HLS AES-128 + key rotation + signed URL/DRM | v5: HLS uses `llhls`/hls pkg; crypto plugin is v6 | m7s-rs: HLS AES-128 (`src/hls.rs:240+`), HMAC signed URL helpers (`crates/m7s-plugin-crypto`) | S3 |

### A6. Devices / protocols depth

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| GB28181 platform cascade (upper/lower platforms, `PlatformModel`, channels, shared channels) | `plugin/gb28181/pb/gb28181.proto` (79 RPCs), `plugin/gb28181/platform.go` (58 KB), `pkg/platformmodel.go` | ✗ | **S1** |
| GB28181 broadcast/talk (voice), wiper/auxiliary/scan/cruise/preset, download dialog with progress, record query | `plugin/gb28181/{broadcast.go,talk.go,downloaddialog.go,download_handler.go}`, protos | ✗ / subset | S1 |
| GB28181 PTZ + presets | same proto | partial (PTZ subset in crate) | S2 |
| GB28181 SIP over TCP/TLS + single-port/port-bitmap + port manager | `plugin/gb28181/{sip_listener.go,pkg/single_port.go,port_bitmap.go,registerhandler.go}` | UDP only | S2 |
| ONVIF device registry API + image profile/PTZ preset endpoints + autopull/autoadd config | `plugin/onvif/api.go` (15 KB), `plugin/onvif/device_list.go`, `device.go` (15 KB) | server+discovery+client pull, **no `/onvif/api/*` admin surface** | S1 |
| RTP/PS send/receive/forward API | `plugin/rtp/pb/rtp.proto`, `plugin/rtp/pkg/{forward,transceiver,reorder}.go` | internal only | S2 |
| HK SDK integration | `plugin/hiksdk` (HCNetSDK) | ✗ | S3 |
| Codecs H265/AV1/VP9/VP8 + Opus/ALaw/ULaw | `pkg/codec/video.go:13-21`, `pkg/codec/{h265,av1,audio}.go` | H264+AAC only | S1 (interop) |

### A7. Room / live / meeting business

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| Room = WebSocket bus + publish token binding + room stream `room/{id}` + `Verify.URL` identity hook + `Private` password + ping/pong + user list | `plugin/room/index.go:72-205` | ✗ (no WS room, no verify hook, no password) | S1 |
| Live room features (seats, mute, kick, gifts, PK, robots, chat) | v5: **no live plugin** (v6 feature) | ✔ implemented (`crates/m7s-plugin-live`, `/api/live/*`, `gift_persist` test) | n/a for v5; parity item vs v6 |
| Meeting (join/publish/mute/hand/kick/record/playback) | v5: no meeting plugin | ✔ (`crates/m7s-plugin-meeting`, `/api/meeting/*`) | n/a for v5 |
| Customer service | v5: no | ✗ (v6 only) | S3 (v6 scope) |

### A8. Cluster / cascade

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| Cascade server with DB instances, QUIC `:44944`, gRPC service, `/cascadeserver/api/{list,create,update,delete}`, `AutoRegister`, `RelayAPI` ACL | `plugin/cascade/server.go`, `clientManager.go` (35 KB), `cascade.proto` | ◐ cluster HTTP control plane + QUIC relay + failover tests; no cascade hierarchy/DB/ACL surface | S2 |
| Cascade client with multi-server master/backup (priority), auto-push to parent, pull-proxy sync interval | `plugin/cascade/client.go:17-100` | ✗ | S2 |
| Relay ACL config (`RelayAPI`) | `plugin/cascade/pkg/` | ✗ | S2 |

### A9. Operations / observability / automation

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| Hook pipeline: 15 hook types (`server_keep_alive`, `publish_start/end`, `subscribe_start/end`, `pull_start/end`, `push_start/end`, `record_start/end`, `transform_start/end`, `system_start`, `default`) with per-plugin→server→default fallback | `pkg/config/types.go:23-37`, `plugin.go:901-920`, `plugin.go:683-701, 762-781` | ✗ | **S1** |
| `Webhook` transport: URL/method/headers/timeout/retry+backoff/`SaveAlarm`/keepalive interval | `pkg/config/types.go:155-164`, `plugin.go:343-547` | ✗ | S1 |
| Alarm store + `/api/alarm/list` + `AlarmInfo` model + arming toggle | `alarm.go:8-25`, `api.go:1445-1560`, `server.go:806-822` | ✗ (`src/alerts.rs` = computed thresholds only) | S1 |
| Per-plugin Prometheus collectors + server collector | `server.go:425-443`, `prometheus.go`, `plugin/README.md:579-589` | hand-written text metrics | S2 |
| `Summary` (memory/cpu/disk/network/streams/subscribes/pulls/pushes/records/transforms) | `api.go:681-733`, `pb/global.proto:328-355` | ✗ | S2 |
| Task tree + stop/restart task (task framework) | `api.go:209-262`, `pkg/task`-style `gotask` | ✗ (no task model) | S2 |
| Log rotation plugin w/ API; `vmlog` VictoriaLogs; `MultiLogHandler` per-plugin level override | `plugin/logrotate/*`, `plugin/vmlog/*`, `plugin.go:141` | ◐ `RotatingWriter` unused by logger | S2 |
| Debug: heap/cpu graphs, task sessions history, charts, envcheck, pprof passthrough | `plugin/debug/*` (17 KB index + charts + profile + binutils + report; ~500 KB total) | ◐ JSON snapshot | S2 |
| Test plugin: declarative cases + stress push/pull + SSE logs | `plugin/test/{index,api,accept_push_task,read _task,write_task,snapshot_task}.go` | ✗ | S2 |
| MCP server (SSE) exposing 7 tools | `plugin/mcp/index.go:28-226` | ✗ | S3 |
| Crontab record plans (weekday/weekend defaults) | `plugin/crontab/{index,api,crontab,retry_watcher,init_data}.go` | ◐ interval timer | S2 |
| Config API: read file, update file, get merged, modify runtime, Formily schema | `api.go:733-1043`, `api_config.go`, `pkg/config/formily.go` | ◐ reload only | S1 |
| SPA admin from `admin.zip` (hot reload) | `server.go:196-205`, `server_http.go:130-163` | static inline `ADMIN_HTML`, `/admin-react` | S2 |

### A10. Auth / users / multi-tenancy

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| JWT login/logout/userinfo; secret from `M7S_SECRET_KEY` > `admin.secretkey` | `server_grpc.go:41-141`, `server.go:279-280` | partial: `GET /api/login`, JWT env only, no logout/userinfo | S1 |
| Users with bcrypt, roles admin/user, configured users, default `admin/admin` bootstrap | `pkg/db/user.go:9-44`, `server.go:315-377` | file-based users with roles (`src/users.rs`), MySQL option, **no bcrypt** (quick hash) | S2 |
| HTTP Basic auth + CORS | `pkg/config/http.go:44-49, 81-89` | CORS always `*`; no basic auth | S3 |
| Stream key auth `md5(key+streamPath+expire)` for pub **and sub** + `/api/secret` | `plugin.go:593-605, 843-867` | pub only (RTMP), no sub | S1 |
| Multi-tenant tokens + quotas | ✗ in v5 | ✔ `src/tenant.rs`, `/api/tenants*` | beyond v5 |
| RBAC + audit CSV | ✗ in v5 (v5 has roles only) | ✔ `src/audit.rs` 10 KB, `/api/audit`, `/api/audit/export` | beyond v5 |

### A11. Configuration system

| Capability | v5 evidence | m7s-rs | Sev |
|---|---|---|---|
| 4-layer merge (dynamic > env > file > default yaml), `MergeConfigs` global inheritance (`Publish/Subscribe/HTTP/PublicIP/LogLevel/EnableAuth/DB/Hook`) | `plugin.go:104-207`, `server.go:265-281`, `server.go:47` | single TOML, `deny_unknown_fields`, no env, no defaults file | S1 |
| Per-plugin config sections + defaults + descriptions/enums (drives Admin forms) | `pkg/config/config.go` (`desc`/`default`/`enum` tags), `formily.go` | none (8 sections, `src/config.rs:6-17`) | S1 |
| `enable:false` / `DISABLE_ALL` / `<PLUGIN>_ENABLE=false` env / `disableReason` | `plugin.go:104-120, 143-146, 277-282` | JSON disabled list + env (`src/plugins.rs:28-48`) | S2 |
| Hot reload of config | `api.go:759-768` (update file), `api.go:902-…` (modify) | `GET /api/config/reload` (HLS only, `src/http.rs:660-669`) | S2 |
| `location` regex rewrite for v4/v5 back-compat | `server.go:68`, `server_http.go:118-128` | ✗ | S3 |

---

## 4. Where m7s-rs is already **beyond** Monibuca v5

Stated so the plan does not regress them. ● = implemented with tests; ◐ = present but thin.

| # | Capability | m7s-rs evidence | v5 | v6 |
|---|---|---|---|---|
| B1 | **Multi-stage gRPC surface with TLS/mTLS/token** (16 methods: streams CRUD/Watch, plugins, room, health) | `src/grpc.rs:116-377`, `tests/grpc_{,tls,mtls,auth,context,room}.rs` | gRPC exists but as gateway internals, ~182 RPCs | closed-source |
| B2 | **RBAC + tamper-evident audit log + CSV export + gzip/multi-archive** | `src/audit.rs`, `tests/rbac_audit.rs`, `audit_concurrency.rs` | roles only, no audit | Admin dashboards (vendor) |
| B3 | **Multi-tenant isolation** (token→tenant, per-tenant max_streams/max_viewers, 429 on quota) | `src/tenant.rs`, `src/http.rs:195-207`, `tests/tenant_http.rs` | ✗ | ✗ |
| B4 | **Edition/license with offline + remote activation, seat/stream caps, cluster gating, revocation** | `src/license.rs` (7.6 KB), `src/license_server.rs`, `tests/license_*` | ✗ | "permanently free", paid services |
| B5 | **WASM plugin runtime** (load/reload/hot-watch/market/metadata/fuel+memory caps, A/V chains, attach source→sink) | `src/wasm_plugin.rs` (30 KB), `/api/wasm/*` (11 routes), `tests/wasm_http.rs` | ✗ | "experimental WASM" (vendor) |
| B6 | **Dynamic C-ABI `.dll` plugin loader** with ABI version + name handshake | `src/dynamic.rs:1-124` | compile-time only | `.so/.dylib` |
| B7 | **QUIC cluster with deterministic shard allocation + HTTP/FLV relay + failover + redirect** | `src/quic_cluster.rs`, `src/cluster.rs:63-90`, `crates/m7s-plugin-cluster`, `tests/{quic_failover,quic_relay,cluster_allocate,shard_redirect,cluster_process_failover}.rs` | cascade (hierarchical, no sharding) | cluster plugin (vendor) |
| B8 | **SSE stream-lifecycle bus** (`stream.created/removed`) + `/events` + `/api/events/stream` | `src/events.rs`, `tests/events{,_http}.rs` | SSE per-endpoint only | three-level reporting |
| B9 | **RTSP backchannel** (A/V over TCP) | `tests/rtsp_backchannel{,_video}.rs` | pull/push, no backchannel API | — |
| B10 | **GB28181 playback PS seek/pause/speed engine** | `crates/m7s-plugin-gb28181/src/ps.rs:369-470` | playback control via SIP to device | — |
| B11 | **Web SDK + player + React-ish admin bundle** | `web/sdk.js`, `web/player.html`, `web/admin/dist/App.node.js`, `tests/web_sdk.rs` | `admin.zip` SPA, hls.js embed | self-built Web SDK/player |
| B12 | **Unified connection limits/backpressure accounting** (global acquire, per-protocol limit tests) | `crates/m7s-sdk/src/connections.rs`, `tests/{connection_limit,protocol_connection_limit}.rs` | TCP/HTTP listeners only | — |
| B13 | **Live/meeting room business** (gifts, ranking by value/period, PK, robots, bot scripts, chat moderation, seats, persistence) | `crates/m7s-plugin-live` (30.7 KB), `crates/m7s-plugin-meeting`, `/api/live/*`, `/api/meeting/*`, `tests/room_http.rs`, `gift_persist.rs` | only generic room | v6 Live/Meeting |
| B14 | **Native SVC helpers** (SVC NAL header parse, layer selection) | `crates/m7s-codec/src/lib.rs` (`parse_svc_header`, `is_svc`, `svc_select_layers`) | ✗ | SVC claimed |
| B15 | **Whip/Whep per-packet TWCC + simulcast rid + layer switch** | `crates/m7s-plugin-webrtc`, `/api/webrtc/capabilities`, `docs/WEBRTC_RTCP_FORK_EVAL.md` | pion-based WHIP/WHEP, no TWCC surfaces | claimed |
| B16 | **Annex-B live endpoint** (`/api/stream/annexb/…`, `/annexb/…`) — *added in HEAD* | `src/http.rs:195-198, 1670-1699` | ✔ `server.go:292,295` | — |

---

## 5. Performance & metrics comparison (with verification status)

### 5.1 Structural comparison of the data plane

| Aspect | Monibuca v6 (documented) | m7s-rs (code) | Assessment |
|---|---|---|---|
| Ring | SPMC, `write_pos` atomic `fetch_add`, per-slot `ArcSwapOption<AVFrame>` + `version` + `sequence` + `written`; **per-track** (video 1024 / audio 64); IDR list (ArcSwap + COW, up to 16); RingReader states Init/WaitingKeyframe/Normal/CatchingUp | SPMC `RingBuffer<T>`: `write.fetch_add`, `Slot{seq, ArcSwapOption<T>}`, mask wrap, `dropped` counter; **per-stream single ring of `gop_cache*2` tags** (default 500→1000 slots); no IDR index (linear scan in `cache_snapshot`) (`src/ring.rs:14-146`, `src/stream.rs:101, 164-190`) | comparable mechanics; **v6 is per-track with IDR index, m7s-rs is one FLV-tag ring** |
| Fan-out | Per-stream `Dispatcher` + per-subscriber bounded channel (default 150), slow subscriber drops | Per-stream `Dispatcher` = `tokio::sync::broadcast` ring, capacity 150; `DispatchReader` counts `Lagged` into per-viewer + global `dropped_total` (`src/dispatcher.rs:23-107`); `DispatcherPool` shards streams by key over mpsc workers (`src/dispatcher.rs:111-160`) | functionally aligned (both O(1) publish, bounded, drop-not-block) |
| Frame model | `AVFrame`/`Sample` with codec ctx, per-track, recyclable memory (`pkg/avframe.go`, `pkg/track.go`) | `Arc<FlvTag>` (protocol-shaped) + an **unused** `MediaFrame`/`MediaRing` (`src/media.rs`, referenced only by `crates/m7s-plugin-webrtc/src/whep.rs:21`) | m7s-rs cannot transcode/mix/snap natively without FLV round-trip |
| Zero copy | Arc frames end-to-end, `net.Buffers` write paths | `Arc<FlvTag>` shared on fan-out; `HlsStream::segment` returns `Arc<Vec<u8>>` (zero-copy segment sharing); fMP4/SEI still copy | partially zero-copy |
| Locks | "lock-free" claim; IDR list uses short mutex | ring/dispatcher lock-free; `RwLock` on configs/metadata/HLS segments/`media.rs`; `active` `Mutex<HashSet>` in FLV recorder | not fully lock-free |

### 5.2 Claim vs measurement

| Metric | v6 vendor claim | m7s-rs measured (in-repo evidence) | Status |
|---|---|---|---|
| Frame write | **~100 ns** | **117.2 ns** (pooled Arc, 1 M iterations) — `docs/V6_OFFICIAL_GAP_ANALYSIS.md` §2 | m7s-rs local ✅ / v6 ⚠️ unverified |
| Frame read | ~50 ns | no direct benchmark recorded | ⚠️ missing |
| Seek IDR | ~100 ns | no IDR index → not measurable (linear scan) | ⚠️ |
| Concurrent streams | **10K+** | 10K **real RTMP** streams: `published=10000/10000`, RSS ≈ 2,131.8 MB → 2,285.7 MB, CPU ≈ 65.9 s (`docs/10K_REAL_STREAMS.md`) | m7s-rs local ✅ (RSS heavy) |
| Streams via official stress | — | official `stress.exe` push 100/500/1,000 streams OK: CPU 0.47/4.98/5.47 s, RSS 59/243/383 MiB (`docs/OFFICIAL_STRESS_100_500_1000.md`) | ✅ push side; **stress pull never spawned** (`docs/MONIBUCA_STRESS_COMPARISON.md`) |
| Concurrent viewers | 10K+ | 10K: `10000/10000` repeatedly — 16.65 s (2026-11-16), and 10,000/10,000 CPU 27.8 %/26.8 %, p99 520/255 ms, RSS 13.9/13.5 MB with 8 source IPs (2026-11-26); 5K gate `ok=5000/5000 cpu=54.19 % p99=25.52 ms mem=10.43 MB`, later runs p99 115–266 ms | m7s-rs local ✅, p99 noisy |
| 20K viewers | — | **not passed** (15,584–16,342/20,000; single-client and two-client) — `docs/ACCEPTANCE_MATRIX.md` "明确未完成" #2 | ⚠️ |
| 100K | — | not verified (needs multi-host) | ⚠️ |
| HLS segmenter | — | 20 concurrent/10 s: `ok=4054 failed=0`, rps 405.4, p50 45.3 ms, p99 109.5 ms, CPU 13.6 %, RSS 8.6 MB | ✅ |
| RTMP ingest | — | 20 streams CPU 2.87 %/41.9 MB; 100 CPU 20.35 %/175.6 MB; 200 CPU 12.1 %/340.8 MB | ✅/⚠️ (200 sample window short) |
| Plugins | 25+/26 | 31 crates; `/api/plugins` lists 26 pseudo-entries; ~9 plugin crates <1 KB | ⚠️ quantity ≠ depth |
| Protocols | 8+ | RTMP(+TLS), HTTP-FLV, HLS(TS+fMP4+LL+AES), RTSP(TCP/UDP/Digest/multicast/backchannel/pull), WHEP/WHIP, SRT, WebTransport, GB28181, ONVIF | ✅ breadth; depth gaps in §3 |

### 5.3 Metrics/observability parity

- Monibuca: `/api/metrics` Prometheus with a **server collector + auto-registered plugin collectors** (`server.go:425-443`; any plugin implementing `prometheus.Collector` is registered at `:430-432`), plus `Summary`, plus 4 SSE feeds (summary / position / video-track / audio-track), plus task tree. → m7s-rs: 8 hand-written metrics (`m7s_streams`, `m7s_subscribers`, `m7s_active_connections`, `m7s_max_connections`, `m7s_stream_bytes{key}`, `m7s_stream_subscribers{key}`, `m7s_dispatch_dropped_total`) + `/api/alerts` thresholds + SSE `/events`.
- **Missing metric families** for business parity: per-stream codec/bps/fps/gop, per-subscriber delay/state, pull/push/record/transform counts, CPU/mem/disk/network, per-plugin metrics, alarm counters.

### 5.4 Honest verdict on "v6 parity"

- Write-side latency: **same order of magnitude**, m7s-rs measured, v6 unverified.
- Capacity: m7s-rs has credible 10K-stream/10K-viewer evidence on one Windows host; v6's 10K+ is vendor text. **No same-machine head-to-head exists** — the repo itself records that the official stress pull driver failed to spawn, so v6 numbers cannot be used as a hard acceptance bar.
- Architecture: v6 documents per-track rings + IDR index + ArcSwap; m7s-rs has per-stream FLV-tag ring + per-stream Dispatcher (which v5 lacked). Moving to per-track rings is a **prerequisite** for real business parity (pause/seek/bufferTime/snap/transcode natively), not just a perf item.

---

## 6. Prioritized implementation plan

Sizing: engineering days for one engineer familiar with the codebase (D). Each work package is independently shippable, has a test artifact, and does **not** require touching another package's files (write scopes disjoint).

### P0 — unblock v5 business scenarios (≈ 60–75 D)

#### P0-1 · HTTP method + v5 REST contract layer (10 D) — **everything else depends on this**
- **Scope**: in `src/http.rs`, replace the GET-only gate (`:108`) with a method-aware router: `(method, path) → handler`; parse `Content-Type: application/json` bodies with size cap; support `POST/PUT/DELETE/PATCH`; add a small `%2F`-safe path-param extractor; keep the existing streaming branches (FLV/HLS/fMP4/annexb) method-GET.
- **Also**: response envelope parity (`{code,message,data}`), `Location` header on WHIP/WHEP create, `405` with `Allow` header.
- **Acceptance (testable)**:
  1. `tests/api_methods.rs`: `POST /api/login` with JSON body → `200 {code:0,token,role}`; `GET` → `405` + `Allow: POST`.
  2. `POST /api/stream/stop/live/x` (path with `**` semantics) → `200 {code:0}`; `DELETE /api/record/mp4/delete/live/x` reaches handler.
  3. Unchanged: existing 78 tests pass; `/flv/*` still GET.
  4. Body > 1 MiB rejected `413`.
- **Files**: `src/http.rs` only (+ new `src/api/mod.rs` optional, new test file).

#### P0-2 · Publisher/Subscriber core semantics (12 D)
- **Scope**: introduce `PublisherState` + per-stream `PublishConfig`/`SubscribeConfig` in `src/stream.rs` (or new `src/pubsub.rs`): `MaxCount`, `KickExist`/takeover, `PublishTimeout`, `IdleTimeout`, `DelayCloseTimeout`, `WaitCloseTimeout`, `PauseTimeout`, `BufferTime`, `PubAudio/PubVideo`, `SubAudio/SubVideo`, `IFrameOnly`, `WaitTrack`, `Speed`.
- **Also**: `Publisher::pause/resume`, `seek(ts)`, `position`, and `Publisher/Subscriber` objects exposed through `TagStream` (so APIs in P0-3 can report them).
- **Acceptance**:
  1. `tests/pubsub_semantics.rs`: second publisher without `KickExist` → `409`; with `KickExist` → old publisher terminated, subscribers transferred (simulate with two RTMP clients, assert old `publish` task ends and new stream keeps same key + subscriber count preserved).
  2. Publish idle > `publish_timeout` with no tracks → stream removed and `/api/streams` reflects it.
  3. Viewer with `iframonly=1` receives only keyframe video tags (unit test on the dispatch filter).
  4. `pause` freezes `cache_snapshot` timestamps; `resume` continues; `PauseTimeout` then closes the publisher.
- **Files**: `src/stream.rs`, new `src/pubsub.rs`, `crates/m7s-plugin-rtmp/src/server.rs` (call site), `src/http_flv.rs` (sub config).

#### P0-3 · Stream control & introspection API (8 D)
- **Scope**: `/api/stream/list` (paged, v5 `StreamInfo` fields), `/api/stream/info/{path}`, `/api/subscribers/{path}`, `/api/stream/stop/{path}`, `/api/subscribe/stop/{id}`, `/api/stream/pause|resume|speed|seek/{path}`, `/api/stream/alias` (+list), `/api/stream/waitlist`, `/api/task/*` (minimal: list/stop of publishers/subscribers/recorders).
- Accept both v5 paths **and** current `/api/streams`; keep the old JSON for back-compat.
- **Acceptance**:
  1. `tests/api_stream_control.rs`: `/api/stream/info/live/x` returns `path,state,pluginName,type,isPaused,gop,speed,bufferTime,audioTrack{codec,bps,fps,sampleRate,channels},videoTrack{codec,bps,fps,width,height,gop},subscribers,startTime,recording[]` — assert all keys present for a live H.264/AAC publisher (codec via SPS/ASC parse reused from `crates/m7s-codec`).
  2. `/api/stream/pause/live/x` → `isPaused=true` for 3 s; resume → false.
  3. `/api/subscribers/live/x` lists the FLV viewer with `remoteAddr`, `startTime`, `bufferTime`.
  4. Alias: `POST /api/stream/alias {streamPath,alias}` then `/flv/{alias}.flv` plays; `autoRemove` removes alias when publisher dies.
- **Files**: `src/http.rs`, `src/alias.rs` (new), `src/stream.rs`.

#### P0-4 · Recording subsystem (18 D) — highest business value
- **Scope** (new `src/record/` module):
  1. `RecordJob` with `start/stop`, `fragment`, `append`, `type ∈ {flv,mp4,fmp4,hls}`, `mode ∈ {auto,event}`, `filePath` template (`$0`, date/hour vars), `storage` selection, `RealTime`.
  2. Native MP4/fMP4 muxer reused from existing `src/fmp4.rs` + a real MP4 box writer (or extend `m7s-plugin-mp4` to mux in-process from the ring — **no ffmpeg, no RTSP loopback**), fragmented file rollover.
  3. SQLite tables `record_stream` (v5 columns from `recoder.go:43-59`) and `record_event_stream` in `src/meta_db.rs`; indexes on `(stream_path,start_time)`.
  4. APIs: `/api/record/list`, `/api/record/{type}/list/{streamPath}`, `/api/record/{type}/catalog`, `/api/record/{type}/delete/{streamPath}`, `/api/record/{type}/event/list/{streamPath}`, `/mp4/api/start|stop/{streamPath}`, `/flv/api/start|stop`, `/hls/api/record/start|stop`, `/api/record/{type}/download/{id}`.
  5. Storage trait `Storage` (CreateFile/OpenFile/Delete/Exists/GetSize/GetURL/List/Close) with `local` + `mmap` backends first, `s3`/`oss`/`cos` behind features.
- **Acceptance**:
  1. `tests/record_api.rs`: start mp4 record on live stream → stop after 3 s → `/api/record/mp4/list/live/x` returns 1 row with `duration>0`, `videoCodec=h264`, `audioCodec=aac`; `ffprobe` (if available) or an in-repo MP4 box parser validates `moov`; file playable via `/api/record/mp4/download/{id}`.
  2. Fragment: `fragment=2s`, run 7 s → exactly 3-4 files, each a valid MP4; DB rows count matches; catalog groups them.
  3. Delete by id and by time range removes files + rows; `catalog` empty after.
  4. Kill/restart: unfinished rows have `endTime` set and file still parses (recovery).
  5. HLS record (`type=hls`) writes TS segments + m3u8 and `/hls/{stream}.m3u8?start=&end=` serves a VOD playlist from DB.
- **Depends**: P0-2 (subscriber config), P0-1.

#### P0-5 · Pull/Push proxy subsystem + device API (15 D)
- **Scope**: new `src/proxy.rs`: `PullProxy`/`PushProxy` structs mirroring `pull_proxy.go:34-84` (`pullOnStart`, `audio`, `stopOnIdle`, `checkInterval`, `readTimeout`, `status`, `rtt`, `parentId`, `record{}`, `retry`), background supervisor task, DB tables, event wiring (`on_publish`/`on_subscribe`), and APIs `/api/proxy/pull/{list,add,update,remove}`, `/api/proxy/push/{list,add,update,remove}`, aliases `/api/device/*`.
- Integrate existing `src/rtsp_pull.rs` / `src/onvif_pull.rs` / RTMP pull as pluggable protocols; add `rtt` via periodic probe; `stopOnIdle` stops after last viewer leaves.
- **Acceptance**:
  1. `tests/proxy_api.rs`: add RTSP pull proxy pointing at an in-test RTSP server → status transitions `offline→pulling→online`; `/api/proxy/pull/list` shows `status`, `rtt>0`, `streamPath`; `/flv/{streamPath}.flv` has media.
  2. `stopOnIdle=true`: after last viewer disconnects, within `checkInterval*2` status → `online(no pull)`/`offline` and pull task stopped (assert via API + stream removal).
  3. Restart server → proxies reload from DB and `pullOnStart` pulls automatically.
  4. `maxRetry=2`, bad URL → exactly 3 attempts, status `offline`, log/attempt counter exposed.
- **Depends**: P0-1.

#### P0-6 · On-demand pull / on-publish automation / location rewrite (7 D)
- **Scope**: config maps `onsub.pull` (regex → URL template with `$n`), `onpub.push|record|transform` (regex maps), `location` rewrite; trigger from every subscribe path (FLV/HLS/RTSP/RTMP-play/WHEP/iOS-annexb) exactly as `plugin.go:607-649, 550-591`.
- **Acceptance**:
  1. `tests/ondemand_pull.rs`: config `onsub.pull."^live/.+$" = "rtsp://in-test/live/$0"`; `GET /flv/live/cam1.flv` with no publisher → stream is pulled and media flows (assert bytes > threshold).
  2. `onpub.record."^live/.+$"` starts a record job automatically; `/api/record/list` shows it.
  3. `location."^/hdl/(.*)" = "/flv/$1"` → `/hdl/live/x.flv` plays.
- **Depends**: P0-5.

#### P0-7 · Hooks / webhooks / alarms / arming (9 D)
- **Scope**: `HookType` enum (15 values), per-plugin→server→default fallback (`plugin.go:901-920`), `Webhook` worker with retry/backoff/headers/timeout/`saveAlarm`/`interval` (`plugin.go:343-547`), `AlarmInfo` table + `/api/alarm/list` (`api.go:1445-1560`), `Armed` toggle `/api/arming/set`, emit hooks at publish/subscribe/pull/push/record/transform/system start/end.
- **Acceptance**:
  1. `tests/hooks.rs`: spin a local HTTP sink; publish → exactly one `publish_start` POST with `{alarmName,alarmType:0x10017,streamPath,serverInfo}` and one `publish_end` on stop (`0x10016`); retry on 500 with the configured backoff; `saveAlarm=true` writes a row to `alarm_info`.
  2. `/api/alarm/list?streamPath=&range=` returns it; `/api/arming/set {armed:false}` suppresses webhooks (assert sink count unchanged).
  3. `server_keep_alive` interval fires every N s.
- **Depends**: P0-3 (lifecycle events), P0-4 (record hooks).

#### P0-8 · Stream/subscribe authorization (6 D)
- **Scope**: v5 md5 scheme `md5(key+streamPath+expire)`, `EnableAuth` per plugin, `/api/secret/{type}/{streamPath}`, auth callback hooks (`OnAuthPub`/`OnAuthSub`), viewer auth on FLV/HLS/WHEP/RTSP/RTMP-play.
- **Acceptance**:
  1. `tests/stream_auth.rs`: with `enable_auth=true`, `/flv/live/x.flv` without `secret/expire` → `403`; signed URL from `/api/secret/subscribe/live/x?expire=<hex>` → `200`; expired secret → `403`.
  2. Publish: `rtmp://…/live/x?key=&secret=&expire=` mismatch → publish rejected; `KickExist` (P0-2) still works.
  3. JWT-protected admin API unchanged; `/api/auth/{login,logout,userinfo}` present.
- **Depends**: P0-1.

#### P0-9 · Config system v5-compatible (8 D)
- **Scope**: layered config: built-in defaults → optional `default.yaml` → user file → env (`<PLUGIN>_<KEY>` and `<PLUGIN>_ENABLE=false`) → runtime overrides; per-plugin sections matching v5 names (`flv`, `rtsp`, `mp4`, `snap`, `rtmp`, `hls`, `webrtc`, `srt`, `gb28181`, `onvif`, `room`, `global`); config APIs `/api/config/file`, `/api/config/file/update`, `/api/config/get/{name}`, `/api/config/modify`, `/api/config/json/{name}`, `/api/config/yaml/all`.
- **Acceptance**:
  1. `tests/config_api.rs`: `GET /api/config/file` returns current YAML+modified+merged; `POST /api/config/file/update` then reload changes `hls.segment_secs` at runtime (assert behavior change); invalid YAML → `400` and old config retained.
  2. env `FLV_ENABLE=false` disables FLV endpoints with `disableReason` visible in `/api/plugins`.
  3. Unknown key in plugin section is *warned and ignored*, not fatal (v5 behaviour) — assert server still starts.
- **Depends**: P0-1.

**P0 exits**: an operator can push RTMP, watch FLV/HLS/RTSP, record to MP4/FLV with DB catalog, snapshot natively, add camera pull proxies that persist and recover, control streams, receive webhooks, and be protected by signed URLs — all through v5-shaped HTTP routes.

### P1 — v5 feature depth (≈ 95–115 D)

| ID | Package | Scope | Acceptance (testable) | D |
|---|---|---|---|---|
| P1-1 | **Per-track media model** | Replace single FLV ring with per-track rings (`video` default 1024/`audio` 64 slots), IDR index (ArcSwap+COW), `MediaFrame{track,seq,ts,keyframe,Arc<[u8]>}` used by all egress | unit bench: write <150 ns, read <100 ns, seek-to-IDR <200 ns; `tests/per_track.rs`: audio/video cursors independent; HLS/FLV output unchanged (golden compare) | 15 |
| P1-2 | **Native MP4/fMP4 mux+demux** | in-process MP4 writer (boxes: ftyp/moov/mdat/stbl family) + fMP4, demux for VOD; replace ffmpeg path in `m7s-plugin-mp4` | recorded file parses with in-repo demuxer, `moov` before `mdat` for fast start; VOD `/flv/api/vod` playback from file | 12 |
| P1-3 | **Native snapshot** | JPEG encoder (or tiny `jpeg-encoder` dep) from IDR + watermark (text/font/color/offset), per-stream timer (`timeinterval`/`iframeinterval`), batch snap by time range, MJPEG endpoint, snapshot DB + `/snap/api/query` | `tests/snap_native.rs`: no ffmpeg process spawned (assert via process count / env `M7S_FFMPEG=/bin/false` still works), JPEG magic + dimensions, watermark pixel sample, batch produces N files, query by time returns rows | 12 |
| P1-4 | **Transcode transform** | `launch/close/list/exist` with `TransTwin{streamPath,target}`; FFmpeg child with progress parsing, restart on failure, output **into a new stream** (not a file) | `tests/transcode_api.rs`: launch → `/api/stream/list` shows derived stream → close removes it; bad args → `400` with log path | 8 |
| P1-5 | **SEI transform** | transformer insert (type/format json|string|base64) into `targetStreamPath`; multi-SEI; H265 SEI | `tests/sei_transform.rs`: view target stream's FLV video tag contains SEI NAL with payload; base64 and json forms | 5 |
| P1-6 | **HLS VOD + download/export + `/llhls/`** | `/hls/{stream}.m3u8?start=&end=` from DB, `/vod/{streamPath}.m3u8`, `/llhls/{streamPath}/index.m3u8`, `/download/{streamPath}` (mp4↔ts↔flv), hls.js embed | `tests/hls_vod.rs`: playlist has `#EXT-X-ENDLIST`, segment URLs 200; download produces playable file; `/llhls/` serves a playlist with `PART` tags | 12 |
| P1-7 | **GB28181 depth** | platforms/cascade, groups, channels, PTZ full+presets+cruise+scan+wiper+auxiliary, broadcast/talk (RTP PCM), download dialog + progress, record query, SIP TCP/TLS, port bitmap/single-port | `tests/gb28181_api.rs` (SIP mock): 30+ route smoke; PTZ control message content asserted; platform register/cascade flow; download progress reaches 100 % with fixture PS | 25 |
| P1-8 | **ONVIF depth** | `/onvif/api/*` 14 routes, device registry DB, image profile set, PTZ presets, status, capability, autopull/autoadd with interface→credential map | `tests/onvif_api.rs` (mock camera): list/add/delete/pull/close/status; setImageProfile round-trips; autoadd adds discovered device to registry | 10 |
| P1-9 | **Cascade (hierarchical)** | server instance DB + ACL, gRPC/QUIC protocol parity, client multi-server priority/failover, `AutoPush`, pull-proxy sync | `tests/cascade.rs`: 2-node up/down; lower node publishes → upper node can play; kill upper, client fails over to backup within priority order | 12 |
| P1-10 | **Debug/logrotate/test/report plugins** | heap/cpu snapshots, task session history, charts data API, envcheck; logrotate wired to logger + `/logrotate/api/list|get`; test case runner + stress push/pull API + SSE; report counters | `tests/ops_api.rs`: `/debug/api/heap` JSON, `/logrotate/api/list` includes file, `/test/api/cases` + execute returns status transitions, `/report` counters increase | 15 |
| P1-11 | **Crontab record plans** | `RecordPlan`/`RecordPlanStream` models, weekday/weekend defaults, `/plan/api/*`, `/planstream/api/*`, `/plan/api/parse/{plan}`, `/crontab/api/status`, retry watcher | `tests/crontab.rs`: create plan covering "now" → recording starts within tick, stops at plan end; parse returns correct windows across DST/timezone cases | 8 |
| P1-12 | **Room plugin parity** | WS room endpoint `/{roomId}/{userId}`, `Private` password, `Verify.URL` hook, room stream `room/{id}` broadcast events, ping/pong, token binding on publish | `tests/room_ws.rs`: ws client joins, receives `joined`+`userList`; another user's `msg` broadcast; wrong password → 403; verify hook 200/403 respected | 10 |

### P2 — breadth, ecosystem, v6-facing (≈ 55–70 D)

| ID | Package | Scope | Acceptance | D |
|---|---|---|---|---|
| P2-1 | H265/AV1/VP9/VP8 + Opus/ALaw/ULaw | codec contexts, FLV/TS/RTP mappings, SPS/VPS parse, WebRTC H265 codec preference | round-trip tests per codec; RTMP H265 publish over `enhanced-rtmp`; TS mux H265 | 15 |
| P2-2 | MCP server | SSE `/sse` + `/message` with tools (sysinfo/summary/stream list/info/config/snapshot) | `tests/mcp.rs`: initialize + tools/list + call `getStreamList` | 5 |
| P2-3 | Preview UI + admin SPA | stream list page, player page, embedded hls.js; serve built SPA from disk with hot reload | browser-less smoke: index contains player; assets 200 | 8 |
| P2-4 | VMLog / VictoriaLogs-style log query | embedded log storage + query API | ingest+query roundtrip | 8 |
| P2-5 | Formily config schema | derive JSON schema from config metadata for Admin forms | `/api/config/formily/{name}` returns properties tree | 6 |
| P2-6 | Multi-host capacity | 20K→100K viewers (sharded relay, multi-client bench harness), connection ceiling tuning | 20K pass on one host; 100K documented as multi-host only | 8 |
| P2-7 | WebSocket-FLV | `Upgrade` on `/flv/*` per v5 (`subscriber.CheckWebSocket`) | `tests/ws_flv.rs`: WS binary frames = FLV tags | 4 |
| P2-8 | Customer-service plugin | v6 parity: 1v1 sessions, agent queue, audio mix, satisfaction | API + state tests | 10 |
| P2-9 | hiksdk | vendor SDK integration (Windows/Linux) | build-tagged; device list/pull | 6 |

### 6.1 Dependency order

```
P0-1 (HTTP methods)
 ├─ P0-3 (stream control) ─┬─ P0-7 (hooks/alarms)
 ├─ P0-8 (stream auth)     │
 ├─ P0-9 (config)          │
 ├─ P0-2 (pubsub) ─────────┴─ P0-4 (record) ─┬─ P1-6 (HLS VOD/download)
 │                                             └─ P1-11 (crontab)
 └─ P0-5 (proxies) ── P0-6 (ondemand pull)
P1-1 (per-track) → P1-2 (mp4) / P1-3 (snap) / P1-4 (transcode) / P1-5 (SEI)
```

### 6.2 Definition of done (per package)

1. New integration test (in `tests/`) that fails before and passes after, driven only through public HTTP/RTMP/RTSP surface.
2. `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` green; no `unwrap()` on request paths (map to `{code,message}`).
3. Route documented in `docs/ACCEPTANCE_MATRIX.md` with PASS/PARTIAL and the test name.
4. No new hard-coded ports; new listeners take config (`config.rs`), no `0.0.0.0:808x` literals in `main.rs`.
5. Backward compatibility: existing m7s-rs routes keep working (add v5 aliases, don't rename).

### 6.3 Test strategy for the whole programme

- **Contract tests**: golden JSON per v5 RPC (`pb/global.proto` message fields) — this is the only credible "1:1".
- **Protocol rehearse**: extend `scripts/` with FFmpeg/OBS/VLC smoke per protocol (v5 uses `mock.py`; m7s-rs already has `scripts/accept_*.ps1`).
- **Perf gate**: keep `scripts/perf_gate.ps1`; add `record`/`snap` overhead gates and a per-track ring microbench (`ring_write_ns`, `ring_read_ns`, `seek_idr_ns`) so P1-1 can be checked against the v6 documented ~100/50/100 ns.
- **Leak gate**: 1 h soak with record+snap+FFmpeg child processes cycling; RSS delta < 5 %.

---

## 7. Open questions / explicitly unverified

1. **v6 numbers** (~100 ns, 10K+ streams, 10K+ subscribers) are vendor claims; no same-machine reproduction exists in this repo. Treat as *stretch* targets, not acceptance.
2. **Whether m7s-rs really passes 20K viewers on a clean Linux host** is unknown (Windows client/port limits suspected; `docs/ACCEPTANCE_MATRIX.md` states 20K single client limited).
3. **v5 `RedirectAdvisor` implementation** is not in the v5 tree (interface + consumers only: `server_http.go:16-80`, `plugin/rtsp/server.go:121-122`) — likely an enterprise plugin. m7s-rs's shard redirect is **not** equivalent.
4. **RTMPS/WHIP/WHEP production interop** with real browsers/hardware is marked "待联调" in `docs/ACCEPTANCE_MATRIX.md`.
5. **GB28181/ONVIF real-device behaviour** unverified (mock/unit only).
6. **Realtime-ness of m7s-rs FFmpeg-based MP4** (does it drop frames when the child stalls?) — not measured.
7. Monibuca's `hiksdk`, `vmlog`, `mcp` depend on vendor/3rd-party stacks; business necessity should be confirmed before porting (my P2 ranking assumes optional).
8. m7s-rs's `26 plugins` mapping (`src/plugins.rs:63-94`) must be reconciled with the 31 crates before claiming parity; currently `/api/plugins` misdescribes the binary.

---

## Appendix A · Monibuca v5 route inventory (source of record)

| Group | Count | Route prefixes | Source |
|---|---:|---|---|
| global API (grpc-gateway) | 46 | `/api/{sysinfo,summary,shutdown,restart,plugins/disabled,task/*,stream/*,subscribers,audiotrack/*,videotrack/*,subscribe/*,config/*,arming/*,proxy/*,device/*,record/*,transform/list,alarm/list,stream/pull}` | `pb/global.proto:10-277` |
| auth API | 3 | `/api/auth/{login,logout,userinfo}` | `pb/auth.proto:47-65` |
| core raw handlers | 6 + 2 | `/api/config/json/{name}`, `/api/config/yaml/all`, `/api/stream/annexb/…`, `/api/videotrack/sse/…`, `/api/audiotrack/sse/…`, `/annexb/…`, `/api/storage/schemas`, `/api/metrics`, `/api/secret/{type}/{streamPath...}` | `server.go:289-297`, `server.go:443`, `plugin.go:843` |
| gb28181 | 79 | `/gb28181/api/*` (devices, channels, groups, platforms, ptz, preset, cruise, scan, wiper, auxiliary, broadcast, recording, playback/*, records, download, alarms, snap, testsip, server/config) | `plugin/gb28181/pb/gb28181.proto` |
| crontab | 10 | `/plan/api/*`, `/planstream/api/*`, `/crontab/api/status` | `plugin/crontab/pb/crontab.proto` |
| mp4 | 10 + 4 raw | `/mp4/api/*`, `/mp4/download/…`, `/mp4/extract/{compressed,gop}/…`, `/mp4/snap/…` | `plugin/mp4/pb/mp4.proto`, `plugin/mp4/index.go:52-58` |
| debug | 6 + raw | `/debug/api/{heap,heap/graph,cpu,cpu/graph,task/{sessionId},session/list}` + `/debug/{pprof,charts,grf,envcheck}` | `plugin/debug/pb/debug.proto`, reflection |
| test | 7 | `/test/api/{cases,cases/execute,stress/push/…,stress/pull/…,stress/count,stress/stop/*}` | `plugin/test/pb/test.proto` |
| transcode | 4 | `/transcode/api/{launch,close,list,exist}` | `plugin/transcode/pb/transcode.proto` |
| flv | 5 + raw | `/flv/api/{list,catalog,delete,start,stop}/…` | `plugin/flv/pb/flv.proto` |
| hls | 4 raw + own plugin | `/hls/...`, `/llhls/{streamPath}/index.m3u8`, `/hls/vod/…`, `/hls/download/…`, `/hls/api/record/{start,stop}` | `plugin/hls/index.go:59-66`, `plugin/hls/llhls.go:24-75` |
| rtmp | 1 | `/rtmp/api/push/{streamPath=**}` | `plugin/rtmp/pb/rtmp.proto` |
| rtsp | 1 | `/rtsp/api/playback/speed/{streamPath=**}` | `plugin/rtsp/pb/rtsp.proto` |
| rtp | 3 + raw | `/rtp/{receive/ps,send/ps,forward}`, `/rtp/replay/ps/{streamPath...}` | `plugin/rtp/pb/rtp.proto`, `plugin/rtp/index.go:36-40` |
| sei | 1 | `/sei/api/insert/{streamPath=**}` | `plugin/sei/pb/sei.proto` |
| cascade server | 4 | `/cascadeserver/api/{list,create,update,delete}` | `plugin/cascade/pb/cascade.proto` |
| logrotate | 2 | `/logrotate/api/{list,get/{fileName=**}}` | `plugin/logrotate/pb/logrotate.proto` |
| onvif | 14 raw | `/onvif/api/{list,adddevice,deldevice,pull,close,status,capability,imageProfile,setImageProfile,ptzPreset,setPtzPreset,gotoPtzPreset,removePtzPreset,ptz}` | `plugin/onvif/api.go` |
| webrtc | 3 raw | `/webrtc/{push,play}/{streamPath...}`, `/webrtc/test/{name}` | `plugin/webrtc/index.go:78-84` |
| webtransport | 2 raw + 1 | `/webtransport/{play,push}/` (own TLS server), `/webtransport/test/{name}` | `plugin/webtransport/index.go:37-45,67-141` |
| snap | 1 raw | `/snap/{streamPath...}` | `plugin/snap/api.go:1038-…` |
| room | 1 raw (WS) | `/{roomId}/{userId}` | `plugin/room/index.go:126-205` |
| mcp | 2 raw | `/mcp/sse`, `/mcp/message` | `plugin/mcp/index.go:218-225` |
| preview | 1 raw | `/preview/` UI | `plugin/preview/index.go:25-61` |
| vmlog | 1 raw | `/vmlog/…` (VictoriaLogs API proxy) | `plugin/vmlog/index.go:72-75` |
| **total gRPC RPCs** | **182** | 46 + 3 + 133 | proto files |

## Appendix B · m7s-rs surface inventory (HEAD `005b09d`)

- **Main HTTP port** (125 unique path literals in `src/http.rs`; 91 `/api*`): streaming `/flv/{app}/{name}.flv`, `/hls/{app}/{name}/{file}` (`index.m3u8`,`master.m3u8`,`seg-N.ts`,`key.bin`), `/fmp4/{app}/{name}/{file}` (`index.m3u8`,`init.mp4`,`av_init.mp4`,`aud_init.mp4`,`av-N.m4s`,`aud-N.m4s`,`part-i-j.m4s`,`seg-N.m4s`,`key.bin`), `/api/stream/annexb/…`, `/annexb/…`, `/recordings/{file}`, `/events`, `/health`, `/healthz`, `/metrics`, `/debug/pprof`, `/dashboard`, `/admin`, `/admin-react`, `/player`, `/sdk.js`, `/cluster/api/*` (5), and the API groups: streams/system/admin/plugins/auth/users/audit/tenant/license/alert/db/config/record/snap/mix/transcode/sei/onvif/rtsp/srt/webtransport/wasm/live/meeting/dynamic.
- **Separate listeners**: WHEP `:8081` (`POST /whep/…` only), WHIP `:8082` (`POST /whip/…` only), ONVIF `:8083`, WebTransport `:4443`, SRT `:9000`, gRPC `:50051` (16 methods).
- **Test coverage**: 78 files under `tests/` + unit tests in every module.

## Appendix C · Key evidence index

**Monibuca v5**
- Plugin engine/hooks: `plugin.go:44-100` (meta+interfaces), `:104-207` (init/config/listeners/grpc/RegisterHandler), `:343-547` (webhook worker), `:550-591` (onPublish automation), `:593-605` (md5 auth), `:607-649` (onSubscribe pull), `:651-714` (Publish incl. takeover), `:720-783` (Subscribe), `:824-902` (route auto-registration), `:901-920` (hook fallback).
- Server: `server.go:47` (MergeConfigs), `:59-137` (ServerConfig + managers), `:265-297` (config merge + core handlers), `:311` (auto-migrate), `:381-443` (HTTP/gRPC/prometheus), `:493-590` (proxy init), `:775-822` (GetPublisher/OnPublish/OnSubscribe/storage).
- Config model: `pkg/config/types.go:23-182`; HTTP: `pkg/config/http.go:15-91`.
- Data plane: `publisher.go:19-27, 98-119, 136-156, 158-219, 687-723`; `subscriber.go:44-141`; `alias.go:14-123`; `wait_stream.go`.
- Recording/storage: `recoder.go:15-205`; `pkg/storage/storage.go:14-101`; `alarm.go:8-25`.
- Pull/push proxies: `pull_proxy.go:24-120`; `push_proxy.go`.
- APIs: `api.go` (as cited per row), `alias.go:86-…`, `pb/global.proto`, `pb/auth.proto`.
- Plugins: `plugin/hls/{index.go,llhls.go}`, `plugin/mp4/index.go`, `plugin/snap/api.go`, `plugin/webrtc/{index.go,api.go}`, `plugin/gb28181/pb/gb28181.proto`, `plugin/onvif/api.go`, `plugin/cascade/{server.go,client.go}`, `plugin/crontab/index.go`, `plugin/room/index.go`, `plugin/mcp/index.go`, `plugin/preview/index.go`, `plugin/test/index.go`, `plugin/debug/index.go`, `plugin/logrotate/index.go`, `plugin/vmlog/index.go`.
- Codecs: `pkg/codec/video.go:13-21`, `pkg/codec/{h265,av1,audio}.go`.

**m7s-rs**
- Contract: `src/http.rs:108` (GET-only), `:117-192` (auth/roles), `:200-421` (streaming routes), `:445-1367` (API match), `:1371-1435` (path parsers + HLS), `:1670-1699` (annexb).
- Data plane: `src/ring.rs:14-168`; `src/dispatcher.rs:23-160`; `src/stream.rs:62-262`; `src/media.rs` (unused); `src/hls.rs`; `src/fmp4.rs`; `src/http_flv.rs`.
- Business: `src/record.rs`, `src/recording.rs`, `src/mp4.rs`, `src/snap.rs`, `src/transcode.rs`, `src/room_mix.rs`, `src/rtsp_pull.rs`, `src/onvif_pull.rs`, `src/cluster.rs`, `src/quic_cluster.rs`, `src/dynamic.rs`, `src/wasm_plugin.rs`, `src/license.rs`, `src/audit.rs`, `src/tenant.rs`, `src/events.rs`, `src/alerts.rs`, `src/grpc.rs`, `src/plugins.rs`, `src/config.rs`, `src/main.rs`.
- Plugin crates: `crates/m7s-plugin-*` (notably `mp4`,`snap`,`transcode`,`mix`,`crontab`,`logrotate`,`report`,`debug`,`test` are thin/stubs; `live`,`meeting`,`gb28181`,`onvif`,`rtsp`,`webrtc`,`srt`,`webtransport`,`hls`,`cluster` are substantive).
- Measurements: `docs/{LOAD_TEST,10K_REAL_STREAMS,OFFICIAL_STRESS_100_500_1000,MONIBUCA_STRESS_COMPARISON,V6_OFFICIAL_GAP_ANALYSIS,ACCEPTANCE_MATRIX,PROTOCOL_MATRIX}.md`.
