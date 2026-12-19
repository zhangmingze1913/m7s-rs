# m7s-rs v1.30.0 Release Notes

日期：2026-12-19。本轮补齐 **Firefox 160 全音视频 E2E**：通过 Cisco OpenH264 GMP 插件（2.6.0）使 Firefox 支持
H264 编解码，验证 H264 WHEP 解码与 H264/Opus WHIP 发布；工具/文档更新，无服务端代码改动。

## 1. Firefox OpenH264 GMP 插件

- Alpine `apk add openh264`（系统 libopenh264 2.6.0）；
- 从 Firefox `omni.ja` 内置 GMP 清单取得 Cisco 插件：
  `https://ciscobinary.openh264.org/openh264-linux64-652bdb7719f30b52b08e506645a7322ff1b2cc6f.zip`
  （`gmpopenh264.info` Version 2.6.0，`encode-video[h264], decode-video[h264]`；IPv4 下载 589,006 B）；
- 安装到 Firefox profile `gmp-gmpopenh264/2.6.0/{gmpopenh264.info,libgmpopenh264.so}`；prefs：
  `media.gmp-gmpopenh264.enabled=true`、`version=2.6.0`、`lastUpdate`、`media.ffmpeg.allow-openh264=true`、
  `media.peerconnection.video.h264_enabled=true`；
- `tools/firefox_e2e_kiri.sh`：`OPENH264_ZIP`（默认 `/tmp/openh264plugin.zip`）存在时自动全音视频 E2E
  （`WHEP_STREAM=e2e`、`FF_WHIP_VIDEO=1`）；缺失时自动回退 audio-only（v1.28 行为）。

## 2. 实测（Firefox 160 headless，默认 v1.29.0 默认二进制）

### Firefox WHEP 全音视频（`live/e2e` H264+AAC）

```text
whep_status 201; state connected; inbound_bytes 198455; inbound_packets 435; ms 3239
inbound: video {bytes 192963, packets 385, framesDecoded 64, frameWidth 320, frameHeight 240}
         audio {bytes 5492, packets 50}
answer: m=video ... 126 105（H264/90000, sendonly）+ m=audio ... 109 9 0 8（sendonly）
```
- Firefox 实际解码 64 帧 H264 320×240 + 音频 RTP，H264 视频 WHEP 全链路的 Firefox 侧已覆盖。

### Firefox WHIP 全音视频发布

```text
status 201; tracks ["audio","video"]; answerMid "m=audio ... 109 0 8 | m=video ... 126 105"; connected
streams: browser-opus {"video":"h264","audio":"aac","bytes":65921,"subs":0}
FLV decode: Video: h264 (Constrained Baseline) 320x240 30 fps + Audio: aac (LC) 48000 Hz stereo
```
- Firefox H264 编码 + Opus 音频 → 服务端 WHIP H264 ingest + Opus→AAC → FLV 可解码。

## 3. 回归与发布

- 无 OpenH264 插件时自动回退 audio-only（v1.28 已测）；Chrome A/V、适配层、v1.29 容量结论不受影响（无服务端代码改动）；
- 全量 Rust 测试 **392 passed**（无新增单测）；Node 55 assertions；fmt/clippy；`release_check -Version 1.30.0` READY；
- 文档：新增 OPTIMIZATION_1_30_0_2026-12-19.md、本文件、DELIVERY_1_30_0.md；更新 README（v1.30、Firefox 全 A/V E2E、
  已知限制：物理摄像头仍未覆盖、VP8-only WHIP 仍不支持）、CHANGELOG、docs index、WEBRTC；
- 版本 v1.30.0；tag/release `v1.30.0`；main 推送；测试后清理 Kiri profile/日志/临时文件与仓库 data/temp。

## 4. 仍不在范围

- 真实物理摄像头/麦克风（仍 fake device）；
- 仅协商 VP8/VP9/AV1 的 WHIP 视频 ingest（服务端只解 H264）；
- 50K/60K 共置需压测机端口范围/窗口（v1.29）；100K 需多机/多源 IP；高码率单机扇出 ≤12–16K。
