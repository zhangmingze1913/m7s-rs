# P3 WebRTC / WHEP

## Endpoint

```text
POST /whep/<app>/<name>
port 8081
body: SDP offer
response: 201 + SDP answer
```

## Verified browser playback

Client: Chrome for Testing 157, headless, `ontrack` + video element.

Result:

```text
HTTP 201
TRACK video
ICE connected
PC connected
RTP video packets=1611 bytes=428864
VIDEO 320x240 frames=446
FINAL ice=connected pc=connected track=1
```

This proves:

- WHEP SDP offer/answer;
- ICE/DTLS/SRTP;
- H.264 RTP delivery;
- browser-side H.264 decode to 320x240;
- 446 decoded frames.

## Implementation notes

- Track must be added **before** `set_remote_description`; otherwise the
  packetizer is not bound and `write_sample` silently does no-op.
- H.264 `sdp_fmtp_line` should include `packetization-mode=1` and
  `sprop-parameter-sets`.
- Keyframes should carry SPS/PPS in Annex B before the IDR.
- The server sends the cached GOP only after ICE is connected.

## Re-run

```powershell
# terminal 1
.\target\debug\m7s-rs.exe --config config\server.toml

# terminal 2
.\node_modules\ffmpeg-static\ffmpeg.exe -re `
  -f lavfi -i testsrc=size=320x240:rate=25 -t 25 `
  -g 25 -keyint_min 25 -c:v libx264 -preset ultrafast -tune zerolatency `
  -pix_fmt yuv420p -f flv rtmp://127.0.0.1:1935/live/ff

