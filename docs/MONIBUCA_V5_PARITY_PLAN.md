# Monibuca v5 源码对齐规划（首轮）

日期：2026-12-09
参考源码：`../monibuca`（github.com/langhuihui/monibuca，Go v5）
目标：业务功能 1:1，吸收 v6 Rust 性能指标

## 已完成的源码对照结论

### Monibuca v5 插件

```text
cascade, crontab, debug, flv, gb28181, hiksdk, hls,
logrotate, mcp, mp4, onvif, preview, room, rtmp,
rtp, rtsp, sei, snap, srt, test, transcode, vmlog,
webrtc, webtransport
```

### m7s-rs 已有 crate

```text
rtmp, flv, hls, rtsp, srt, webrtc, webtransport,
gb28181, onvif, mp4, snap, transcode, sei, test,
cluster, crontab, debug, logrotate, live/meeting,
report, mix, crypto, homekit, alsa, v4l2
```

### 明确缺失/偏弱

| 能力 | Monibuca 源码 | m7s-rs 现状 | 优先级 |
|---|---|---|---|
| Annex-B 视频输出 | `api.go:84` `/api/stream/annexb/{path}`、`server.go:295` `/annexb/{path}` | **本轮已实现** | P0 |
| 视频/音频 Track SSE | `api.go:366/399` | 缺失 | P1 |
| 配置 JSON/YAML | `server.go:290-291` | 仅 reload | P1 |
| 存储 schema API | `server.go:296` `/api/storage/schemas` | 缺失 | P1 |
| MCP 服务 | `plugin/mcp/index.go`，SSE/Message | 缺失 | P2 |
| 预览页 | `plugin/preview/index.go` | 无对应页面 | P2 |
| 海康 SDK | `plugin/hiksdk`，需厂商 SDK | 缺失 | P3 |
| VictoriaMetrics 日志 | `plugin/vmlog` | 无 | P3 |
| 动态 Go 插件 | `plugin.go` 插件注册/热插拔 | 编译期 crate + WASM | P2 |
| 级联 | `plugin/cascade` | QUIC 集群/故障切换 | 已有差异 |
| 房间 | `plugin/room` | live/meeting | 已有差异 |

## 本轮已实现：Annex-B 输出

新增：

```text
GET /api/stream/annexb/{app}/{name}
GET /annexb/{app}/{name}
```

实现：

- 从 `Stream::cache_snapshot` 取最新 AVC config 与关键帧；
- AVC config 的 SPS/PPS 转 Annex-B 起始码；
- 关键帧 AVCC NAL 转 Annex-B；
- `Content-Type: application/octet-stream`。

实测：

```text
GET /api/stream/annexb/live/test
HTTP 200，15 bytes，起始码 00 00 00 01，SPS 0x67
```

代码：`src/http.rs` 的 `serve_annexb` / `append_avcc_config`。

## 实施步骤

### P0（本轮）Annex-B

- [x] 路由
- [x] SPS/PPS Annex-B
- [x] 关键帧 AVCC -> Annex-B
- [x] 运行验证

### P1 观测/配置 API

1. `/api/config/json/{name}`：返回当前配置节。
2. `/api/config/yaml/all`：返回脱敏后的全量 YAML。
3. `/api/storage/schemas`：返回存储 schema 列表（先静态）。
4. `/api/videotrack/sse/{path}`、`/api/audiotrack/sse/{path}`：SSE 推送帧元数据。

验收：curl 每个端点返回 200；SSE 连续两帧；无密钥泄漏。

### P2 MCP / preview / 动态插件

- MCP：JSON-RPC `tools/list`、`tools/call`，工具先做 `list_streams`、`get_stream`。
- preview：流列表 HTML，链接到 FLV/HLS/Annex-B。
- 动态插件：先做 manifest 扫描与 `/v6/api/plugins` 展示，再评估 dlopen。

### P3 厂商/日志

- hiksdk：需要海康 SDK 头文件/库；无 SDK 时返回明确未启用。
- vmlog：可选对接 VictoriaMetrics，不阻塞核心功能。

## 性能指标（v6 参考）

```text
100 路/1000 订阅：CPU 15%（8C，1.2 核），RSS 800MB
500 路/5000 订阅：CPU 45%（8C，3.6 核），RSS 3.5GB
单流 10,000+ 订阅
最大 10,000+ 路
```

m7s-rs 已有（低码率）：

```text
500×10 -> 5000/5000，2.4 核
1000×10 -> 10000/10000，3.26 核
2000×1 -> 2000/2000，3.3 核
```

对齐测试：同码率、同 4C/10G、同客户端，逐步补齐 100/500/1000 路官方 stress 矩阵。

## 测试与提交

- `cargo check -p m7s-rs` 通过。
- Annex-B 端点实测 200。
- 后续每个 P1 端点加集成测试后再提交。
