# HLS / RTSP / SRT 协议验证（2026-12-13，2026-12-15 更新）

## 1. HLS

### 1.1 TS 结构（合成流 / 24 h soak 实例）

```json
{"ok":true,"status":200,"bytes":3384,"tsPackets":18,"syncErrors":0,
 "pat":1,"pmt":1,"pes":8,"videoPes":8,"audioPes":0,"segment":"seg-1720.ts"}
```

- 188 字节 TS 同步、0 sync error、PAT/PMT/PES 存在；
- 工具：`tools/ts_probe.mjs`。

### 1.2 真实 H.264/AAC 流（2026-12-15，v1.2.0）

- ffmpeg 推 H.264 320x240@15fps + AAC 到 RTMP；
- ffmpeg 拉 HLS：55–59 帧、视频/音频流正常；
- 浏览器 hls.js 播放：`videoWidth=320`、`videoHeight=240`、`readyState=4`、`currentTime>0`。

### 1.3 本次修复（v1.2.0）

**问题**：HLS 在推流开始 8–10 s 后首次请求时，原 ring 已淘汰 AVC/AAC config tag，
导致 TS 分片缺少 SPS/PPS（ffmpeg 报 `non-existing PPS 0 referenced`），且首个分片可能从
非关键帧开始（音频也可能切分非关键帧段）。

**修复**：

- `Stream::tag_reader_all()` 返回时前置最新 config tags，并剔除 ring 中重复/旧 config；
- `Segmenter` 仅从视频关键帧开始新分片；有视频时音频不再切分分片（音频流仍按音频切分）；
- 回归测试：`segmenter_waits_for_keyframe_and_keeps_config`、`tag_reader_all_prepends_config_after_ring_eviction`；
- 实流验证：`tools/hls_check_kiri.sh`、`tools/real_stream_e2e_kiri.sh`。

## 2. RTSP

```text
rtsp_multicast  1 passed
rtsp_play       4 passed
rtsp_pull       1 passed
```

真实流经 ffmpeg TCP 拉取：H.264 + AAC，60 帧解码通过（`tools/real_stream_e2e_kiri.sh`）。

## 3. SRT

```text
srt_egress     1 passed
srt_encrypted  1 passed
srt_publish    1 passed
```

真实流（v1.2.0，默认端口 6000）：

- ffmpeg 推 H.264/AAC 至 `srt://127.0.0.1:6000?streamid=live/srt0`；
- 服务端解复用为 FLV，ffmpeg 拉 HTTP-FLV 解码 38 帧；
- 日志：`SRT listening on 0.0.0.0:6000`、`SRT connect ... stream_id=live/srt0`；
- 脚本：`tools/srt_e2e_kiri.sh`。

## 4. 结论

- HLS 结构、真实解码与浏览器播放均通过；
- RTSP 协议测试与 ffmpeg 客户端通过；
- SRT 推流/FLV 转发/加密通过，6000 端口与 WebRTC 9000-9100 不再冲突；
- 未覆盖 VLC/Safari 等全部客户端与真实硬件编码器。
