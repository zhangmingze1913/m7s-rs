# m7s-rs

**Rust 流媒体服务器引擎**：RTMP / RTSP / HTTP-FLV / HLS / WebRTC / SRT / GB28181 / WebTransport，
内置零拷贝 RingBuffer、Dispatcher 分发、Origin/Edge QUIC 集群、录制、截图、转码、房间与 Web SDK。

> **状态：v1.6.0（2026-12-15）。**
> 24 h soak（100 推 + 1,000 拉）通过；10K HTTP-FLV 并发通过；372 全量测试通过；release gate 通过。

## 与 Monibuca 的关系

本项目是**独立的 MIT 许可 Rust 实现**，参考 [monibuca.com](https://monibuca.com/) 的公开文档、
API 语义与 v5 接口行为，**不是** Monibuca 官方源码或发行版。Monibuca v6 为闭源商业产品，
其源码/前端/Admin 大盘不在本仓库中；本仓库不复制其代码。

官网审阅与差异对照见 [MONIBUCA_SITE_REVIEW_2026-12-15.md](docs/MONIBUCA_SITE_REVIEW_2026-12-15.md)。

## 协议支持

| 协议 | 推流 | 拉流 | 说明 |
|---|---:|---:|---|
| RTMP | ✅ | ✅ | 握手、chunk、publish/play、鉴权、GOP 缓存 |
| RTSP | ✅ | ✅ | TCP/UDP、Digest、multicast、backchannel 测试覆盖 |
| HTTP-FLV | — | ✅ | HTTP / WebSocket-FLV；keyframe 门控起播 |
| HLS | — | ✅ | TS/fMP4、LL-HLS、AES-128、master 多码率 |
| WebRTC | ✅ WHIP | ✅ WHEP | 独立端口 8082/8081；BatchV2 WebSocket |
| SRT | ✅ | ✅ | 推流/转发/加密；默认 UDP 6000 |
| GB28181 | ✅ | ✅ | SIP 信令、PS 媒体、目录/PTZ/录像/回放/管理接口；真实设备未联调 |
| WebTransport | ✅ | ✅ | QUIC/HTTP3 数据报与流 |

其他：ONVIF、HomeKit、V4L2、ALSA、MP4 录制与点播、截图、SEI、混流、转码、加密、
房间/Live/Meeting/客服、WASM 插件、动态插件、gRPC、Web SDK 与播放器。

## 核心架构

```text
Publisher → 协议解析 → Stream
                         ├─ RingBuffer (SPMC, Arc 零拷贝, 固定容量)
                         ├─ Dispatcher (单读广播, 可选分片 worker 池)
                         └─ 配置/keyframe 缓存
Subscriber ← 协议编码 ← HTTP-FLV / HLS / RTMP / RTSP / WebRTC / SRT / GB28181
```

- **RingBuffer**：SPMC、原子写位置、`ArcSwap` 交换帧引用，读不阻塞写；默认 `gop_cache=256`。
- **Dispatcher**：从 ring 读一次后广播；`server.dispatcher_workers=0` 时按流内联，
  `N>0` 时分片到 worker 池。
- **Keyframe 启动**：无关键帧时 HTTP-FLV 等待下一个 keyframe，避免发送不可解码视频；
  长 GOP 且缓存无关键帧时回退逐观众路径。
- **流生命周期**：`server.idle_timeout`（默认 30 s）清理无观众且无新帧的流，保护 paused 流与活跃观众。
- **插件化**：31 个 workspace crate，协议/工具/设备/房间分层；支持 WASM 与动态插件。

## 快速开始

### 构建

```bash
cargo build --release -p m7s-rs --bin m7s-rs
./target/release/m7s-rs --config config/server.toml
```

需要 Rust 2024 工具链（本仓库在 1.94 上验证）。Windows：
`rustup run 1.94-x86_64-pc-windows-msvc cargo build --release --offline`。

### Docker

```bash
docker build -t m7s-rs:1.1 .
docker run --rm \
  -p 8180:8180 -p 1935:1935 -p 8554:8554 \
  -p 6000:6000/udp -p 9000-9100:9000-9100/udp \
  -p 8081:8081 -p 8082:8082 -p 4443:4443 -p 50051:50051 \
  -v $PWD/config:/app/config m7s-rs:1.1
```

或参考 `docker-compose.yml`、`deploy/k8s/m7s-rs.yaml`。

### 推流 / 播放

```bash
# RTMP 推流
ffmpeg -re -f lavfi -i testsrc=size=640x360:rate=25 \
  -f lavfi -i sine=frequency=440 -c:v libx264 -preset ultrafast \
  -c:a aac -f flv rtmp://127.0.0.1:1935/live/test

# HTTP-FLV
ffplay http://127.0.0.1:8180/flv/live/test.flv

# HLS
ffplay http://127.0.0.1:8180/hls/live/test/index.m3u8

# WebRTC WHEP（8081）
curl -X POST http://127.0.0.1:8081/whep/live/test -H 'Content-Type: application/sdp' --data-binary @offer.sdp

# WebRTC WHIP 推流（8082）
ffmpeg -re -i input.mp4 -c:v libx264 -c:a opus \
  -f whip http://127.0.0.1:8082/whip/live/test

# RTSP
ffplay rtsp://127.0.0.1:8554/live/test

# SRT
ffplay "srt://127.0.0.1:6000?streamid=subscribe:/live/test"

# GB28181 已启用时：/gb28181/api/list 等（默认关闭）
```

本地压测/演示：

```bash
# 内置演示流（推 live/test）
./target/release/m7s-rs --config config/server.toml --demo --duration 60

# 压测工具（examples）
cargo build --release --example rtmp_push_load --example flv_pull_load
./target/release/examples/rtmp_push_load 'rtmp://127.0.0.1:1935/live/chain%d' 100 60 4000 40
./target/release/examples/flv_pull_load 'http://127.0.0.1:8180/flv/live/chain0.flv' 1000 60
```

## 端口

| 端口 | 协议 | 配置 |
|---|---|---|
| 8180 | HTTP / API / FLV / HLS / Admin | `server.http_bind` |
| 1935 | RTMP | `server.rtmp_bind` |
| 8554 | RTSP | `rtsp.bind` |
| 6000/udp | SRT | `srt.listen` |
| 9000–9100/udp | WebRTC ICE 媒体 | `webrtc.port_range` |
| 8081 / 8082 | WHEP / WHIP | `webrtc.whep_bind` / `whip_bind` |
| 4443 | WebTransport | `webtransport.listen` |
| 50051 | gRPC | `global tcp` |
| 9443/udp | QUIC 集群 | `cluster` / QUIC |
| 8083 | ONVIF | ONVIF 插件 |
| 10000–20000/udp | RTSP UDP RTP | `rtsp.udp_port_min/max` |

公网部署请按实际配置放行入站；WebRTC NAT 需设置 `webrtc.public_ip` 或 TURN。

## 配置

配置文件为 **TOML**（`config/server.toml`），不同于 Monibuca 官方 YAML；支持 `M7S_*` 环境变量覆盖。
优先级：环境变量 > 配置文件 > 默认值；`POST /api/config/file/update` 可校验 TOML 并热重载。

```toml
[server]
http_bind = "0.0.0.0:8180"
rtmp_bind = "0.0.0.0:1935"
gop_cache = 256            # 约 10 s@25fps；长 GOP 请调大
idle_timeout = 30          # 无观众且无新帧的流清理秒数；0 关闭
dispatcher_workers = 0     # 0=按流内联；N=分片 worker 池
backlog = 32768

[srt]
enabled = true
listen = "0.0.0.0:6000"    # 与 WebRTC 9000-9100 错开

[webrtc]
whep_bind = "0.0.0.0:8081"
whip_bind = "0.0.0.0:8082"
port_range = "udp:9000-9100"

[auth]
api_token = ""             # 生产必须设置
publish_key = ""           # 推流鉴权
```

常用环境变量：`M7S_HTTP_BIND`、`M7S_RTMP_BIND`、`M7S_IDLE_TIMEOUT`、
`M7S_DISPATCHER_WORKERS`、`M7S_GOP_CACHE`、`M7S_RECORD_ENABLED`、`M7S_RECORD_DIR`、
`M7S_RTSP_ENABLED`、`M7S_SRT_ENABLED`、`M7S_HLS_ENABLED`、`M7S_CLUSTER_ENABLED` 等。

完整配置与调优见 [OPERATIONS_1_0.md](docs/OPERATIONS_1_0.md)、[FAQ.md](docs/FAQ.md)。

## API 与鉴权

- 管理/业务 API：`/api/*`；v6 兼容别名：`/v6/api/*`（映射到 `/api/*`）；
- 集群 API：`/cluster/api/*`；gRPC：50051；
- Apifox 125 个 API 路由覆盖，评测见 [APIFOX_API_EVALUATION_2026-12-13.md](docs/APIFOX_API_EVALUATION_2026-12-13.md)；
- 常用：
  - `GET /api/summary`：流/订阅/字节汇总
  - `GET /api/streams`、`GET /api/stream/info/<app>/<name>`
  - `GET /api/sysinfo`、`GET /metrics`
  - `POST /api/record/start?stream=...&type=mp4`
  - `GET /api/alarm/list`、`GET /api/events/stream`
  - `GET /api/plugins`、`POST /api/plugins/toggle?name=...&enabled=1`
- 鉴权：
  - `auth.api_token`：`Authorization: Bearer <token>` 或 `?token=`；
  - JWT：`M7S_JWT_SECRET`，`POST /api/auth/login`；
  - 推流：`auth.publish_key`、签名 URL（`secret`/`expire`）；
  - 管理写操作按角色限制。

RTP/PS API：`GET /rtp/send/ps?stream=live/src&target=udp://127.0.0.1:5000`、
`GET /rtp/receive/ps?stream=live/dst&port=5000`、`GET /rtp/ps/list`、`GET /rtp/ps/stop?id=N`。

内置压测 API：`GET /stress/api/push/rtmp/2`、`GET /stress/api/pull/flv/10?stream=live/stress_0`、
`GET /stress/api/stop/push|pull`、`GET /stress/api/count|status`。

v6 REST 兼容：`GET /v6/api/streams?page=1&per_page=20`、`GET/DELETE /v6/api/streams/{streamPath}`、
`/v6/api/streams/{path}/subscribers|tracks/video|audio`、`/v6/api/system/info|summary|health`、
`/v6/api/plugins`、`/v6/api/aliases`、`/v6/api/streams/secret`（未覆盖路径回退旧 `/api`）。
另含 `/v6/api/proxies/pull|push` CRUD 与 `start|stop|enable|disable`、`/v6/api/tasks/tree` 与
`tasks/{id}/stop|restart`、别名 `enable|disable`。

配置框架：`GET /config/`、`/config/global`、`/config/{plugin}`、`/config/schema/{plugin}`、
`PUT /config/{plugin}`（增量合并+校验+保存+热重载）、`POST /config/validate`、
`POST /config/reset/{plugin}`、`GET /config/debug`、`GET /config/page[/{plugin}]`（只读 HTML）。

明确不支持（HTTP 501）：仅 `/debug/api/tcpdump`（需主机抓包权限）；
详见 [API_UNSUPPORTED_2026-12-13.md](docs/API_UNSUPPORTED_2026-12-13.md)。

## 集群

Origin-Edge，节点间 QUIC relay：

```bash
./target/release/m7s-rs --config config/cluster-origin.toml
./target/release/m7s-rs --config config/cluster-edge.toml
```

观测：

```bash
curl http://127.0.0.1:8180/cluster/api/status/local
curl http://127.0.0.1:8180/cluster/api/servers
curl http://127.0.0.1:8180/cluster/api/sessions
curl http://127.0.0.1:8180/cluster/api/relay/sessions
```

## 监控 / Admin / Web SDK

- `/metrics`（Prometheus 文本）、`/api/sysinfo`、`/api/streams`、`/api/alarm/*`、`/api/events/stream`；
- `/admin`（内置）+ `web/admin` 前端资源；`/admin-react`；
- `web/player.html`、`web/sdk.js`、`web/sdk_test.cjs`；
- 房间/直播/会议/客服：`/room/*`、`/api/live/*`、`/api/meeting/*`、`/api/customer-service/*`（按插件/配置）。
- 与 Monibuca V6 的“三级上报 + 三大运营大盘”相比，本仓库提供基础监控/告警/管理能力，
  不包含完整 V6 运营大盘。

## 插件与仓库结构

31 个 workspace crate：

- **核心**：`m7s-codec`、`m7s-sdk`、`m7s-config`、`m7s-pool`、`m7s-task`；
- **协议**：`m7s-plugin-rtmp`、`-rtsp`、`-flv`、`-hls`、`-webrtc`、`-srt`、`-gb28181`、`-webtransport`；
- **工具**：`-mp4`、`-snap`、`-transcode`、`-mix`、`-sei`、`-crypto`、`-debug`、`-logrotate`、`-report`、`-crontab`、`-test`；
- **设备/房间**：`-onvif`、`-homekit`、`-v4l2`、`-alsa`、`-live`、`-meeting`、`-cluster`。

```text
src/          引擎与 HTTP/集群/房间/录制/监控
crates/       协议与插件 crate
examples/     压测与客户端示例
tests/        集成测试（360 项）
web/          Admin / 播放器 / Web SDK
tools/        压测、E2E、探测、soak 脚本
docs/         架构、API、性能、运维、发布文档
config/       示例配置（server / cluster / 性能）
deploy/       K8s / Caddy
```

## 验证与性能

| 项目 | 结果 | 文档 |
|---|---|---|
| 24 h soak（100 推 + 1,000 拉） | 1000/1000 连接、0 失败、0 读错误；RSS 峰值 38 MB；fd 峰值 1142；38.6 GB | [SOAK24_KIRI_2026-12-13.md](docs/SOAK24_KIRI_2026-12-13.md) |
| 60 min soak v1.2（100 推 + 1,000 拉） | 100 流保持、fd 1122 稳定、RSS 峰值 31 MB、无退出/ERROR | [CHAIN_STRESS_2026-12-15.md](docs/CHAIN_STRESS_2026-12-15.md) |
| 30 min soak v1.3（100 推 + 1,000 拉） | 100 流保持、fd 1122 稳定、RSS 峰值 31 MB、无退出/ERROR | [FULLCHAIN_1_3_0_2026-12-15.md](docs/FULLCHAIN_1_3_0_2026-12-15.md) |
| 内置 stress API v1.4 | push 3 合成流 → pull 10 HTTP-FLV 客户端收到媒体；stop 后 count=0、streams=0；tcpdump 仍 501 | [FULLCHAIN_1_4_0_2026-12-15.md](docs/FULLCHAIN_1_4_0_2026-12-15.md) |
| 100 推 + 100 拉 v1.4 | CPU 309–328 ticks、RSS 150 MB、100/100、0 错误 | 同上 |
| RTP/PS API 真实流环回 | 551–610 RTP 包；H.264/AAC 解码 42 帧、无错误；send/receive 字节一致 | 同上 |
| 无 k3s 4 vCPU 全链路 | 100 推 + 100 拉：CPU 264–308 ticks，RSS 149–150 MB | [PURE_4VCPU_2026-12-14.md](docs/PURE_4VCPU_2026-12-14.md) |
| 10K HTTP-FLV | 10000/10000、0 错误、最大建连 1038 ms、CPU 1191 ticks | 同上 |
| 真实 H.264/AAC | HLS/RTSP ffmpeg 各解码 60 帧；浏览器 hls.js 320×240 实际播放；WHEP/WHIP/BatchV2/FLV 通过 | [REAL_STREAM_E2E_2026-12-14.md](docs/REAL_STREAM_E2E_2026-12-14.md) |
| 浏览器 E2E | WHEP/WHIP/BatchV2/FLV/HLS 通过（含 soak 负载下） | [BROWSER_E2E_2026-12-13.md](docs/BROWSER_E2E_2026-12-13.md) |
| 故障注入 | HTTP 畸形、kill publisher、活跃观众、非法录像目录、上游拉流失败 | [FAULT_INJECTION_2026-12-13.md](docs/FAULT_INJECTION_2026-12-13.md) |
| 全量测试 | 372 passed；fmt/clippy 通过 | [RELEASE_GATE_2026-12-14.md](docs/RELEASE_GATE_2026-12-14.md) |
| 许可证审计 | 417 crates.io 依赖，0 缺失，无 copyleft-only | [LICENSE_AUDIT_2026-12-13.md](docs/LICENSE_AUDIT_2026-12-13.md) |

性能说明：Kiri 环境自带 k3s，带后台负载时数据有波动；上表 4 vCPU 数据为冻结 k3s 后复测。

## 已知限制

- GB28181 真实设备/上级平台端到端未验证（无设备）；
- 1 个 501 接口（tcpdump，需主机抓包权限）；
- 无 ZEGO 兼容层、无 V6 级三级上报与运营大盘；
- 未实现 JT1078、官方 Admin/三级上报大盘与 ZEGO/Agora 适配层；v6 代理元数据（name/on_start/enabled）为运行时注册表，重启后按既有 DB 恢复；
- 真实磁盘满/网络分区物理故障注入未做；
- HLS/RTSP 已用 ffmpeg/hls.js 验证，未覆盖 VLC/Safari 等全部客户端；
- 配置格式为 TOML，与 Monibuca 官方 YAML 不通用。

## 文档索引

完整分类与归档见 [docs/README.md](docs/README.md)（现行文档 / 历史归档）；与 Monibuca 的差异复盘见 [MONIBUCA_V6_HANDS_ON_2026-12-15.md](docs/MONIBUCA_V6_HANDS_ON_2026-12-15.md)、[MONIBUCA_GAP_REVIEW_2026-12-15.md](docs/MONIBUCA_GAP_REVIEW_2026-12-15.md)。

- 架构与规划：[ROADMAP_1_0.md](docs/ROADMAP_1_0.md)、[ARCHITECTURE.md](docs/ARCHITECTURE.md)、[MONIBUCA_SITE_REVIEW_2026-12-15.md](docs/MONIBUCA_SITE_REVIEW_2026-12-15.md)
- API：[APIFOX_API_EVALUATION_2026-12-13.md](docs/APIFOX_API_EVALUATION_2026-12-13.md)、[API_UNSUPPORTED_2026-12-13.md](docs/API_UNSUPPORTED_2026-12-13.md)
- 性能/稳定性：[PERF_FULLCHAIN_KIRI_2026-12-13.md](docs/PERF_FULLCHAIN_KIRI_2026-12-13.md)、[CONCURRENCY_KIRI_2026-12-13.md](docs/CONCURRENCY_KIRI_2026-12-13.md)、[PURE_4VCPU_2026-12-14.md](docs/PURE_4VCPU_2026-12-14.md)、[SOAK24_KIRI_2026-12-13.md](docs/SOAK24_KIRI_2026-12-13.md)
- 验证：[REAL_STREAM_E2E_2026-12-14.md](docs/REAL_STREAM_E2E_2026-12-14.md)、[BROWSER_E2E_2026-12-13.md](docs/BROWSER_E2E_2026-12-13.md)、[HLS_RTSP_SRT_2026-12-13.md](docs/HLS_RTSP_SRT_2026-12-13.md)、[FAULT_INJECTION_2026-12-13.md](docs/FAULT_INJECTION_2026-12-13.md)
- 运维/发布：[OPERATIONS_1_0.md](docs/OPERATIONS_1_0.md)、[FAQ.md](docs/FAQ.md)、[RELEASE_PROCESS.md](docs/RELEASE_PROCESS.md)、[V0_9_RC_CHECKLIST.md](docs/V0_9_RC_CHECKLIST.md)
- Release Notes：[RELEASE_NOTES_1_6_0.md](docs/RELEASE_NOTES_1_6_0.md)、[RELEASE_NOTES_1_5_0.md](docs/RELEASE_NOTES_1_5_0.md)、[RELEASE_NOTES_1_4_0.md](docs/RELEASE_NOTES_1_4_0.md)、[RELEASE_NOTES_1_3_0.md](docs/RELEASE_NOTES_1_3_0.md)、[RELEASE_NOTES_1_2_0.md](docs/RELEASE_NOTES_1_2_0.md)、[RELEASE_NOTES_1_1_0.md](docs/RELEASE_NOTES_1_1_0.md)、[RELEASE_NOTES_1_0_1.md](docs/RELEASE_NOTES_1_0_1.md)、[RELEASE_NOTES_1_0.md](docs/RELEASE_NOTES_1_0.md)

## 开发与测试

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
cargo build --release --offline --workspace --bins

# 发布门禁
powershell -NoProfile -ExecutionPolicy Bypass -File tools/release_check.ps1 -Version 1.5.0
```

## 许可

[MIT](LICENSE)。Monibuca 是其权利人的商标/产品；本项目与 Monibuca 官方无隶属关系。
