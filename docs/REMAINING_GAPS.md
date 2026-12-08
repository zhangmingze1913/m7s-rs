# 剩余差距与实施计划（2026-12-09）

目标：Monibuca v5 业务 1:1 + v6 性能指标。
当前状态见 `PARITY_STATUS_2026-12-09.md`。

## P0 功能缺口（影响协议/业务 1:1）

| # | 缺口 | v5 参考 | 当前 | 验收标准 |
|---|---|---|---|---|
| P0-1 | H265/HEVC 录制与 HLS/fMP4 | `plugin/mp4`、`plugin/hls` | RTMP 可透传，录制/HLS 仅 H264 | 推送 HEVC 流，录出可播放 MP4/HLS |
| P0-2 | AV1/VP9/VP8 | `plugin/webrtc`、`hls` | 缺失 | 至少 WebRTC/HLS 一种链路可播 |
| P0-3 | Opus/ALaw/ULaw | `plugin/webrtc`、`rtmp` | 仅 AAC | 音频 codec 协商 + 录播 |
| P0-4 | GB28181 真实设备 | `plugin/gb28181` | loopback 验证 | 真实 IPC 注册/Catalog/点播/PTZ |
| P0-5 | 海康 SDK 接入 | `plugin/hiksdk` | 缺失 | 设备预览/回放 |
| P0-6 | ONVIF 多通道拉流/事件 | `plugin/onvif` | 单通道/基础事件 | 多通道 profile 拉流 + PullPoint |
| P0-7 | SRT push/caller | `plugin/srt` | listener | SRT caller 推流到外部 |
| P0-8 | RTSP push | `plugin/rtsp` | pull only | ANNOUNCE/RECORD 推流 |
| P0-9 | 租户 max_streams 强制 | 多租户 | 已实现（try_get_or_create） | 超限 publish 被拒 |
| P0-10 | event 录制触发策略 | 有 | alarm 自动触发 + pre/post API | 按 alarm/webhook 自动触发 |

## P1 功能缺口

| # | 缺口 | 说明 |
|---|---|---|
| P1-1 | HLS event/LLHLS 高级 | `#EXT-X-PART` 已有，缺完整低延迟配置矩阵 |
| P1-2 | WebRTC simulcast/SVC/DataChannel | 当前 WHIP/WHEP 基础 |
| P1-3 | cluster 完整一致性 | relay 会话、节点发现、心跳 |
| P1-4 | 告警指标扩展 | bitrate/subscribers/online 已支持；CPU/内存待补 |
| P1-5 | helper 插件补全 | alsa/v4l2/homekit/hiksdk/report 等 |

## P2 工程/验证

| # | 项 | 说明 |
|---|---|---|
| P2-1 | Linux/K8s 压力复测 | 当前 Docker 代理不可用，Windows 已验证 20K 流/观众 |
| P2-2 | 多机真实推流 | Windows 单机 10K RTMP 通过，20K 需多机 |
| P2-3 | fuzz/模糊测试 | RTMP/RTSP/GB28181 解析 |
| P2-4 | 长时间稳定性 | 24h 连续录制/播放 |

## 已提交证据

```text
lib 63 passed
tests 全部通过
10K 真实 RTMP 推流
20K debug 流 + 20K 观众
10K 观众订阅归零
```

## 建议顺序

1. P0-4/P0-6/P0-5 设备验证（需要硬件或模拟器）
2. P0-1/P0-3 编码扩展（需要样本流）
3. P0-9/P0-10 租户与事件闭环
4. P1/P2 压测与稳定性
