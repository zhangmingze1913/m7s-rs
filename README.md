# m7s-rs

**Rust 流媒体服务器引擎**：RTMP / RTSP / HTTP-FLV / HLS / WebRTC / SRT / GB28181 / WebTransport，
内置零拷贝 RingBuffer、分片 Dispatcher、Origin/Edge QUIC 集群、录制、截图、转码、房间与 Web SDK。

> **版本：v1.21.0（2026-12-17）**
> 24 h soak（100 推 + 1,000 拉）通过；与 Monibuca v6.0.0 beta 同机对标 CPU/RSS 均显著更低；
> 376 项全量测试通过；release gate READY。详见 [最新优化与复测](docs/OPTIMIZATION_1_21_0_2026-12-17.md)。

## 与 Monibuca 的关系

本仓库是**独立的 MIT 许可 Rust 实现**，参考 [monibuca.com](https://monibuca.com/) 公开文档与
v5 接口行为，同时兼容 v6 REST / 配置框架，**不是** Monibuca 官方源码或发行版。
Monibuca v6 为闭源商业产品，其源码/官方 Admin 前端不在本仓库中。

已在本机实机运行官方 `monibuca_v6_linux_amd64`（beta `6.0.0`）并做同机对照，见
[MONIBUCA_V6_HANDS_ON_2026-12-15.md](docs/MONIBUCA_V6_HANDS_ON_2026-12-15.md)。

## 亮点

- **8+ 协议**：RTMP/RTMPS、RTSP（TCP/UDP/组播/backchannel）、HTTP-FLV/WS-FLV、
  HLS（TS/fMP4/LL-HLS/AES/ABR/DVR）、WebRTC（WHIP/WHEP/BatchV2）、SRT、GB28181、WebTransport；
- **高性能数据面**：HTTP-FLV/WS-FLV 连接快速路径（`handle` future 77 KB→**1.7 KB**、`serve` 9.3 KB→**592 B**、普通 FLV 在途 **~2.3 KB**）+ SPMC RingBuffer + `Arc` 零拷贝 + 每流 hub 批量写 + 共享 backlog 快照 + **按码率自适应慢观众上限（16–256 KB）与 out 缓冲对象池**；
  （借鉴 Monibuca RingBuffer/Dispatcher 零拷贝原则）+ 无每观众读任务（hub `poll_read` 检测断连）
  + 自适应慢观众上限（16–256 KB，按码率）+ 分片 Dispatcher（`dispatcher_workers=0` 自动）；
- **高并发**：HTTP-FLV **30,000 观众全量成功**（峰值 RSS **410 MB**）、
  **50,000 观众全量成功**（含 **独立 Windows 压测机 → Kiri 服务端 50,000/50,000、峰值 789 MB**，0 错误）；
  80K/100K 尝试约 **64–65K 连接**（本机共置天花板、服务端 0 错误）；
  4,000 观众高码率扇出 **3.12 Gbps**；1,000 流 + 1,000 观众；24 h soak 1,000 观众稳定；
- **WaitQueue**：`[server] wait_timeout` 支持订阅先于发布（HTTP-FLV / WS-FLV / HLS `.m3u8`；
  HLS 等待超时后返回 404；默认 0 保持旧行为）；
- **Agora/Zego 兼容**：`web/adapters/` 浏览器适配包 + 服务端内嵌同源 `/adapters/{adapter_common,zego,agora}.js`；
  **真实 Chromium E2E 通过**（Zego WHEP 320×240 + WHIP 发布；Agora subscribe/play 320×240；流事件/质量事件）；
  Node 测试 44 assertions；WebRTC ICE 过滤 link-local 地址（`M7S_WEBRTC_IPV6=1` 可关）；
- **完整 API**：v5/Apifox 125 路由 + v6 REST（streams/proxies/tasks/system/plugins/aliases/secret）
  + `/config/` 配置框架 + RTP/PS + 内置 stress API；
- **可运维**：`/metrics`、告警、事件 SSE、RBAC/审计、JWT/API token/签名 URL、
  TOML+Env 配置与热重载、Docker/K8s、CLI 发布门禁。

## 性能对标（Kiri 4 vCPU，同机同压测工具，各 3 轮中位）

| 场景 | Monibuca v6.0.0 beta（默认 30 插件） | m7s-rs v1.18.0 | 对比 |
|---|---|---|---|
| 100 推 + 100 拉（20 s） | CPU 984 ticks、RSS 峰值 444 MB、100/100 | CPU **291** ticks、RSS **142 MB**、100/100 | CPU 3.38× 低、RSS 3.12× 低 |
| 1,000 观众（100 推 30 s + 拉 12 s） | CPU 3724 ticks、RSS 峰值 544 MB、1000/1000 | CPU **802** ticks、RSS **143 MB**、1000/1000 | CPU 4.64× 低、RSS 3.81× 低 |
| 5K / 10K 观众 | 默认 `max_connections=1000` 限制 | 5000/5000、10000/10000，0 错误 | 默认可承载更高并发 |

说明：v6 为官网 beta 默认配置（30 插件，未调优）；m7s-rs 为仓库默认配置（GB/ONVIF/录制关闭，
其余协议开启）。这是默认开箱对照，不是引擎极限对比。最新优化评估/全场景复测见
[OPTIMIZATION_1_21_0_2026-12-17.md](docs/OPTIMIZATION_1_21_0_2026-12-17.md)、[OPTIMIZATION_1_20_1_2026-12-17.md](docs/OPTIMIZATION_1_20_1_2026-12-17.md)、[OPTIMIZATION_1_20_0_2026-12-17.md](docs/OPTIMIZATION_1_20_0_2026-12-17.md)、[OPTIMIZATION_1_19_0_2026-12-17.md](docs/OPTIMIZATION_1_19_0_2026-12-17.md)、[OPTIMIZATION_1_18_0_2026-12-17.md](docs/OPTIMIZATION_1_18_0_2026-12-17.md)、
[OPTIMIZATION_1_17_0_2026-12-17.md](docs/OPTIMIZATION_1_17_0_2026-12-17.md)；适配层见 [ADAPTERS.md](docs/ADAPTERS.md)；
极限测试见 [EXTREME_1_7_4_2026-12-16.md](docs/EXTREME_1_7_4_2026-12-16.md)；
全链路见 [FULLCHAIN_1_7_3_2026-12-16.md](docs/FULLCHAIN_1_7_3_2026-12-16.md)。

## 协议支持

| 协议 | 推流 | 拉流 | 说明 |
|---|---:|---:|---|
| RTMP | ✅ | ✅ | 握手、chunk、AMF0、鉴权、GOP 缓存、RTMPS |
| RTSP | ✅ | ✅ | TCP/UDP、Digest、multicast、backchannel、H.264/H.265/AAC |
| HTTP-FLV | — | ✅ | HTTP / WebSocket-FLV；keyframe 门控；10K 并发 |
| HLS | — | ✅ | TS/fMP4、LL-HLS、AES-128、ABR、DVR/VoD、keyframe 对齐 + config 注入 |
| WebRTC | ✅ WHIP | ✅ WHEP | 独立 8082/8081；BatchV2、NACK/PLI、ICE UDP、TURN 配置 |
| SRT | ✅ | ✅ | HSv5、streamid、TS 解复用、egress、AES；默认 6000 |
| GB28181 | ✅ | ✅ | SIP UDP/TCP、Catalog、INVITE/Playback、RTP/PS、PTZ、级联、管理 API；真机未联调 |
| WebTransport | ✅ | ✅ | QUIC/HTTP3 datagram/stream 入流 + egress |
| RTP/PS API | ✅ | ✅ | `/rtp/send/ps`、`/rtp/receive/ps`、`/rtp/ps/list|stop` |
| ONVIF | — | ✅ | Device/Media2/PTZ/Events、WS-Security、Discovery、客户端、自动拉流 |

## 架构

```text
Publisher → 协议解析 → Stream
                         ├─ RingBuffer (SPMC, Arc 零拷贝, 固定容量)
                         ├─ Dispatcher (单读广播; 分片 worker 池, 默认 auto)
                         └─ GOP/config 缓存
Subscriber ← 协议编码 ← HTTP-FLV / HLS / RTMP / RTSP / WebRTC / SRT / GB28181
```

- **RingBuffer**：`ArcSwap` 交换帧引用，写入不阻塞读取；`gop_cache` 默认 256 tag；
- **Dispatcher**：`server.dispatcher_workers=0` 自动 = CPU 核数（上限 16）；`N` = 指定 worker 数；
  每流预计算分片索引；队列满回退内联广播；
- **HTTP-FLV hub**：每流一个 hub，单次读取 + 批量 `poll_write` 直写各观众；慢客户端丢帧不阻塞；
- **Keyframe 启动**：HTTP-FLV/HLS 等待关键帧；HLS 分片从关键帧开始并注入 SPS/PPS/config；
- **流生命周期**：`idle_timeout=30 s` 清理无观众且无新帧的流，保护 paused 流；
- **插件化**：31 个 workspace crate；动态/WASM 插件。

## 快速开始

```bash
# 构建（Rust 1.94 / edition 2024）
cargo build --release -p m7s-rs --bin m7s-rs
./target/release/m7s-rs --config config/server.toml

# Docker
docker build -t m7s-rs:1.7 .
docker compose up -d
```

推拉流示例：

```bash
# RTMP 推真实 H.264 + AAC
ffmpeg -re -f lavfi -i testsrc=size=640x360:rate=25 -f lavfi -i sine=frequency=440 \
  -c:v libx264 -preset ultrafast -tune zerolatency -c:a aac \
  -f flv rtmp://127.0.0.1:1935/live/test

# 播放
ffplay http://127.0.0.1:18080/flv/live/test.flv
ffplay http://127.0.0.1:18080/hls/live/test/index.m3u8
ffplay rtsp://127.0.0.1:8554/live/test
ffplay "srt://127.0.0.1:6000?streamid=subscribe:/live/test"

# WebRTC（WHEP 8081 / WHIP 8082；也兼容 v6 的 8180 路由）
curl -X POST http://127.0.0.1:8081/whep/live/test -H 'Content-Type: application/sdp' --data-binary @offer.sdp
ffmpeg -re -i input.mp4 -c:v libx264 -c:a opus -f whip http://127.0.0.1:8082/whip/live/test
# v6 快速上手写法（按 [webrtc] whip_bind/whep_bind 转发，默认 8082/8081；另有路径形式 /webrtc/{whip,whep}/live/test）
curl -X POST 'http://127.0.0.1:18080/webrtc/whip?app=live&stream=test' -H 'Content-Type: application/sdp' --data-binary @offer.sdp
curl -X POST 'http://127.0.0.1:18080/webrtc/whep?app=live&stream=test' -H 'Content-Type: application/sdp' --data-binary @offer.sdp
```

本地冒烟（含演示流/压测/内置 API）：

```bash
./target/release/m7s-rs --config config/server.toml --demo --duration 60
cargo build --release --example rtmp_push_load --example flv_pull_load
./target/release/examples/rtmp_push_load 'rtmp://127.0.0.1:1935/live/chain%d' 100 20 4000 40
./target/release/examples/flv_pull_load 'http://127.0.0.1:18080/flv/live/chain0.flv' 1000 12
curl 'http://127.0.0.1:18080/stress/api/push/rtmp/3?prefix=live/st_'
curl 'http://127.0.0.1:18080/stress/api/pull/flv/10?stream=live/st_0'
```

## 端口

| 端口 | 协议 | 配置 |
|---|---|---|
| 8180 | HTTP / API / FLV / HLS / Admin | `server.http_bind` |
| 1935 | RTMP / RTMPS | `server.rtmp_bind` / `rtmps_bind` |
| 8554 | RTSP | `rtsp.bind` |
| 6000/udp | SRT | `srt.listen`（与 WebRTC 错开） |
| 9000–9100/udp | WebRTC ICE 媒体 | `webrtc.port_range` |
| 8081 / 8082 | WHEP / WHIP | `webrtc.whep_bind` / `whip_bind` |
| 4443 | WebTransport | `webtransport.listen` |
| 50051 | gRPC | 固定 `0.0.0.0:50051`（gRPC 插件启用时；TLS 见 `tls.grpc`） |
| 9443/udp | QUIC 集群 | `M7S_QUIC_BIND`（默认 `0.0.0.0:9443`） |
| 8083 | ONVIF | 固定 `0.0.0.0:8083`（`M7S_ONVIF_ENABLED=0` 可关闭） |
| 5060/udp | GB28181 SIP | `gb28181.bind`（示例配置关闭；`M7S_GB28181_ENABLED` 可覆盖） |
| 30000/udp | GB28181 媒体端口 | `gb28181.media_port`（可配 `media_port_range`） |
| 10000–20000/udp | RTSP UDP RTP | `rtsp.udp_port_min/max` |

## 配置

TOML（`config/server.toml`）+ `M7S_*` 环境变量覆盖；`POST /api/config/file/update` 与
`PUT /config/{plugin}` 可校验并热重载（写回启动配置文件）。

```toml
[server]
http_bind = "0.0.0.0:8180"
rtmp_bind = "0.0.0.0:1935"
gop_cache = 256            # 约 10 s@25fps；长 GOP 请调大
idle_timeout = 30          # 无观众且无新帧的流清理秒数；0 关闭
wait_timeout = 0           # >0: 订阅先于发布时等待推流的秒数（WaitQueue）；0 关闭
dispatcher_workers = 0     # 0=auto CPU cores；N=worker 线程数（1=单线程分发）
backlog = 32768

[srt]
listen = "0.0.0.0:6000"    # 与 WebRTC 9000-9100 错开

[webrtc]
whep_bind = "0.0.0.0:8081"
whip_bind = "0.0.0.0:8082"
port_range = "udp:9000-9100"

[auth]
api_token = ""             # 生产必须设置
publish_key = ""
```

常用 env：`M7S_HTTP_BIND`、`M7S_RTMP_BIND`、`M7S_IDLE_TIMEOUT`、`M7S_DISPATCHER_WORKERS`、
`M7S_GOP_CACHE`、`M7S_RECORD_ENABLED`、`M7S_RECORD_DIR`、`M7S_SRT_LISTEN`、
`M7S_WAIT_TIMEOUT`、`M7S_GB28181_ENABLED`、`M7S_ONVIF_ENABLED`、`M7S_QUIC_BIND`、`M7S_MAX_CONNECTIONS`、
`M7S_PLUGINS_DISABLED` 等。运维与调优见 [OPERATIONS_1_0.md](docs/OPERATIONS_1_0.md)、
[FAQ.md](docs/FAQ.md)。

## API 与兼容性

完整对照见 [COMPATIBILITY.md](docs/COMPATIBILITY.md)。

- **v5/Apifox 125 路由**：`/api/*`（`{code,message,data}` 信封），评测见
  [APIFOX_API_EVALUATION_2026-12-13.md](docs/APIFOX_API_EVALUATION_2026-12-13.md)；
- **v6 REST**：`/v6/api/streams`（分页/详情/DELETE/subscribers/tracks/secret）、
  `/v6/api/proxies/pull|push`（CRUD + start/stop/enable/disable）、
  `/v6/api/tasks/tree` 与 `tasks/{id}/stop|restart`、`/v6/api/system/info|summary|health`、
  `/v6/api/plugins`、`/v6/api/aliases`（含 enable/disable）、`/webrtc/whip|whep`（8180 兼容）；
  未覆盖路径回退旧 `/api`；
- **配置框架**：`GET /config/`、`/config/global`、`/config/{plugin}`、`/config/schema/{plugin}`、
  `PUT /config/{plugin}`、`POST /config/validate`、`POST /config/reset/{plugin}`、
  `GET /config/debug`、`GET /config/page[/{plugin}]`；
- **RTP/PS**：`/rtp/send/ps`、`/rtp/receive/ps`、`/rtp/ps/list|stop`；
- **内置 stress**：`/stress/api/push|pull|stop|count|status`（上限 2000；大规模请用外部 examples）；
- **鉴权**：`Authorization: Bearer <api_token>` / `?token=`、JWT（`M7S_JWT_SECRET`）、
  `publish_key`、签名 URL（`secret`/`expire`）、admin 角色限制；
- **501**：仅 `/debug/api/tcpdump`（需主机抓包权限），见
  [API_UNSUPPORTED_2026-12-13.md](docs/API_UNSUPPORTED_2026-12-13.md)。

## 验证与稳定性

| 项目 | 结果 | 文档 |
|---|---|---|
| 24 h soak（100 推 + 1,000 拉） | 1000/1000、0 失败/0 读错误；RSS 峰值 38 MB；fd 1142；38.6 GB | [SOAK24_KIRI_2026-12-13.md](docs/SOAK24_KIRI_2026-12-13.md) |
| 全链路 100 推 + 100 拉（v1.12.0） | 100/100、0 失败、0 读错误；CPU 295/298 ticks、RSS 峰值 146.1 MB、max 18/18 ms | [OPTIMIZATION_1_12_0_2026-12-17.md](docs/OPTIMIZATION_1_12_0_2026-12-17.md) |
| 与 v6 同机对标（3 轮中位） | 100 推+100 拉 CPU 291 vs 984 ticks、RSS 142 vs 444 MB；1K CPU 802 vs 3724 ticks、RSS 143 vs 544 MB | [OPTIMIZATION_1_12_0_2026-12-17.md](docs/OPTIMIZATION_1_12_0_2026-12-17.md) |
| v6 文档能力核对 | 简介/快速上手/端口/配置/性能/API 逐项核对；补齐 8180 WHIP/WHEP 路由 | [MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md](docs/MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md) |
| 并发阶梯（1K/5K/10K） | 1000/5000/10000 全部成功、0 失败/0 读错误；max 111/435/761 ms、CPU 120/531/1078 ticks；10K 峰值 RSS **43.4 MB** | [OPTIMIZATION_1_12_0_2026-12-17.md](docs/OPTIMIZATION_1_12_0_2026-12-17.md) |
| 15 分钟全链路 soak（v1.7.3） | 100 推（4 KB/40 ms）+ 1,000 拉；0 失败；RSS 峰值 186.7 MB、fd 1120 | [FULLCHAIN_1_7_3_2026-12-16.md](docs/FULLCHAIN_1_7_3_2026-12-16.md) |
| 10 分钟全链路 soak（v1.9.0） | 100 推 + 1,000 拉；20 次采样全部 ok；RSS 峰值 **146.1 MB**、fd 1120、CPU 26,814 ticks | [OPTIMIZATION_1_9_0_2026-12-16.md](docs/OPTIMIZATION_1_9_0_2026-12-16.md) |
| 10 分钟全链路 soak（v1.10.0） | 20 次采样全部 ok；RSS 峰值 **147.7 MB**、结束 145.0 MB、fd 1120、CPU 27,694 ticks、0 错误 | [OPTIMIZATION_1_10_0_2026-12-16.md](docs/OPTIMIZATION_1_10_0_2026-12-16.md) |
| 10 分钟全链路 soak（v1.11.0） | 20 次采样全部 ok；RSS 峰值 **148.1 MB**、结束 145.3 MB、fd 1120、CPU 25,988 ticks、0 错误 | [OPTIMIZATION_1_11_0_2026-12-17.md](docs/OPTIMIZATION_1_11_0_2026-12-17.md) |
| 10 分钟全链路 soak（v1.12.0） | 20 次采样全部 ok；RSS 峰值 **147.0 MB**、结束 144.5 MB、fd 1120、CPU 27,936 ticks、0 错误 | [OPTIMIZATION_1_12_0_2026-12-17.md](docs/OPTIMIZATION_1_12_0_2026-12-17.md) |
| 极限观众（v1.16.0） | **30,000/30,000**（峰值 RSS **410 MB**、max 19.67 s、CPU 4370）；**独立 Windows 压测机 50,000/50,000**（0 错误、峰值 RSS **789 MB**、max 11.3–12.5 s）；**100K 尝试**共置约 64–65K 连接（~65K 本机天花板） | [OPTIMIZATION_1_16_0_2026-12-17.md](docs/OPTIMIZATION_1_16_0_2026-12-17.md) |
| 极限扇出/流数 | 100 推 + 4,000 观众：**3.12 Gbps**、0 错误、RSS 148 MB；1,000 流 + 1,000 观众：0 错误、RSS 91 MB、fd 1,020 | [OPTIMIZATION_1_12_0_2026-12-17.md](docs/OPTIMIZATION_1_12_0_2026-12-17.md) |
| WaitQueue 订阅先于发布 | FLV：200/545,001 B、缺失流 404@15.01 s；HLS `.m3u8`：200 `#EXTM3U`@4.77 s、缺失流 **404@15.05 s**；RTMP 播放天然创建/等待流；单测 376 全过 | [OPTIMIZATION_1_14_0_2026-12-17.md](docs/OPTIMIZATION_1_14_0_2026-12-17.md) |
| 认证/WS-FLV 快速路径 | `resolve_auth` 共享；token/JWT/租户/WS 观众走 `handle`**1,728 B** + `serve`592 B/`serve_ws`680 B（在途 ~2.3 KB，原始 79.3 KB → -97%）；租户 403/429、签名行为不变 | [OPTIMIZATION_1_15_0_2026-12-17.md](docs/OPTIMIZATION_1_15_0_2026-12-17.md) |
| Agora/Zego 适配层 | `web/adapters/` + 内嵌同源 `/adapters/*.js`：房间 WS + `/api/streams` 事件 + WHIP/WHEP + Track/设备/广播；Node **40 assertions**；**真实 Chromium E2E 通过**（Zego 320×240 + WHIP 发布 + streamEvents；Agora subscribe/play 320×240 + user-published；Zego 质量事件；fake 设备） | [ADAPTERS.md](docs/ADAPTERS.md) |
| FLV late-joiner 解码 | 真实 H.264/AAC 推流后加入：`frame=150` / `frame=125`；服务端 0 错误 | `tools/flv_latejoin_check_kiri.sh` |
| 真实 H.264/AAC E2E | HLS/RTSP 解码、hls.js 320×240 实际播放、WHEP/WHIP/BatchV2/FLV | [REAL_STREAM_E2E_2026-12-14.md](docs/REAL_STREAM_E2E_2026-12-14.md) |
| 浏览器 E2E | WHEP/WHIP/BatchV2/FLV/HLS（含 soak 负载） | [BROWSER_E2E_2026-12-13.md](docs/BROWSER_E2E_2026-12-13.md) |
| 协议/故障/半真实 | SRT/HLS/RTSP、故障注入、GB28181 边界、许可证审计 | [docs/README.md](docs/README.md) |
| v6 WHIP/WHEP 8180 E2E | ffmpeg WHIP 建流成功；Chromium WHEP 连接成功（142,893 B / 256 包） | [MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md](docs/MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md) |
| 全量测试 | **376 passed, 0 failed**；fmt/clippy/release gate 通过 | [DELIVERY_1_18_0.md](docs/DELIVERY_1_18_0.md)、[DELIVERY_1_17_0.md](docs/DELIVERY_1_17_0.md)、[DELIVERY_1_7_0.md](docs/DELIVERY_1_7_0.md) |

## 已知限制

- `tcpdump` 为唯一 501 接口；
- 未实现 JT1078、官方 Admin/三级上报运营大盘；Agora/Zego 兼容为浏览器适配包
  `web/adapters/` + 服务端内嵌同源 `/adapters/*.js`（`@monibuca/adapter-zego` / `@monibuca/adapter-agora`，
  房间 WS + WHIP/WHEP；Node 测试 44 assertions；**真实 Chromium E2E 通过**，fake camera/mic，
  物理摄像头未连接）；Zego `publishQualityUpdate`/`playQualityUpdate` 已实现；细粒度错误码、
  Web Audio 增益、真实物理设备/多浏览器 E2E 未覆盖；
- WaitQueue 覆盖 HTTP-FLV/WS-FLV/HLS `.m3u8`（HLS 缺失流等待超时后返回 404，
  `wait_timeout=0` 保持旧 200 空播放列表；HLS `.ts` 不等待）；RTMP 播放通过
  `try_get_or_create` + `play_loop` **天然支持订阅先于发布**（无超时/404）；
  自动 Opus→AAC 未实现（需编解码依赖/转码管线）；独立 IDR 列表评估后不引入（无分配扫描足够）；
  `out` 缓冲对象池已实现（hub 局部，≤8 个/≤64 KB）；`wait_timeout` 默认 0；
- 共置 4 vCPU 主机 80K/100K 尝试约 64–65K 连接（本机天花板）；**独立 Windows 压测机（i5-4210M 4 线程）
  已验证 50,000/50,000 全量成功**；100K 全量需 ≥2 台独立压测机（本环境仅一台 Windows 主机 + 一个 WSL）；
- 快速路径覆盖所有 GET HTTP-FLV / WS-FLV（含 token/JWT/租户/WS）；其它路由（API/HLS 等）仍走
  `handle_inner`（约 77 KB future）；FLV 观众路径 `handle` **1,728 B** + `serve` 592 B / `serve_ws` 680 B
  （在途 ~2.3 KB）；
- WHEP 首答在本机多接口环境约 15 s：v1.18 已过滤 IPv4/IPv6 link-local（`M7S_WEBRTC_IPV6=1` 可关，fe80 WARN 消除），
  但日志显示 `checking→connected` 本身 15 s（Pion ICE 重试/候选对），非 gather；适配层信令超时 30 s；
  生产建议单栈 IPv4/`public_ip`/`port_range`；Chromium 需 `--disable-features=WebRtcHideLocalIpsWithMdns`；
- jemalloc 未切换（musl 二进制、无 libjemalloc/离线 crate；30K 410 MB / 独立 50K 789 MB 已达标）；
- v6 代理元数据（name/on_start/enabled）为运行时注册表，重启按既有 DB restore；
- 配置为 TOML + Env + reload，不提供 Monibuca 的 YAML + DB 多层配置；
- GB28181/ONVIF 未真机联调；未覆盖 VLC/Safari；未做物理磁盘满/网络分区注入；
- 未与官方 v6 做同配置（裁剪插件）极限对比；本报告为默认配置同机对照。

## 仓库结构

```text
src/          引擎、HTTP/v6 API、集群、录制、监控、stress/RTP PS 等
crates/       31 个协议/插件 crate
examples/     压测与客户端示例
tests/        376 项单元/集成测试
web/          Admin / 播放器 / Web SDK
tools/        压测、E2E、探测、soak、对标脚本
config/       示例配置（server / cluster / 性能）
deploy/       K8s / Caddy / compose
docs/         现行文档；历史报告归档在 docs/archive/
```

## 交付与文档

- 交付清单：[DELIVERY_1_21_0.md](docs/DELIVERY_1_21_0.md)、[DELIVERY_1_20_1.md](docs/DELIVERY_1_20_1.md)、[DELIVERY_1_20_0.md](docs/DELIVERY_1_20_0.md)、[DELIVERY_1_7_0.md](docs/DELIVERY_1_7_0.md)
- 变更记录：[CHANGELOG.md](CHANGELOG.md)
- 文档索引：[docs/README.md](docs/README.md)；优化评估：[OPTIMIZATION_1_21_0_2026-12-17.md](docs/OPTIMIZATION_1_21_0_2026-12-17.md)、[OPTIMIZATION_1_20_1_2026-12-17.md](docs/OPTIMIZATION_1_20_1_2026-12-17.md)、[OPTIMIZATION_1_20_0_2026-12-17.md](docs/OPTIMIZATION_1_20_0_2026-12-17.md)、[OPTIMIZATION_1_19_0_2026-12-17.md](docs/OPTIMIZATION_1_19_0_2026-12-17.md)、[OPTIMIZATION_1_18_0_2026-12-17.md](docs/OPTIMIZATION_1_18_0_2026-12-17.md)、[OPTIMIZATION_1_17_0_2026-12-17.md](docs/OPTIMIZATION_1_17_0_2026-12-17.md)；适配层：[ADAPTERS.md](docs/ADAPTERS.md)；极限压测：[EXTREME_1_7_4_2026-12-16.md](docs/EXTREME_1_7_4_2026-12-16.md)；最终对标：[FINAL_BENCHMARK_1_19_0_2026-12-17.md](docs/FINAL_BENCHMARK_1_19_0_2026-12-17.md)
- 官方 v6 上手/对标：[MONIBUCA_V6_HANDS_ON_2026-12-15.md](docs/MONIBUCA_V6_HANDS_ON_2026-12-15.md)
- 兼容矩阵：[COMPATIBILITY.md](docs/COMPATIBILITY.md)
- 运维/FAQ/发布：[OPERATIONS_1_0.md](docs/OPERATIONS_1_0.md)、[FAQ.md](docs/FAQ.md)、[RELEASE_PROCESS.md](docs/RELEASE_PROCESS.md)
- Release Notes：[RELEASE_NOTES_1_21_0.md](docs/RELEASE_NOTES_1_21_0.md)、[RELEASE_NOTES_1_20_1.md](docs/RELEASE_NOTES_1_20_1.md)、[RELEASE_NOTES_1_20_0.md](docs/RELEASE_NOTES_1_20_0.md)（历史版本见 `docs/archive/`）

## 开发与测试

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
cargo build --release --offline --workspace --bins
powershell -NoProfile -ExecutionPolicy Bypass -File tools/release_check.ps1 -Version 1.21.0
```

贡献指南见 [CONTRIBUTING.md](CONTRIBUTING.md)，安全策略见 [SECURITY.md](SECURITY.md)。

## 许可

[MIT](LICENSE)。Monibuca 是其权利人的商标/产品；本项目与 Monibuca 官方无隶属关系。