# terminal 3
node tools\whep_check.js
```

## Not yet covered

- audio track;
- WHIP ingest;
- TURN / public-network ICE;
- non-loopback candidate selection.

## A/V playback (split sessions)

The current webrtc-rs path with one video transceiver and one audio transceiver
in the same PeerConnection still leaves the video track at 0 frames. A working
A/V path is to open two WHEP sessions:

- video-only offer: H.264 320x240;
- audio-only offer: PCMU (AAC is transcoded by ffmpeg to 8 kHz mono).

Chrome result:

```text
VIDEO HTTP 201
VIDEO TRACK
AUDIO HTTP 201
AUDIO TRACK
VIDEO 320x240 frames=175
AUDIO ready=4 time=8.938
FINAL v=connected a=connected
```

Test page: `tools/whep_av_split.html`.

The single-session A/V limitation remains open.
## WHIP ingest

`POST /whip/<app>/<name>` on port 8082 with an SDP offer.

- receives H.264 RTP;
- `rtp::codecs::h264::H264Packet` with `is_avc = true`;
- SPS/PPS -> FLV AVC sequence header;
- IDR/slice -> FLV video tags;
- pushes into the shared `StreamManager`.

Chrome canvas WHIP test:

```text
CODECS a=rtpmap:102 H264/90000
HTTP 201
PUSHED ice=connected
API streams: {"key":"live/whip","bytes":101055,"cached_tags":111}
```

FFmpeg pulls the generated FLV:

```text
ffmpeg -i http://127.0.0.1:8180/flv/live/whip.flv -t 2 -f null -
exit 0
```

Test page: `tools/whip_test.html`; runner: `tools/whip_check.js`.
## Single-session A/V (fixed)

WHEP now sets the offered transceivers' senders after
`set_remote_description`, instead of adding new transceivers. H264 codec
preference is pinned to payload 102.

Chrome test with mDNS local-IP hiding disabled:

```text
OFFER candidates=2
HTTP 201
TRACK video
TRACK audio
ICE connected
PC connected
RTP video packets=1164 bytes=239655
VIDEO 320x240 frames=147
AUDIO ready=4 time=7.93
FINAL ice=connected pc=connected track=2
```

This closes the earlier "single PeerConnection A/V has video 0" limitation.

Chrome flag used by `tools/whep_single_check.js`:

```text
--disable-features=WebRtcHideLocalIpsWithMdns
```
## TURN/ICE servers

WHEP/WHIP read:

```text
M7S_TURN_URL   comma-separated turn:/turns: URLs
M7S_TURN_USER
M7S_TURN_PASS
```

and build `RTCConfiguration.ice_servers`. Test: `ice_tests::parses_turn`.
Simulcast/SVC not implemented.
## Simulcast RID selection (WHIP)

- Parse `a=simulcast:send h;m;l` from WHIP offer.
- Accept only the preferred RID (first, e.g. `h`); ignore other RIDs.
- Offers without simulcast are unchanged.

Test: `simulcast_tests::picks_first_rid`.
SVC itself is not implemented; this is RID simulcast selection only.
## Dynamic RID switching

- `GET /api/whip/rid?stream=app/name&rid=l` sets a per-stream RID override.
- WHIP reads all video tracks but forwards packets only from the effective RID.
- If no override, the SDP simulcast preference is used.

Tests: `rid_override_tests::override_map`, `simulcast_tests::picks_first_rid`.
## Automatic RID switch (NACK heuristic)

Every 2s WHIP reads `get_stats`, sums `nack_count` for inbound video:

- delta > 10 -> RID `l`
- delta == 0 -> RID `h`
- otherwise keep current

This is a coarse congestion heuristic, not full bandwidth estimation.
Tests: `auto_rid` cases in `rid_override_tests`.
## Auto RID: NACK + RTT

Heuristic updated:

- `nacks > 10` or `rtt > 300ms` -> RID `l`
- `nacks == 0` and `rtt < 150ms` -> RID `h`
- otherwise keep current

Tests cover low/high RTT cases.
## Bandwidth estimation / SVC boundary

Exposed at `GET /api/webrtc/capabilities`:

```json
{"simulcast_rid":true,"auto_layer_switch":true,"remb":false,"twcc":false,"svc":false}
```

- Automatic layer switching uses **NACK delta + RTT**, not REMB/TWCC.
- The `webrtc` 0.11 crate does not expose REMB/TWCC estimates to the app;
  implementing them would require a custom RTCP intercept path.
- SVC requires an SVC-capable encoder and decoder chain. The current
  H.264/VP8 path does not provide spatial layers, so SVC is explicitly
  unsupported rather than stubbed.
- Simulcast RID and manual/dynamic layer selection are supported.
## REMB parser

`parse_remb(packet)` decodes RTCP PSFB FMT=15 REMB exp/mantissa to bps.
Test: `remb_tests::parses_remb`.

The WHIP path still cannot intercept RTCP, so REMB is **not wired** to layer
selection; auto switch remains NACK+RTT.
## REMB wiring via custom Interceptor

No webrtc fork was needed. `RembInterceptor` implements
`interceptor::Interceptor`, wraps `RTCPReader`, downcasts
`ReceiverEstimatedMaximumBitrate`, and updates the stream RID:

```text
bitrate < 300 kbps  -> l
bitrate > 1 Mbps    -> h
otherwise           -> m
```

WHIP builds the API with `with_interceptor_registry(crate::registry(&key))`.
Test: registry builds and REMB parse test pass.

TWCC is still not decoded; SVC still unsupported.
## TWCC decode wiring

`RembReader` also downcasts `TransportLayerCc` chunks:

- StatusVectorChunk symbols counted;
- `PacketNotReceived` ratio > 5% -> RID `l`;
- zero loss -> RID `h`;
- else `m`.

This is loss-based TWCC feedback decoding, not a full TWCC bandwidth estimator.
Tests: `twcc_rid` cases in `rid_override_tests`.
## TWCC coarse bandwidth estimator

`TwccEstimator` tracks reference_time and loss-adjusted packet count,
assumes 1200-byte average packets, and returns bps between feedbacks.
Wired into `RembReader`: estimated bps selects RID via `rid_for_bps`
(<300k -> l, >1M -> h, else m).

Tests: `twcc_est_tests::estimates_bps`, `twcc_rid`.
Not a full TWCC send-history estimator; packet size is an average.
## TWCC send history + arrival time (2026-11-17)

- `TwccEstimator::record_sent(seq, bytes)`;
- `estimate(recv_seqs, elapsed_us)` uses sent sizes (fallback 1200B);
- `on_feedback` reconstructs received sequences from RunLength/StatusVector chunks,
  sums `recv_deltas` as arrival span (fallback 64ms reference delta), returns bps;
- RID selection still via `rid_for_bps`.

Tests: `twcc_est_tests::{estimates_with_send_history,empty_feedback_is_none,missing_history_uses_1200}`.

## SVC explicit unsupported (2026-11-17)

`/api/webrtc/capabilities`:

```json
{"svc":false,"svc_reason":"no SVC encoder in current H.264 stack"}
```

No SVC encoder/decoder is integrated; no stub.
## WHEP SDP E2E (2026-11-18)

`tests/whep_sdp.rs`：

- webrtc 客户端生成真实 offer（recvonly video）；
- POST `/whep/live/whep`；
- 断言 201 且 answer 含 `v=0`、`m=video`。

```text
whep_returns_sdp_answer ... ok
```
## WHIP SDP E2E (2026-11-18)

`tests/whip_sdp.rs`：

- webrtc 客户端创建 sendonly video transceiver；
- POST `/whip/live/whip`；
- 断言 201 且 answer 含 `m=video`。

```text
whip_returns_sdp_answer ... ok
```
## WHEP audio negotiation (2026-11-18)

`tests/whep_sdp.rs` 增加音频：

- 推 AAC sequence header（type 8）；
- 客户端添加 recvonly audio transceiver；
- answer 断言 `m=audio` 与 `PCMU/8000`。

```text
whep_returns_sdp_answer ... ok
```
## WebRTC ICE loopback 验证（2026-11-18）

修正对照测试的 gathering 顺序后：

```text
webrtc_loopback::loopback_ice_connects ... ok
```

说明本机 webrtc 0.11 ICE/UDP 可用；之前 "环境阻断" 结论**不成立**。
WHEP 媒体面问题被隔离为 WHEP 自身：服务端日志显示 remote ufrag/pwd 已收到，
但 `pingAllCandidates ... no candidate pairs`，即 offer 的 candidate 未被加入服务端 agent。

## WHEP 媒体面通过（2026-11-21）

根因不是 WHEP 服务端，而是测试客户端设置了 `set_nat_1to1_ips`，
候选地址被改写。移除客户端 NAT 改写后：

```text
tests/whep_media.rs  ICE Connected + RTP received ... ok
tests/whip_media.rs  上行 RTP -> FLV tag ... ok
```

## TWCC per-packet 估算（2026-11-21）

取代上面的“粗估/平均包长”实现：

- `TwccEstimator::record_sent_at(seq, bytes, sent_us)` 记录每包大小与发送时间；
- RTP writer interceptor 在 WHEP/WHIP 发送路径自动调用；
- `on_feedback(TransportLayerCc)`：
  - 解析 RunLength/StatusVector，得到 received/failed 序列；
  - 用 `reference_time + recv_deltas` 重建每包到达时间；
  - `estimate_arrivals` 用真实字节/到达跨度计算 bps；
  - 发送跨度与到达跨度差 > 20ms 时按队列延迟下调（2/3）。
- WHEP/WHIP MediaEngine 注册 `transport-cc` header extension；
  WHEP SDP 测试断言 answer 含 `transport-cc`。
- `/api/webrtc/capabilities`：`remb=true, twcc=true, twcc_per_packet=true, transport_cc=true`。

测试：

```text
twcc_est_tests::{per_packet_arrival_and_send_times, queue_delay_reduces_estimate, feedback_parses_arrival_deltas}
whep_media_plane ... ok
whip_media_plane ... ok
```
## ICE link-local filtering (v1.18)

WHEP/WHIP skip IPv4/IPv6 link-local interfaces during ICE gathering to avoid webrtc-rs
"could not listen udp fe80:: ... invalid port number" warnings; set `M7S_WEBRTC_IPV6=1` to keep every address.
On a multi-interface WSL host the first WHEP answer still takes ~15 s because Pion ICE
`checking -> connected` retries; adapters use a 30 s signaling timeout.

Debug timeline (v1.18): the first WHEP per cold/idle period takes ~15 s while an
overlapping second connection completes in ~7 ms, so it is a cold-start/first-connection
issue; a WHEP warm-up connection or first-candidate-pair analysis is the next step.

Udp4-only default (v1.19): ICE gathering is restricted to UDP4 by default; set
`M7S_WEBRTC_IPV6=1` to add UDP6 (required for IPv6-only deployments). The experiment did
not remove the 15 s cold-start delay (answer still had two UDP ports; see
`OPTIMIZATION_1_19_0_2026-12-17.md`).

v1.19.2 experiments: even after the server has served several WHEPs, a fresh Chromium profile
still needs ~15 s for its first raw WHEP; two concurrent first WHEPs in a fresh browser both take
~15 s. So the 15 s is a browser-side (headless Chromium) per-process first-WHEP/ICE cold start;
server-side or concurrent warm-up does not help and the adapters keep the 30 s timeout.

NAT/interface defaults (v1.20): WHEP enables `set_nat_1to1_ips` only when `M7S_WEBRTC_PUBLIC_IP` is
non-empty; otherwise it advertises real local interface IPs (previously defaulted to 127.0.0.1).
ICE interface gathering defaults to the Linux default-route interface (from /proc/net/route;
`M7S_WEBRTC_INTERFACE=eth0,eth1` overrides; non-Linux without default route keeps all).
Neither change removed the ~15 s WHEP ICE checking delay; WHIP connects in 5-7 ms.

v1.20.1: fresh-browser WHIP-first connects in ~2.3-2.5 s (incl. gather), while WHEP in the same
browser still takes ~15 s; answer SDPs differ only in sendonly/recvonly direction. The 15 s is
WHEP-direction specific, not a general browser cold start (OPTIMIZATION_1_20_1_2026-12-17.md).

## v1.25.0 更新：WHEP 15 s 已修复、浏览器 WHIP H.264 偏好

- **WHEP 15 s 根因**：WHEP HTTP handler 写完 201 后仍等待 ICE Connected（≤20 s）才退出，/webrtc/whep 代理对 `Connection: close` 响应等 EOF 才转发；浏览器 ~15 s 后才收到 answer。已把连接后等待与音视频 feed 移入后台任务（whep.rs），2026-12-19 实测全新 WHEP 2,659 ms（fetch-done 146 ms）、WHIP-first 后 WHEP 152 ms；适配层 E2E：prewarm 165 / play 155 / subscribe 142 ms，`errors: []`；RAW_WHEP 9 ms。此前 v1.18–v1.23 的 15 s 分析属于历史记录，根因以 v1.25 为准。
- **浏览器 WHIP**：`whipPublish` 改用 `RTCRtpSender.getCapabilities("video")` + `setCodecPreferences(H264)`，Chromium fake camera 发布 H.264 视频 + Opus 音频（服务端自动 Opus→AAC）；实测 FLV 解码 H.264 640×480 20fps + AAC-LC 48000 Hz stereo。直接 POST SDP 仅协商 VP8 的视频仍不在 ingest 支持范围。
- 详见 `docs/OPTIMIZATION_1_25_0_2026-12-19.md` 与 `RELEASE_NOTES_1_25_0.md`。
## v1.26.0 更新：WHIP G.711 PCMU/PCMA→AAC

- WHIP 音频现支持 Opus（默认）、PCMU（payload 0，μ-law）、PCMA（payload 8，A-law）；G.711 经 `g711.rs` 解码为 s16le 8 kHz mono，再由 ffmpeg 编码 AAC 48 kHz stereo 推入 FLV AAC 标签（ASC 0x11 0x90）。
- 实测 Chromium fake mic 强制 PCMU/PCMA：`video=h264 audio=aac`，FLV ffmpeg 解码 `Audio: aac (LC), 48000 Hz, stereo`；Opus 路径回归通过。
- 注意：PCMU 在 webrtc-rs `TrackRemote.codec()` 的 mime 可能为空，已按 payload_type（0/8/111）回退；视频仍只解 H.264，直接 POST SDP 只协商 VP8 的视频不支持。
## v1.27.0 更新：WHIP 服务端只注册 H.264 + Opus/PCMU/PCMA

- `whip.rs::register_whip_codecs`：WHIP MediaEngine 仅保留可 ingest 的码本（H.264 42001f/42e01f/640032 + Opus/PCMU/PCMA），不再注册 VP8/VP9/AV1/G.722。
- 标准 SDP（offer 含 VP8/H264 等）的 answer 只含 H.264（如 `m=video ... 102 108`）；直接 `createOffer()` 的浏览器无需客户端 `setCodecPreferences` 即用 H.264 发布；适配层偏好保留。`M7S_WHIP_ALL_CODECS=1` 可回退默认码本。
- 实测（Chromium headless，默认 v1.27 二进制）：直接 SDP（H264=0）`video=h264 audio=aac bytes=172853 idr=5`，FLV 解码 `H264 640x480 + AAC-LC 48000 Hz stereo`；PCMU+过滤 `bytes=186462`；ffmpeg WHIP H264+Opus、适配层 E2E、WHEP 155 ms 均回归通过。
- 仅协商 VP8/VP9/AV1 的 WHIP 客户端仍不支持视频 ingest（不转码）；多浏览器 Firefox 因 Alpine musl + gcompat 无法运行官方 glibc 版（`__fprintf_chk`）未实测。
## v1.28.0 更新：Firefox 160 多浏览器 E2E + audio-only WHEP 修复

- 已在 Alpine 安装 `firefox-160.0-r0` 并完成 headless 多浏览器实测（`tools/firefox_e2e_kiri.sh`）：Firefox WHEP 拉取 audio-only 流（`live/ffaudio`）201/connected，inbound 16,065 B/150 包（ms 2826）；Firefox WHIP audio-only 发布 201/connected，stream `audio=aac`，FLV 解码 AAC-LC 48000 Hz stereo。
- 修复：audio-only 流遇到带 `m=video`（Firefox 的 VP8/VP9/AV1，无 H264）的 offer 时，WHEP 不再强行 `add_track` H264 视频轨，而是仅当流缓存含视频（`tag_type==9`）才附加视频，否则 video transceiver 置 Inactive——避免 `ErrUnsupportedCodec`/502。
- 限制：Firefox Linux 无 H264 编解码，Firefox 的 H264 视频 WHEP/WHIP 未覆盖；仅音频 WHEP 与 audio-only WHIP 在 Firefox 上验证；Chromium 仍覆盖 H264 视频全链路。真实物理摄像头/麦克风仍未覆盖（fake device）。
## v1.30.0 更新：Firefox 160 全音视频 E2E（Cisco OpenH264 GMP 2.6.0）

- 已安装 Alpine `openh264` 系统库，并从 Firefox `omni.ja` 内置 GMP 清单的 Cisco URL 下载 OpenH264 GMP 2.6.0 插件（`gmp-gmpopenh264/2.6.0/{gmpopenh264.info,libgmpopenh264.so}`，prefs `media.gmp-gmpopenh264.*`、`media.ffmpeg.allow-openh264=true`、`media.peerconnection.video.h264_enabled=true`）；Firefox offer 随即包含 H264 码点（126/105/97/98…）。
- Firefox WHEP 全 A/V（`live/e2e` H264+AAC）：201/connected；inbound 198,455 B/435 包/ms 3239；video `framesDecoded 64` 320×240、audio 5,492 B/50 包；answer H264 `126 105` sendonly。
- Firefox WHIP 全 A/V：201/connected；answer `m=audio ... 109 0 8 | m=video ... 126 105`；stream `video=h264 audio=aac bytes=65921`；FLV 解码 H264 320×240 30fps + AAC-LC 48000 Hz stereo。
- `tools/firefox_e2e_kiri.sh`：`OPENH264_ZIP`（默认 `/tmp/openh264plugin.zip`）存在时默认全 A/V（`WHEP_STREAM=e2e`、`FF_WHIP_VIDEO=1`）；缺失时自动回退 audio-only（v1.28 行为）。真实物理摄像头/麦克风仍未覆盖（fake device）。
## v1.31.0 更新：WHIP opt-in VP8→H264 转码

- 设置 `M7S_WHIP_VP8=1`（或 `vp8`/`true`）时，WHIP 视频只注册 VP8(96)，服务端将 VP8 RTP 聚帧→IVF（rate1000/scale1，ms 时间戳）→ `ffmpeg -f ivf -i pipe:0 ... -c:v libx264 ... -f flv pipe:1`，解析 FLV AVC tags 写入流；默认仍 H264 直通（无转码）。
- 实测 Chrome（页面 `H264=0`，VP8）：answer `m=video ... 96` → stream `video=h264 audio=aac bytes=436216 idr=4`，FLV 解码 H264 640×480 + AAC-LC 48k；Firefox 160 无 OpenH264（VP8）：stream `bytes=20522`，FLV 解码 H264 320×240 30.30fps + AAC-LC 48k（185 帧/6.23s）。
- 已知：VP8 转码为 opt-in（每路发布者一个 ffmpeg/libx264 进程）；Firefox VP8 偶发 ffmpeg `Discarding interframe without a prior keyframe!` 非致命告警；VP9/AV1 仍不支持；默认 H264 路径不变。