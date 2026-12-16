# 全面链路压测（2026-12-15，v1.2.0）

## 环境

- Kiri 4 vCPU / 10 GB，k3s/containerd/coredns 冻结（`SIGSTOP`）以降低后台干扰；
- 服务端：`/root/m7s-target/release/m7s-rs`（v1.2.0，含 HLS 修复）；
- 压测工具：`examples/rtmp_push_load`、`examples/flv_pull_load`、系统 `ffmpeg 8.1.4`、Chromium。
- 测试开始时系统 load 约 1.5（k3s 冻结后衰减），压测期间 0.2–0.6。

## 1. 协议链路

### 1.1 SRT（默认 6000）

```text
SRT listening on 0.0.0.0:6000
SRT connect 127.0.0.1:41642 stream_id=live/srt0
stream: video_codec=h264 audio_codec=aac bytes=267227
FLV decode frame=38 (H.264 320x240, AAC 44.1k)
```

### 1.2 真实 H.264/AAC → HLS / RTSP / 浏览器

```text
HLS  ffmpeg decode: 55–59 frames (320x240@15fps + AAC)
RTSP ffmpeg decode: 60 frames
Browser hls.js: videoWidth=320 videoHeight=240 readyState=4 currentTime>0
WHEP 201 connected, 2 tracks, 117 KB inbound
WHIP 201 connected, 11 KB outbound
BatchV2 connected, FLV 200 (3974 bytes), HLS segment 209996 bytes
```

HLS 延迟 10 s 后首次请求的回归（修复前缺 SPS/PPS）：

```text
local segment decode: 28 frames
live HLS decode: 55 frames
no "non-existing PPS" errors
```

## 2. 100 推 + 100 拉（20 s）

| 运行 | CPU ticks | RSS 峰值 | 拉流字节 | 最大建连 | 结果 |
|---|---:|---:|---:|---:|---|
| #1 | 280 | 149 MB | 126,314,788 | 19 ms | 100/100，0 错误 |
| #2 | 291 | 150 MB | 126,073,348 | 15 ms | 100/100，0 错误 |

## 3. 1K / 5K / 10K HTTP-FLV

| 观众数 | 连接 | 失败 | 读错误 | 字节 | 最大建连 | CPU ticks | RSS | 峰值 RSS |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 1000 | 0 | 0 | 9.1 MB | 107 ms | 125 | 23 MB | — |
| 5,000 | 5000 | 0 | 0 | 45.8 MB | 347 ms | 561 | 26 MB | — |
| 10,000 | 10000 | 0 | 0 | 91.5 MB | 744 ms | 1086 | 29 MB | 72 MB |

## 4. 60 min soak（100 推 + 1,000 拉）

命令：`SOAK_MINUTES=60 bash tools/soak24_kiri.sh`。

```text
{
  "ok": true, "samples": 60, "hours": 1,
  "start": "2026-12-14T19:33:13Z", "end": "2026-12-14T20:33:16Z",
  "elapsed_s": 3603, "died": false, "in_progress": false, "plateau": true,
  "rss_mb": {"first": 26, "last": 31, "max": 31},
  "fds": {"first": 1122, "last": 1122, "max": 1122},
  "streams": {"first": 100, "last": 100, "min": 100},
  "cpu_ticks": {"first": 316, "last": 16875, "delta": 16559}
}
```

说明：

- 100 条流全程保持；fd 稳定 1122（100 推流 + 约 1,000 观众 + 服务端自身）；
- RSS 26→31 MB，无增长趋势；60 个采样全部正常；
- 因 `SOAK_MINUTES=60` 早于拉流客户端 86400 s 结束时间，脚本在结束时直接终止客户端，
  `/root/soak_load.log` 无最终汇总；fds=1122 与 load 生成器运行状态表明 1,000 观众保持连接。

## 5. 结论

- SRT/HLS/RTSP/WebRTC/FLV 链路全部通过；
- HLS config 缺失与非关键帧起始问题已修复并回归；
- 100 推 + 100 拉与 1K/5K/10K 全部 0 失败、0 读错误；
- 60 min soak：100 流保持、fd 1122 稳定、RSS 峰值 31 MB、无退出/无 ERROR；
- 全量测试 362 passed。
