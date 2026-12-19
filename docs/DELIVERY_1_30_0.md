# m7s-rs v1.30.0 交付说明（Firefox 160 全音视频 E2E：OpenH264 GMP）

日期：2026-12-19  
版本：`1.30.0` · tag / Release：`v1.30.0`  
上一版：[DELIVERY_1_29_0.md](DELIVERY_1_29_0.md)；详细报告：[OPTIMIZATION_1_30_0_2026-12-19.md](OPTIMIZATION_1_30_0_2026-12-19.md)、
[RELEASE_NOTES_1_30_0.md](RELEASE_NOTES_1_30_0.md)

## 1. 本轮实现（工具/环境/文档，无服务端代码改动）

| 项 | 内容 | 验证 |
|---|---|---|
| Firefox H264 编解码能力 | Alpine `apk add openh264` + Cisco OpenH264 GMP 2.6.0 插件安装到 Firefox profile（`gmp-gmpopenh264/2.6.0/libgmpopenh264.so+gmpopenh264.info`）；prefs `media.gmp-gmpopenh264.*`、`media.ffmpeg.allow-openh264`、`media.peerconnection.video.h264_enabled` | 插件加载后 Firefox offer 新增 H264 码点（126/105/97/98…），answer 协商 H264 |
| Firefox WHEP 全 A/V | `tools/firefox_e2e_kiri.sh` 默认（插件存在时）用 `live/e2e` H264+AAC 流；页面 `whep_v6_probe` 增加 per-kind inbound 统计 | 201/connected；`inbound_bytes 198455, packets 435, ms 3239`；video `framesDecoded64, 320x240, bytes192963, packets385`；audio bytes5492/packets50 |
| Firefox WHIP 全 A/V | 页面 `h264=1&video=1`，Firefox H264 编码 + Opus；服务端 H264 ingest + Opus→AAC | 201/connected；answer `m=audio ... 109 0 8 | m=video ... 126 105`；stream `video=h264 audio=aac bytes=65921`；FLV 解码 H264 320×240 30fps + AAC-LC 48k |
| 回退 | 无插件时自动 audio-only（v1.28 行为） | 保留 |

## 2. 关键数据（最终默认运行）

- `WHEP_STREAM=e2e`（默认 v1.29.0 默认二进制，Firefox 160 headless）：
  - `whep_status 201`、`state connected`、`inbound_bytes 198,455`、`inbound_packets 435`、`ms 3,239`；
  - inbound：video `{bytes 192,963, packets 385, framesDecoded 64, frameWidth 320, frameHeight 240}`；audio `{bytes 5,492, packets 50}`；
- WHIP A/V：`status 201`，`tracks ["audio","video"]`，`answerMid "m=audio ... 109 0 8 | m=video ... 126 105"`，
  `connecting→connected`；`/api/streams browser-opus {"video":"h264","audio":"aac","bytes":65921}`；
  FLV `Video: h264 (Constrained Baseline) 320x240 30 fps` + `Audio: aac (LC) 48000 Hz stereo`。

## 3. 发布与门禁

- 全量 Rust **392 passed, 0 failed**（无新增单测）；Node **55 assertions**；fmt/clippy；`release_check -Version 1.30.0` READY；
- 文档：OPTIMIZATION_1_30_0_2026-12-19.md、RELEASE_NOTES_1_30_0.md、本文件；README/CHANGELOG/docs index/WEBRTC 更新；
- 版本 v1.30.0；commit/tag `v1.30.0`；main 推送；GitHub Release；
- 测试后清理 Firefox profile（`/tmp/ff-profile-*`、`/tmp/xdg-root`）、Kiri 日志、仓库 data/temp；插件 zip 可保留 `/tmp/openh264plugin.zip`
  供 `tools/firefox_e2e_kiri.sh` 复现（缺失时脚本自动回退 audio-only）。

## 4. 仍不在范围

- 真实物理摄像头/麦克风（Chromium/Firefox 均 fake device）；
- 仅协商 VP8/VP9/AV1 的 WHIP 视频 ingest；
- 50K/60K 共置 60K 需压测机端口范围/窗口（THRESHOLD_1_29_0）；100K 需多机/多源 IP；高码率单机 ≤12–16K。
