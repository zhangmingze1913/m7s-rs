# 协议与能力矩阵（2026-12-15，v1.3.0）

> 状态以当前代码与测试为准；历史差异分析见 [`archive/`](archive/)。

## 1. 协议矩阵

| 协议 | 推流 | 拉流 | 关键能力 | 验证 |
|---|---:|---:|---|---|
| RTMP | ✅ | ✅ | 握手、chunk、AMF0、publish/play、鉴权、GOP 缓存、RTMPS | 单元/集成 + ffmpeg |
| HTTP-FLV | — | ✅ | HTTP / WebSocket-FLV、GOP 缓存、keyframe 门控、seek/speed、10K 并发 | 1K/5K/10K、24 h soak |
| HLS | — | ✅ | TS/fMP4、LL-HLS、AES-128、ABR、DVR/VoD、keyframe 对齐 + config 注入 | ffmpeg 解码、hls.js 浏览器播放 |
| RTSP | ✅ | ✅ | TCP/UDP、Digest、multicast、backchannel、H.264/H.265/AAC、UDP 拉流 | 协议测试 + ffmpeg 60 帧 |
| WebRTC | ✅ WHIP | ✅ WHEP | WHIP/WHEP、BatchV2、NACK/PLI、ICE UDP、TURN 配置、VP8/H264/AV1/VP9 | 浏览器 E2E + soak 负载 |
| SRT | ✅ | ✅ | HSv5、streamid、MPEG-TS 解复用、egress、AES passphrase、默认 6000 | 协议测试 + ffmpeg 38 帧 |
| GB28181 | ✅ | ✅ | SIP UDP/TCP、REGISTER/Digest、Catalog、INVITE/Playback、RTP/PS、PTZ、录像查询、级联、管理 API | 46 项测试；真机未联调 |
| WebTransport | ✅ | ✅ | QUIC/HTTP3、datagram/stream MPEG-TS 入流、egress | 协议测试 |
| RTP/PS API | ✅ | ✅ | `/rtp/send/ps`、`/rtp/receive/ps`、`/rtp/ps/list|stop`、`/rtp/api/forward`、`/replay/ps/` | `tests/rtp_ps.rs` 环回 |
| 内置压测 API | ✅ | ✅ | `/stress/api/push|pull|stop|count|status`（合成流 + 内部 HTTP-FLV 客户端） | `tests/stress_api.rs` |
| v6 REST / config | ✅ | — | `/v6/api/streams|proxies|tasks|system|plugins|aliases|secret`、`/config/` 读写/schema/validate/reset/page | `tests/http_v6.rs`、`tools/v6_api_e2e_kiri.sh` |
| ONVIF | — | ✅ | Device/Media2/PTZ/Events、WS-Security、WS-Discovery、客户端、自动拉流 | mock 设备测试；真机未联调 |
| HomeKit | — | — | 插件骨架/发现 | 基础单元 |
| V4L2 / ALSA | — | — | Linux 采集插件 | 平台相关 |

## 2. 媒体与业务能力

| 能力 | 状态 | 说明 |
|---|---|---|
| MP4/fMP4/FLV/HLS 录制 | ✅ | 原生复用，HLS DVR 磁盘恢复/VoD 导出 |
| 截图 / SEI / 混流 / 转码 / 加密 | ✅ | 含 FFmpeg 可选链路与插件 |
| 集群 | ✅ | Origin/Edge、QUIC relay、节点/会话/故障切换 |
| 鉴权 | ✅ | API token、JWT、publish key、签名 URL、RBAC/审计 |
| 配置 | ✅ | TOML + 环境变量 + `/api/config/file/update` 热重载 |
| 房间/直播/会议/客服 | ✅ | WebSocket + HTTP API |
| Web SDK / 播放器 / Admin | ✅ | `web/` 资源；非 V6 运营大盘级前端 |
| 监控/告警 | ✅ | `/metrics`、`/api/sysinfo`、告警规则/事件/SSE |
| gRPC / TLS | ✅ | 50051、TLS/RTMPS/WSS |
| 数据库 | ✅ | SQLite 元数据、MySQL 用户、Redis 可选 |

## 3. 明确未实现（501）

- `/debug/api/tcpdump`（需 `CAP_NET_RAW`/主机抓包权限）
- 详见 [API_UNSUPPORTED_2026-12-13.md](API_UNSUPPORTED_2026-12-13.md)。

## 4. 验证边界

- GB28181、ONVIF 未使用真实设备/平台端到端；
- 未覆盖 VLC/Safari 等全部客户端；
- 真实磁盘满/网络分区故障注入未做；
- 浏览器端 WebTransport SDK 未纳入仓库。
