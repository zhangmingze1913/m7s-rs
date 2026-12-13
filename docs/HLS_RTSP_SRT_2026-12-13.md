# HLS / RTSP / SRT 协议验证（2026-12-13）

## 1. HLS 段结构验证

在 24 h soak 实例上抓取 `live/chain0` 的 HLS 分片：

```json
{
  "ok": true,
  "status": 200,
  "bytes": 3384,
  "tsPackets": 18,
  "syncErrors": 0,
  "pat": 1,
  "pmt": 1,
  "pes": 8,
  "videoPes": 8,
  "audioPes": 0,
  "segment": "seg-1720.ts"
}
```

验证项：

- m3u8 可解析；
- TS 分片 188 字节同步、0 sync error；
- 存在 PAT/PMT；
- 存在 8 个视频 PES。

工具：`tools/ts_probe.mjs`。

**未完成**：浏览器播放器实际解码/渲染（当前只验证结构与下载）。

## 2. RTSP 协议测试

```text
rtsp_multicast  1 passed
rtsp_play       4 passed
rtsp_pull       1 passed
```

覆盖：RTSP 播放、拉流、组播相关路径。

## 3. SRT 协议测试

```text
srt_egress     1 passed
srt_encrypted  1 passed
srt_publish    1 passed
```

覆盖：SRT 推流、转发、加密。

## 4. 结论

- HLS 分片结构完整；
- RTSP/SRT 协议级测试全部通过；
- 真实第三方客户端（VLC/ffmpeg/SRT 播放器）端到端仍待补，列为 1.0 已知限制。
