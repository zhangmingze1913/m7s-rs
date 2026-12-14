# 真实 H.264/AAC 全链路验证（2026-12-14，m7s-rs v1.0.0）

## 环境

- Kiri 4 vCPU，`ffmpeg 8.1.4`（apk）；
- Chromium 158 headless + hls.js 1.5.20；
- 真实编码流：`testsrc` 320x240@15fps H.264 + 440Hz AAC；
- 推流：`ffmpeg ... -f flv rtmp://127.0.0.1:11935/live/chain0`；
- 服务：`m7s-rs v1.0.0` release（Kiri 构建 18m05s）。

## 推流结果

```json
{"key":"live/chain0","video_codec":"h264","audio_codec":"aac",
 "bytes":163679,"cached_tags":234}
```

## HLS（ffmpeg 客户端解码）

```text
#EXTM3U / #EXT-X-TARGETDURATION:4 / seg-0.ts
Stream #0:0: Video: h264 ... 320x240, 15 fps
Stream #0:1: Audio: aac ... 44100 Hz
frame= 60 fps=15 ... time=00:00:04.00
```

- m3u8、TS 分片可被 ffmpeg 正常解码；
- H.264 + AAC 均存在。

## RTSP（ffmpeg 客户端）

```text
ffmpeg -rtsp_transport tcp -i rtsp://127.0.0.1:8554/live/chain0 -t 4 -f null -
Stream #0:0: Video: h264 ... 320x240, 15 fps
Stream #0:1: Audio: aac ... 44100 Hz
frame= 60
```

## 浏览器全链路（真实编码流）

```json
{
  "whep_status": 201,
  "whep_state": "connected",
  "whep_tracks": 2,
  "whep_inbound": [{"kind":"video","bytes":88854,"packets":160,"frames":35}],
  "whip_status": 201,
  "whip": {"ok": true, "state": "connected"},
  "batchv2": {"ok": true, "state": "connected"},
  "flv_status": 200,
  "flv": {"ok": true, "bytes": 25608},
  "hls_status": 200,
  "hls_segment_bytes": 196084,
  "hls_playback": {
    "ok": true,
    "width": 320,
    "height": 240,
    "currentTime": 12.811757,
    "readyState": 4,
    "networkState": 2
  },
  "done": true
}
```

- **HLS 浏览器实际解码渲染通过**：`videoWidth=320`、`videoHeight=240`、`readyState=4`、`currentTime>0`；
- WHEP 收到 2 路轨道（视频+音频）；
- WHIP 推流、BatchV2、HTTP-FLV 均通过。

## 结论

- 真实 H.264/AAC 链路（RTMP 入 → FLV/HLS/RTSP/WHEP 出）验证通过；
- 之前“合成流无法验证播放器解码”的限制已解除；
- 脚本：`tools/real_stream_e2e_kiri.sh`；
- 页面：`tools/browser_e2e.html`（新增 `testHlsPlayback`）。
