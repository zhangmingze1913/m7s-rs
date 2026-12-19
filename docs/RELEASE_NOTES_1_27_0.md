# m7s-rs v1.27.0 Release Notes

日期：2026-12-19。本轮把 WHIP 的 codec 协商从"客户端适配层强制 H264"收敛到**服务端**：WHIP MediaEngine 只
注册可 ingest 的码本（H.264 + Opus/PCMU/PCMA），直接标准 SDP 的浏览器也会自动协商 H.264，不再需要
`setCodecPreferences` 才能把视频推入流。

## 1. WHIP 服务端码本收敛

- `crates/m7s-plugin-webrtc/src/whip.rs` 新增 `register_whip_codecs`：
  - 视频仅注册 H.264（42001f / 42e01f / 640032，packetization-mode=1；其他 H264 profile 走 mime 模糊匹配，
    answer 仍使用 offer 的 payload type/fmtp）；
  - 音频仅注册 Opus(111)、PCMU(0)、PCMA(8)（不再协商 G.722 等不能 ingest 的音频）；
  - 保留 transport-cc 头扩展与既有 H.264/Opus/PCMU/PCMA 管线；
- 效果：标准 `RTCPeerConnection().createOffer()`（offer 含 VP8/VP9/AV1/H264）的 WHIP answer 只含 H.264 视频，
  浏览器按 H.264 编码推流；**直接 POST /webrtc/whip 不再依赖客户端 `setCodecPreferences`**；
  适配层既有的 H264 偏好保留（冗余/兼容旧服务端）；
- 回退开关：`M7S_WHIP_ALL_CODECS=1` 恢复 Pion 全部默认码本（legacy/debug；VP8 ingest 仍不支持）。

## 2. 实测（Kiri，Chromium headless 158，v1.27.0 默认二进制）

### 2.1 直接 SDP（`H264=0`，禁用客户端 H264 偏好）

```text
answerMid: m=audio 9 UDP/TLS/RTP/SAVPF 111 0 8 | m=video 9 UDP/TLS/RTP/SAVPF 102 108
state=connected
browser-opus: {"video":"h264","audio":"aac","bytes":172853,"idr":5,"subs":0}
FLV decode: Video: h264 (Constrained Baseline), 640x480, 20 fps
            Audio: aac (LC), 48000 Hz, stereo, fltp
```
- 服务端 answer 视频只含 `102 108`（H.264），无 VP8/VP9/AV1；直接 SDP 全链路 H.264 + Opus→AAC 可解码。

### 2.2 PCMU + 服务端码本过滤（`AUDIO=pcmu H264=1`）

```text
answerMid: m=audio 9 UDP/TLS/RTP/SAVPF 0 | m=video 9 UDP/TLS/RTP/SAVPF 102 108
browser-opus: {"video":"h264","audio":"aac","bytes":186462,"idr":5,"subs":0}
FLV decode: Video: h264 640x480 20 fps + Audio: aac (LC), 48000 Hz, stereo
```
- 音频仅 PCMU(0)，G.711→AAC 保持；视频仅 H.264。

### 2.3 回归

- **ffmpeg WHIP H264+Opus**（`feature_1_24_e2e_kiri.sh`）：`opus_stream video=h264 audio=aac idr_count=24`；
  FLV 解码 `h264 320x240 + AAC-LC 48000 Hz stereo`；tcpdump 8 包/1071 B、二进制 pcap 4 包/482 B、IDR
  `idr_count=5 last_idr_ms=3960`；2 条已知 ICE WARN；
- **适配层 Chromium E2E**：`prewarmMs 221 / playMs 183 / subscribeMs 165`、`errors: []`；Zego 320×240 解码+发布、
  Agora 320×240；RAW_WHEP `201 / ms 19 / connected`；
- **`whip_first_probe_kiri.sh`**：WHIP-first `respMs 1146 / totalMs 1156`（server 日志 `WHIP RTP count` 正常，
  H264-only answer 生效）；WHEP-after `respMs 146 / totalMs 155`、connected；
- 全量测试 **392 passed, 0 failed**（本轮未新增单测）；Node 55 assertions；fmt/clippy；release gate READY。

## 3. 兼容性与限制

- 仅协商 VP8/VP9/AV1 的 WHIP 客户端（offer 不含 H.264）仍无法视频 ingest；服务端不做 VP8→H.264 转码；
- Firefox/多浏览器：本轮下载 Firefox 162 Linux 版并安装 gcompat，但 Mozilla 官方为 glibc 构建，在 Alpine musl +
  gcompat 下仍因 `__fprintf_chk` 重定位失败无法启动；`apk add firefox` 亦因 APKINDEX TLS/IO 失败。故仍只有
  Chromium headless + fake device 实测；真实物理摄像头/多浏览器 E2E 未覆盖；
- 50K/60K/100K 多机硬件阈值沿用 THRESHOLD_1_22_0；v1.26 的 30K/8K/24K 回归结论适用于 v1.27（未改流媒体热路径）。
