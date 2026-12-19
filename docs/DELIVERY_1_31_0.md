# m7s-rs v1.31.0 交付说明（WHIP opt-in VP8→H264 转码）

日期：2026-12-19  
版本：`1.31.0` · tag / Release：`v1.31.0`  
上一版：[DELIVERY_1_30_0.md](DELIVERY_1_30_0.md)；详细报告：[OPTIMIZATION_1_31_0_2026-12-19.md](OPTIMIZATION_1_31_0_2026-12-19.md)、
[RELEASE_NOTES_1_31_0.md](RELEASE_NOTES_1_31_0.md)

## 1. 本轮实现

| 项 | 内容 | 验证 |
|---|---|---|
| WHIP VP8 opt-in 码本 | `M7S_WHIP_VP8=1|vp8|true`：WHIP 视频只注册 VP8(96,90000)+音频 Opus/PCMU/PCMA；默认仍 H264-only | Chrome `H264=0` answer `m=video ... 96`；Firefox 无插件 answer `m=video ... 120`（VP8） |
| VP8→H264 转码 | `whip.rs::ingest_vp8_video`：Vp8Packet depacketize/marker 聚帧 → 首关键帧解析宽高 → IVF(rate1000/scale1, ms timestamps) → ffmpeg libx264 FLV stdout → 解析 FLV tags → stream.push_tag(9,ts,data)；stderr 排空；日志 first keyframe/frames/end | Chrome：stream `video=h264 audio=aac bytes=436216 idr=4`，FLV 解码 H264 640×480 20fps + AAC-LC 48k；Firefox 无插件：stream `bytes=20522`，FLV 解码 H264 320×240 30fps + AAC-LC 48k（185 帧/6.23s） |
| 单元测试 | `whip::vp8_tests` 2 项（VP8 keyframe 14-bit 宽高/掩码；inter/无 start code/零宽/短包→None） | 全量 **394 passed** |

## 2. 关键实测

- **Chrome + `M7S_WHIP_VP8=1` + `H264=0`**：
  - answer `m=audio ... 111 0 8 | m=video ... 96`（VP8）；日志 `WHIP VP8->H264 start ... mime=video/VP8`、
    `first keyframe 640x480 bytes=2326`、`RTP count=2 frames=1 ms=0`；
  - 转发后 `/api/streams` `{"video":"h264","audio":"aac","bytes":436216,"idr":4}`；FLV 解码
    `Video: h264 (Constrained Baseline) 640x480 20 fps` + `Audio: aac (LC), 48000 Hz, stereo`；
- **Firefox 160 无 OpenH264（`OPENH264_ZIP=/nonexistent`）+ `M7S_WHIP_VP8=1` + `FF_WHIP_VIDEO=1`**：
  - WHEP audio-only 仍 201；WHIP 201/connected；answer `m=audio ... 109 0 8 | m=video ... 120`（VP8）；
  - `browser-opus {"video":"h264","audio":"aac","bytes":20522}`；FLV 解码 `H264 320x240 30.30 fps` +
    `AAC-LC 48000 Hz stereo`；`ffmpeg -map 0:v -f null` 解出 **185 视频帧 / 6.23s**；
  - ffmpeg 偶发 `Discarding interframe without a prior keyframe!` 非致命告警（Firefox VP8 关键帧/时序），输出完整。
- 默认 H264 路径（未设 `M7S_WHIP_VP8`）不变：H264-only 码本 + 直接 ingest（无转码）；v1.30 Chrome/Firefox OpenH264
  路径、Opus/PCMU/PCMA→AAC、v1.29 容量结论保持。

## 3. 发布与门禁

- 全量 Rust **394 passed, 0 failed**；Node **55 assertions**；fmt/clippy；`release_check -Version 1.31.0` READY；
- 文档：OPTIMIZATION_1_31_0_2026-12-19.md、RELEASE_NOTES_1_31_0.md、本文件；README/CHANGELOG/docs index/WEBRTC 更新；
- 版本 v1.31.0；commit/tag `v1.31.0`；main 推送；GitHub Release；
- 测试后清理 Kiri 日志/profile、临时 `tools/ivf_probe.mjs` 与仓库 data/temp。

## 4. 仍不在范围

- VP8 转码为 opt-in（每路发布者一个 ffmpeg/libx264 进程，增加 CPU/延迟）；默认 H264 直通无额外开销；
- VP9/AV1 WHIP 视频 ingest 不支持；真实物理摄像头/麦克风未覆盖（fake device）；100K 需多机/多源 IP（v1.29）。
