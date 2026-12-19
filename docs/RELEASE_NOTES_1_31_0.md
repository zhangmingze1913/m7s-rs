# m7s-rs v1.31.0 Release Notes

日期：2026-12-19。本轮新增 **opt-in WHIP VP8→H264 转码**（`M7S_WHIP_VP8=1`），使仅协商 VP8 的客户端（如未安装
Cisco OpenH264 插件的 Firefox、VP8-only WebRTC 客户端）也能把视频发布到 FLV/HLS；默认仍为 H264 直通（v1.27 行为）。

## 1. 新功能：WHIP VP8 视频转码（opt-in）

- `M7S_WHIP_VP8=1|vp8|true`：WHIP `MediaEngine` 视频仅注册 **VP8(96, 90000)**（音频仍 Opus/PCMU/PCMA）；默认仍 H.264-only；
- `on_track` 视频分流：`video/VP8` → `ingest_vp8_video`：
  - `rtp::codecs::vp8::Vp8Packet` depacketize，按 RTP marker 聚帧，等首关键帧；
  - 从 VP8 keyframe 解析 14-bit 宽高（`vp8_frame_dims`，新增 2 项单测），写 IVF（`DKIF`/`VP80`, rate=1000/scale=1，
    每帧 timestamp=RTP delta/90 ms）；
  - ffmpeg：`-f ivf -i pipe:0 -an -c:v libx264 -preset ultrafast -tune zerolatency -pix_fmt yuv420p -g 25
    -keyint_min 25 -sc_threshold 0 -bf 0 -b:v 800k -maxrate 1200k -bufsize 2400k -flvflags no_duration_filesize
    -f flv pipe:1`；
  - 解析 ffmpeg FLV stdout 标签 → `stream.push_tag(9, ts, data)`（AVC sequence header/IDR/AVC NALU 由 ffmpeg FLV
    muxer 生成）；stderr 并发排空；日志 `WHIP VP8->H264 start/first keyframe/frames/end`；
- 音频 Opus→AAC / PCMU/PCMA→AAC 不变；FLV hub 保留 AVC config + AAC ASC。
- 未设 `M7S_WHIP_VP8` 时保持 H264 直接 ingest（无转码、无额外 ffmpeg 进程）。

## 2. 实测

### Chrome（服务端 `M7S_WHIP_VP8=1`，页面 `H264=0`）
```text
answerMid: m=audio ... 111 0 8 | m=video ... 96           # 仅 VP8
stream (transcoded): {"video":"h264","audio":"aac","bytes":436216,"idr":4}
FLV: Video h264 (Constrained Baseline) 640x480 20 fps + Audio aac (LC) 48000 Hz stereo
server: WHIP VP8->H264 first keyframe 640x480 bytes=2326; RTP count=2 frames=1 ms=0
```

### Firefox 160 **无 OpenH264 插件** + `M7S_WHIP_VP8=1`
```text
WHEP audio-only: 201
WHIP page: 201/connected; answerMid: m=audio ... 109 0 8 | m=video ... 120   # Firefox VP8
stream: {"video":"h264","audio":"aac","bytes":20522}
FLV: Video h264 320x240 30.30 fps + Audio aac (LC) 48000 Hz stereo；ffmpeg 解码 185 视频帧/6.23 s
```
- Firefox 无 OpenH264 时 offer 无 H264（仅 VP8/VP9/AV1）；opt-in VP8 转码后得到可解码 H264+AAC FLV；
- 转码时 ffmpeg 偶发 `Discarding interframe without a prior keyframe!` 非致命告警（Firefox VP8 关键帧/时序），
  输出 185 帧/6.23 s 完整可播；记录为 opt-in 路径已知告警。

## 3. 验证与发布

- 新增 `whip::vp8_tests` 2 项（keyframe 宽高解析/掩码；inter/无效→None）→ 全量 **394 passed**；
  Node 55 assertions；fmt/clippy；`release_check.ps1 -Version 1.31.0` READY；
- 默认 H264 路径（Chrome/Firefox OpenH264/ffmpeg）与 v1.29 容量结论不变（VP8 为 opt-in，默认不影响性能）；
- 文档：新增 OPTIMIZATION_1_31_0_2026-12-19.md、本文件、DELIVERY_1_31_0.md；更新 README（v1.31、VP8 opt-in、测试394、
  已知限制：VP9/AV1 不支持、物理摄像头未覆盖）、CHANGELOG、docs index、WEBRTC；
- 版本 v1.31.0；tag/release `v1.31.0`；main 推送；测试后清理 Kiri 日志/profile 与仓库 data/temp。

## 4. 限制

- VP8 转码为 opt-in（每路发布者一个 ffmpeg/libx264 进程，增加 CPU/延迟；默认 H264 直通无此开销）；
- VP9/AV1 WHIP 视频 ingest 仍不支持；仅协商 VP8 的客户端需启用 `M7S_WHIP_VP8=1`；
- 真实物理摄像头/麦克风未覆盖（fake device）；100K 需多机（v1.29）。
