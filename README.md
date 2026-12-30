# m7s-rs

**Rust 流媒体服务器引擎**：一个二进制提供 RTMP/RTMPS、RTSP、HTTP-FLV/WS-FLV、HLS、WebRTC
（WHIP/WHEP）、SRT、GB28181、WebTransport、RTP/PS 等协议，内置零拷贝 RingBuffer、分片 Dispatcher、
Origin/Edge QUIC 集群、录制、截图、转码、房间 IM、Agora/Zego 兼容适配层、完整 REST API 与运维能力。

> **版本：v1.38.0（2026-12-30）** · MIT · Rust 1.94+ / edition 2024
> 399 项全量测试通过 · 适配层 Node 55 assertions · 真实 Chromium + Firefox 160 全音视频 E2E
> 30K 观众 **433.7 MB** · 共置 **50K 全量 640.5 MB / 60K 全量 580.9 MB（放宽压测端口）** · 独立压测机 50K 全量 **789 MB** · 高码率扇出最高 **9.46 Gbps / 24K 观众**（本机阈值）
> 详见 [全场景基准](docs/FINAL_BENCHMARK_1_19_0_2026-12-17.md)、[v1.29 阈值复测](docs/THRESHOLD_1_29_0_2026-12-19.md)、[v1.22 阈值报告](docs/THRESHOLD_1_22_0_2026-12-18.md)、[v1.25 WHEP 15s 根因修复](docs/OPTIMIZATION_1_25_0_2026-12-19.md)、[v1.26 G.711→AAC + 回归对标](docs/OPTIMIZATION_1_26_0_2026-12-19.md)、[v1.27 WHIP 服务端码本收敛](docs/OPTIMIZATION_1_27_0_2026-12-19.md)、[v1.28 Firefox 多浏览器 E2E](docs/OPTIMIZATION_1_28_0_2026-12-19.md)、[v1.30 Firefox H264 全 A/V E2E](docs/OPTIMIZATION_1_30_0_2026-12-19.md)、[v1.31 WHIP VP8→H264](docs/OPTIMIZATION_1_31_0_2026-12-19.md)、[v1.32 `/api/streams` 直写序列化](docs/OPTIMIZATION_1_32_0_2026-12-19.md)、[v1.33 序列化收尾](docs/OPTIMIZATION_1_33_0_2026-12-19.md)、[v1.34 A/B 快速 JSON 追加](docs/AB_1_34_0_2026-12-21.md)、[v1.35 A/B BTreeMap + p99 选择](docs/AB_1_35_0_2026-12-21.md)、[v1.36 A/B 快速 RFC3339](docs/AB_1_36_0_2026-12-30.md) 与 [v1.38 A/B 响应缓冲复用](docs/AB_1_38_0_2026-12-30.md)。v1.37 候选已拒绝回退（见 docs/AB_1_37_0_2026-12-30_REJECTED.md）。

## 目录

- [与 Monibuca 的关系](#与-monibuca-的关系)
- [能力总览](#能力总览)
- [架构与数据面](#架构与数据面)
- [性能与设备容量阈值](#性能与设备容量阈值)
- [快速开始](#快速开始)
- [端口](#端口)
- [配置](#配置)
- [API 与兼容性](#api-与兼容性)
- [WebRTC 与 Agora/Zego 适配层](#webrtc-与-agorazego-适配层)
- [验证与稳定性](#验证与稳定性)
- [已知限制](#已知限制)
- [仓库结构](#仓库结构)
- [文档与发布](#文档与发布)
- [开发与测试](#开发与测试)
- [许可](#许可)

## 与 Monibuca 的关系

本仓库是**独立的 MIT 许可 Rust 实现**：参考 [monibuca.com](https://monibuca.com/) 的公开文档、
v5 接口与 v6 REST/配置行为，并兼容 v6 的常用路由与快速上手写法；**不是** Monibuca 官方源码或发行版。
Monibuca v6 为闭源商业产品，其源码/官方 Admin 前端不在本仓库中。

已在本机实机运行官方 `monibuca_v6_linux_amd64`（beta 6.0.0）做同机对照（默认 30 插件 vs 本仓库默认配置），
见 [MONIBUCA_V6_HANDS_ON_2026-12-15.md](docs/MONIBUCA_V6_HANDS_ON_2026-12-15.md)。

## 能力总览

### 协议

| 协议 | 推流 | 拉流 | 实现要点 |
|---|---:|---:|---|
| RTMP / RTMPS | ✅ | ✅ | 握手、chunk、AMF0、鉴权、GOP 缓存；RTMPS (`rtmps_bind`) |
| RTSP | ✅ | ✅ | TCP/UDP、Digest、组播、backchannel、H.264/H.265/AAC |
| HTTP-FLV / WS-FLV | — | ✅ | 快速路径；keyframe 门控；WaitQueue；自适应慢观众上限 |
| HLS | — | ✅ | TS/fMP4、LL-HLS、AES-128、ABR、DVR/VoD、keyframe 对齐、config 注入 |
| WebRTC | ✅ WHIP | ✅ WHEP | 独立 8081/8082；v6 8180 路由；BatchV2；NACK/PLI；ICE UDP；TURN |
| SRT | ✅ | ✅ | HSv5、streamid、TS 解复用、egress、AES；默认 6000 |
| GB28181 | ✅ | ✅ | SIP UDP/TCP、Catalog、INVITE/Playback、RTP/PS、PTZ、级联、管理 API（真机未联调） |
| WebTransport | ✅ | ✅ | QUIC/HTTP3 datagram/stream 入流 + egress |
| RTP/PS API | ✅ | ✅ | `/rtp/send/ps`、`/rtp/receive/ps`、`/rtp/ps/list|stop` |
| ONVIF | — | ✅ | Device/Media2/PTZ/Events、WS-Security、Discovery、自动拉流（真机未联调） |

### 功能

- **数据面**：SPMC RingBuffer（`ArcSwap` 交换、`Arc` 零拷贝）、分片 Dispatcher、每流 HTTP-FLV hub
  （单次读取 + 批量 `poll_write` 直写；无每观众读任务）、共享 backlog 快照、**按码率自适应慢观众上限
  （16–256 KB）**、`out` 缓冲对象池、连接 future 瘦身（`handle` 1.7 KB / `serve` 592 B，普通 FLV 在途 ~2.3 KB）；
- **订阅先于发布（WaitQueue）**：`[server] wait_timeout`（env `M7S_WAIT_TIMEOUT`）支持 HTTP-FLV / WS-FLV /
  HLS `.m3u8` 等待；HLS 缺失流等待超时返回 404；RTMP 播放天然支持（`try_get_or_create` + `play_loop`）；
- **鉴权**：API token / JWT（`M7S_JWT_SECRET`）/ `publish_key` / 签名 URL（`secret`+`expire`）/
  租户（`tenant`）/ admin 角色；HTTP-FLV/WS-FLV 观众走 `resolve_auth` 快速路径；
- **运维**：`/metrics`、告警、事件 SSE、RBAC/审计、TOML + Env 配置与热重载、Docker/K8s 部署清单、
  内置 stress API、CLI 发布门禁；
- **Web/适配层**：`/player` 播放器、`/admin` 管理页、`web/sdk.js`；`web/adapters/` 提供
  `@monibuca/adapter-zego` / `@monibuca/adapter-agora` 兼容层，并由服务端内嵌同源 `/adapters/*.js`；
- **插件化**：31 个 workspace crate（协议/房间/录制/截图/转码/直播/GB28181/ONVIF/SRT/WebTransport 等）；
  动态/WASM 插件。

## 架构与数据面

```text
Publisher → 协议解析 → Stream
                         ├─ RingBuffer (SPMC, Arc 零拷贝, 固定容量, gop_cache 默认 256 tag)
                         ├─ Dispatcher (单读广播; 分片 worker 池, dispatcher_workers=0 自动 CPU 核数)
                         └─ GOP/config 缓存
Subscriber ← 协议编码 ← HTTP-FLV / HLS / RTMP / RTSP / WebRTC / SRT / GB28181 / WebTransport
```

- **RingBuffer**：`ArcSwap` 交换帧引用，写入不阻塞读取；`for_each_recent` 无分配扫描最近窗口；
- **Dispatcher**：每流预计算分片索引；队列满回退内联广播；`dispatcher_workers=0` 自动（上限 16），
  `N` 指定 worker 数（`1` = 单线程分发）；
- **HTTP-FLV hub**：每流一个 hub，单次读取 + 批量 `poll_write` 直写各观众；慢客户端丢帧不阻塞；
  每 hub 计算近期码率 EMA（α=0.5），慢观众上限 `clamp(rate*3, 16 KiB, 256 KiB)`，可用
  `M7S_FLV_HUB_MAX_BUFFER` 固定覆盖；`out` 缓冲按 hub 局部池（≤8 个、容量 ≤64 KB）复用；
- **Keyframe 启动**：HTTP-FLV/HLS 等待关键帧；HLS 分片从关键帧开始并注入 SPS/PPS/config；
- **流生命周期**：`idle_timeout=30 s` 清理无观众且无新帧的流（保护 paused 流）；
- **WebRTC**：WHEP/WHIP 可独立端口或经 8180 `/webrtc/*` 代理；ICE 默认只收集默认路由接口（Linux
  `/proc/net/route`；`M7S_WEBRTC_INTERFACE=eth0,eth1` 覆盖）、过滤 link-local、默认 UDP4；
  `M7S_WEBRTC_PUBLIC_IP` 非空时才启用 NAT 1:1（`M7S_WEBRTC_IPV6=1` 恢复 UDP6）。

## 性能与设备容量阈值

> 环境：Kiri WSL2 Alpine，**4 vCPU / 3.9 GB RAM**（2026-12-18 重建），同机共置服务端 + 压测客户端；
> Windows 宿主 i5-4210M（2C4T/12 GB）。完整方法/原始数据见 [THRESHOLD_1_22_0_2026-12-18.md](docs/THRESHOLD_1_22_0_2026-12-18.md)
> 与 [FINAL_BENCHMARK_1_19_0_2026-12-17.md](docs/FINAL_BENCHMARK_1_19_0_2026-12-17.md)。
> 共置压测时压测客户端本身消耗 CPU/端口/内存，阈值低于“独立压测机 → 服务端”的结果。

### 设备容量速查（本轮实测）

| 场景 | 舒适/安全 | 已验证上限（干净） | 失败/退化边界 | 主要瓶颈 |
|---|---|---|---|---|
| HTTP-FLV 低码率观众（100 路 × 200 B/500 ms，60 s 建连） | **30,000**（11.3 s、421 MB） | **50,000**（0 错误、57.6 s 接近窗口上限） | 60,000 目标：仅 26,222 连接完成 | 同机压测客户端/连接风暴（服务端 CPU 13–15%、0 错误、API 1.4 ms） |
| 高码率扇出（100 路 × 4,000 B/40 ms ≈ 10 MB/s 入流，20 s） | **12,000–16,000**（8.8–9.5 Gbps） | **24,000 @ 9.46 Gbps**、0 错误、1.8 s | 30,000：`read_errors=4,004`、交付跌至 6.62 Gbps、峰值 RSS 1.41 GB | loopback/CPU 综合上限 ~9.5 Gbps |
| 流数 × 观众（每流 1 观众，RTMP 推 + HTTP-FLV 拉） | **≤4,000**（RSS 313 MB、API 86 ms） | **8,000 流 + 8,000 观众**（0 错误、0 读错误、632 MB、API 247 ms） | 本轮未触及 8K 上限（fd 8020） | fd（流数 +20）、`/api/streams` 大流表延迟 |
| 并发阶梯（100 流） | 10,000 观众（峰值 35.8 MB） | 10,000 全量、0 错误（max 742 ms） | 未测更高 | 连接数 |
| 独立压测机 50K | — | **50,000/50,000**、峰值 787.5 MB、max 12.7–13.1 s | — | 独立主机端口池（55K 动态端口 + 等 1–2 min 生效） |

### 详细结果

**HTTP-FLV 观众规模（30K–60K）**

| 目标 | 结果 | 峰值 RSS | max_connect | CPU ticks/61 s | API | 服务端错误 |
|---:|---|---:|---:|---:|---:|---:|
| 30,000 | 30,000/30,000、0 错误 | 421.5 MB | 11.27 s | 3,409 | 1.35 ms | 0 |
| 40,000 | 40,000/40,000、0 错误 | 445.3 MB | 34.37 s | 3,685 | 1.56 ms | 0 |
| 50,000 | 50,000/50,000、0 错误 | 350.0 MB | 57.61 s | 3,116 | 1.37 ms | 0 |
| 60,000 | 26,222 connected / 13,110 headers、278 failed | 381.6 MB | 57.68 s | 2,614 | 1.49 ms | 0 |

**高码率扇出（100 路 ~10 MB/s 入流，20 s）**

| 观众 | 吞吐 | CPU ticks | max_connect | 峰值 RSS | read_errors |
|---:|---:|---:|---:|---:|---:|
| 4,000 | 3.14 Gbps | 2,731 | 325 ms | 149 MB | 0 |
| 8,000 | 6.07 Gbps | 4,816 | 703 ms | 158 MB | 0 |
| 12,000 | 8.76 Gbps | 4,738 | 981 ms | 288 MB | 0 |
| 16,000 | 9.45 Gbps | 4,963 | 1.22 s | 166 MB | 0 |
| 24,000 | 9.46 Gbps | 5,154 | 1.80 s | 169 MB | 0 |
| 30,000 | 6.62 Gbps | 4,428 | 6.80 s | 1.41 GB | **4,004** |

**流数 × 观众（每流 1 观众）**：1,000→91.9 MB/340 ticks/API 14.8 ms；2,000→168 MB/558/19.7 ms；
4,000→321 MB/993/85.5 ms；8,000→632 MB/1,858/246.6 ms；全部 100% 成功、0 错误、fd=流数+20。

### 与 Monibuca v6 同机对标（3 轮中位，v1.19 数据面）

| 规模 | 指标 | Monibuca v6.0.0 beta（默认 30 插件） | m7s-rs | 对比 |
|---|---|---:|---:|---:|
| 100 推 + 100 拉 | CPU ticks | 955 | **280** | **3.41× 更少** |
| 100 推 + 100 拉 | RSS 峰值 | 457.2 MB | **146.3 MB** | **3.12× 更少** |
| 1,000 观众（100 推 30 s + 拉 12 s） | CPU ticks | 3,735 | **799** | **4.67× 更少** |
| 1,000 观众 | RSS 峰值 | 559.6 MB | **148.5 MB** | **3.77× 更少** |

双方拉流均 100/100、1000/1000 全量；v6 为官网 beta 默认配置（未调优），这是默认开箱对照，不是引擎极限对比。

## 快速开始

要求：Rust 1.94+（edition 2024）；或 Docker。

```bash
# 构建
cargo build --release -p m7s-rs --bin m7s-rs
./target/release/m7s-rs --config config/server.toml

# Docker
docker build -t m7s-rs:1.22.0 .
docker compose up -d

# 本地演示（内置演示流/压测/API）
./target/release/m7s-rs --config config/server.toml --demo --duration 60
```

推拉流：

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
```

负载测试（内置压测客户端）：

```bash
cargo build --release --example rtmp_push_load --example flv_pull_load
# 100 路推流（4 KB/40 ms），1000 个 HTTP-FLV 观众拉 20 s
./target/release/examples/rtmp_push_load 'rtmp://127.0.0.1:1935/live/chain%d' 100 20 4000 40 &
./target/release/examples/flv_pull_load 'http://127.0.0.1:18080/flv/live/chain0.flv' 1000 20
# 内置 stress API（上限 2000）
curl 'http://127.0.0.1:18080/stress/api/push/rtmp/3?prefix=live/st_'
curl 'http://127.0.0.1:18080/stress/api/pull/flv/10?stream=live/st_0'
```

## 端口

| 端口 | 协议 | 配置 |
|---|---|---|
| 8180 | HTTP / API / FLV / HLS / Admin / 适配层资源 | `server.http_bind` |
| 1935 | RTMP / RTMPS | `server.rtmp_bind` / `rtmps_bind` |
| 8554 | RTSP | `rtsp.bind` |
| 6000/udp | SRT | `srt.listen`（与 WebRTC 错开） |
| 9000–9100/udp | WebRTC ICE 媒体 | `webrtc.port_range` |
| 8081 / 8082 | WHEP / WHIP | `webrtc.whep_bind` / `whip_bind` |
| 4443 | WebTransport | `webtransport.listen` |
| 50051 | gRPC | 固定 `0.0.0.0:50051`（TLS 见 `tls.grpc`） |
| 9443/udp | QUIC 集群 | `M7S_QUIC_BIND`（默认 `0.0.0.0:9443`） |
| 8083 | ONVIF | 固定 `0.0.0.0:8083`（`M7S_ONVIF_ENABLED=0` 关闭） |
| 5060/udp、30000/udp | GB28181 SIP / 媒体 | `gb28181.bind`、`gb28181.media_port`（示例配置关闭） |
| 10000–20000/udp | RTSP UDP RTP | `rtsp.udp_port_min/max` |

## 配置

TOML（[config/server.toml](config/server.toml)）+ `M7S_*` 环境变量覆盖；`POST /api/config/file/update`、
`PUT /config/{plugin}` 可校验并热重载（写回启动配置文件）。

```toml
[server]
http_bind = "0.0.0.0:8180"
rtmp_bind = "0.0.0.0:1935"
gop_cache = 256            # 约 10 s@25fps；长 GOP 请调大
idle_timeout = 30          # 无观众且无新帧的流清理秒数；0 关闭
wait_timeout = 0           # >0: 订阅先于发布时等待推流秒数（WaitQueue）；0 关闭
dispatcher_workers = 0     # 0=auto CPU 核数；N=指定 worker 数
backlog = 32768

[srt]
listen = "0.0.0.0:6000"

[webrtc]
whep_bind = "0.0.0.0:8081"
whip_bind = "0.0.0.0:8082"
port_range = "udp:9000-9100"
# public_ip = ""           # 非空时启用 NAT 1:1 映射；默认公布真实接口 IP

[auth]
api_token = ""             # 生产必须设置
publish_key = ""
```

常用 env：`M7S_HTTP_BIND`、`M7S_RTMP_BIND`、`M7S_IDLE_TIMEOUT`、`M7S_DISPATCHER_WORKERS`、`M7S_GOP_CACHE`、
`M7S_RECORD_ENABLED`、`M7S_RECORD_DIR`、`M7S_SRT_LISTEN`、`M7S_WAIT_TIMEOUT`、`M7S_FLV_HUB_MAX_BUFFER`（固定
慢观众上限，最小 16 KB；默认按码率自适应 16–256 KB）、`M7S_GB28181_ENABLED`、`M7S_ONVIF_ENABLED`、
`M7S_QUIC_BIND`、`M7S_MAX_CONNECTIONS`、`M7S_PLUGINS_DISABLED`、`M7S_WEBRTC_PUBLIC_IP`、
`M7S_WEBRTC_INTERFACE`、`M7S_WEBRTC_IPV6`。运维与调优详见 [OPERATIONS_1_0.md](docs/OPERATIONS_1_0.md)、
[FAQ.md](docs/FAQ.md)。

## API 与兼容性

完整对照见 [COMPATIBILITY.md](docs/COMPATIBILITY.md)。

- **v5/Apifox 125 路由**：`/api/*`（`{code,message,data}` 信封），评估见
  [APIFOX_API_EVALUATION_2026-12-13.md](docs/APIFOX_API_EVALUATION_2026-12-13.md)；
- **v6 REST**：`/v6/api/streams`（分页/详情/DELETE/subscribers/tracks/secret）、
  `/v6/api/proxies/pull|push`（CRUD + start/stop/enable/disable）、`/v6/api/tasks/tree` 与
  `tasks/{id}/stop|restart`、`/v6/api/system/info|summary|health`、`/v6/api/plugins`、`/v6/api/aliases`、
  `/webrtc/whip|whep`（8180 兼容）；未覆盖路径回退旧 `/api`；
- **配置框架**：`GET /config/`、`/config/global`、`/config/{plugin}`、`/config/schema/{plugin}`、
  `PUT /config/{plugin}`、`POST /config/validate`、`POST /config/reset/{plugin}`、`GET /config/debug`、
  `GET /config/page[/{plugin}]`；
- **RTP/PS**：`/rtp/send/ps`、`/rtp/receive/ps`、`/rtp/ps/list|stop`；
- **内置 stress**：`/stress/api/push|pull|stop|count|status`（上限 2000；大规模请用外部 examples）；
- **大流数监控 API（v1.32 直写字节优化）**：`GET /api/summary`（原子聚合 `stats()`，8K 流 ~3–11 ms/125 B）、
  `GET /api/streams?brief=1`（8K 流中位 **34.8 ms**/1.16 MB）与默认 `/api/streams`（8K 流中位 **82.6 ms**/1.89 MB，
  较 v1.23 的 337/399 ms 分别快 ~9.7×/~4.8×；输出 JSON **逐字节不变**）；
  流 JSON 新增独立 IDR 索引字段 `idr_count`/`last_idr_ms`（brief 含 `idr_count`）；
- **鉴权**：`Authorization: Bearer <api_token>` / `?token=`、JWT（`M7S_JWT_SECRET`）、`publish_key`、
  签名 URL（`secret`/`expire`）、租户隔离、admin 角色限制；
- **tcpdump**：`GET /debug/api/tcpdump`（**admin**；需主机 `tcpdump` 与抓包权限）：`iface`、`packets`(1–5000)、
  `duration`(1–30 s)、`snaplen`、`filter`、`format=json|pcap`；默认返回 pcap（`X-Pcap-Packets`），
  `format=json` 返回 base64；二进制缺失返回 501 并提示安装或 `M7S_TCPDUMP`；
- **501**：仅 `/debug/api/tcpdump` 在主机无 `tcpdump` 二进制/无权限时返回（不再是硬编码）；
  历史 API 评估见 [API_UNSUPPORTED_2026-12-13.md](docs/API_UNSUPPORTED_2026-12-13.md)。

## WebRTC 与 Agora/Zego 适配层

- **WHEP/WHIP**：独立 8081/8082，或 8180 兼容路由：
  ```bash
  curl -X POST 'http://127.0.0.1:18080/webrtc/whip?app=live&stream=test' -H 'Content-Type: application/sdp' --data-binary @offer.sdp
  curl -X POST 'http://127.0.0.1:18080/webrtc/whep?app=live&stream=test' -H 'Content-Type: application/sdp' --data-binary @offer.sdp
  ```
- **WHIP 自动 Opus→AAC**：浏览器 WHIP 的 Opus 音频（`audio/opus`）自动经 Ogg Opus → ffmpeg AAC → FLV AAC
  标签写入流（`M7S_FFMPEG` 可指定 ffmpeg；非 Windows 优先 PATH 中的 `ffmpeg`，Windows 可用
  `node_modules/ffmpeg-static/ffmpeg.exe`）；RTMP/FLV/HLS 观众直接得到 AAC；`on_track` 按轨道 kind 分流，
 不再把音频当 H264 处理；H.264 视频 ingest 保持；**适配层 `whipPublish` 通过 `RTCRtpSender.getCapabilities`
  + `setCodecPreferences` 只保留 H264**，浏览器 fake camera 可发布 H.264 视频 + Opus→AAC 音频（v1.25 实测
  FLV 解码 `Video: h264 640×480 + Audio: aac (LC) 48000 Hz`）；ffmpeg WHIP H264+Opus 同样可用。
- **WHIP G.711 PCMU/PCMA→AAC（v1.26）**：`audio/pcmu`（payload 0）与 `audio/pcma`（payload 8）经
  `g711.rs` μ-law/A-law 解码 → s16le 8 kHz mono → ffmpeg AAC 48 kHz stereo → FLV AAC；按 mime 或
  payload_type 回退（实测 PCMU 的 TrackRemote mime 为空）；Chromium fake mic `?audio=pcmu|pcma` 实测
  `video=h264 audio=aac`，FLV 解码 `H.264 640×480 + AAC-LC 48000 Hz stereo`。
- **WHIP 服务端码本收敛（v1.27）**：WHIP `MediaEngine` 只注册可 ingest 的 H.264 + Opus/PCMU/PCMA；
  **直接标准 SDP（VP8-first offer）也会被 answer 成 H.264**（实测 answer `m=video ... 102 108`、无 VP8/VP9/AV1），
  不再依赖客户端 `setCodecPreferences`（适配层偏好保留）；`M7S_WHIP_ALL_CODECS=1` 可回退 Pion 全部默认码本。
- **WHIP VP8→H264 opt-in（v1.31）**：`M7S_WHIP_VP8=1` 时 WHIP 视频仅注册 VP8(96)，`ingest_vp8_video` 将 VP8 RTP
  聚帧 → IVF → ffmpeg libx264 → FLV AVC 标签（H264）；Chrome `H264=0`（VP8）与 Firefox 无 OpenH264 插件（VP8）
  均实测 stream `video=h264 audio=aac`、FLV 解码 H264 640×480/320×240 + AAC-LC 48k；默认仍 H264 直通（无转码）。
- **Agora/Zego 适配层**（`web/adapters/`，对应官网客户端 npm 适配包；`@monibuca/adapter-zego` /
  `@monibuca/adapter-agora`）：
  - 服务端内嵌同源资源：`/adapters/adapter_common.js`、`/adapters/zego.js`、`/adapters/agora.js`；
  - 房间 WS `/room/{room}/{user}` + `/api/streams` 轮询事件（`roomStreamUpdate`/`user-published`/...）；
  - WHIP 推流 / WHEP 拉流、本地/远端 Track、设备枚举、广播消息、Zego `publishQualityUpdate`/
    `playQualityUpdate`、可选 `prewarm()`；
  - **细粒度错误码**（`ERROR_CODES`: NETWORK 1001…WEBRTC 1011；`classifyHttp`/`adapterError`）→ Zego `error`
    事件 / Agora `exception` 事件；**Web Audio 真实增益**：`AgoraTrack.setVolume(0..100)` 经
    AudioContext→GainNode（gain=volume/100），播放时自动静音 `<audio>` 避免双声，close 释放图；
  - Node mock 测试 **55 assertions**；真实 Chromium headless E2E（ffmpeg 真实 H.264/AAC 推流 + fake
    camera/mic）**`errors: []`**：Zego 解码 320×240 + WHIP 发布成功；Agora subscribe/play 320×240；
    详见 [ADAPTERS.md](docs/ADAPTERS.md)；
  - **WHEP 15 s 延迟已修复（v1.25）**：根因是 WHEP HTTP handler 在返回 `201` 后仍等待 ICE `Connected`
    （最多 20 s）才退出；`/webrtc/whep` 反向代理对 `Connection: close` 响应要等 EOF 才转发，导致浏览器
    15 s 后才收到 answer，再触发其 ICE 回退计时。现把连接后等待与音视频 feed 全部移到后台任务，HTTP
    连接立即关闭；实测全新浏览器 WHEP `totalMs 2659`（原 17,668）、WHIP-first 后 WHEP `totalMs 152`
    （原 15,129），适配层 `prewarmMs 165 / playMs 155 / subscribeMs 142`（原 15,241/15,155/15,157），
    原始 `/webrtc/whep` `ms 9`、`errors: []`。Chromium 需 `--disable-features=WebRtcHideLocalIpsWithMdns`
    （见 [WEBRTC.md](docs/WEBRTC.md)、[OPTIMIZATION_1_25_0_2026-12-19.md](docs/OPTIMIZATION_1_25_0_2026-12-19.md)）。
- **WebTransport**：QUIC/HTTP3 datagram/stream；`web/player.html`、`web/sdk.js` 可用于浏览器播放。

## 验证与稳定性

| 项目 | 结果 | 文档 |
|---|---|---|
| 全量 Rust 测试 | **399 passed, 0 failed**；fmt/clippy `-D warnings`；release gate READY | [DELIVERY_1_38_0.md](docs/DELIVERY_1_38_0.md)、[DELIVERY_1_36_0.md](docs/DELIVERY_1_36_0.md) |
| 适配层 Node 测试 | **55 assertions passed**（common/zego/agora，含 prewarm/quality/错误码/Web Audio 增益） | [ADAPTERS.md](docs/ADAPTERS.md) |
| v1.25 WebRTC 修复 | **WHEP 15 s → 152 ms**（WHIP-first 后）/ 2.66 s（全新连接）；`fetch-done 146 ms`；适配层 prewarm165/play155/subscribe142 ms；浏览器 WHIP 音视频 FLV 解码 h264 640×480 + AAC LC 48k；FLV hub 保留 AAC ASC | [OPTIMIZATION_1_25_0_2026-12-19.md](docs/OPTIMIZATION_1_25_0_2026-12-19.md) |
| v1.26 G.711 + 容量回归（默认分配器） | PCMU/PCMA→AAC 均实测 `video=h264 audio=aac`；30K `30000/30000` 0 错误（峰值 433.7 MB）、8K 流+8K 观众 80 组全 100/100（672 MB）、24K 高码率扇出 `24000/24000` 0 错误 20.69 GB（689.8 MB）；WHEP 169 ms；适配层 E2E `errors: []` | [OPTIMIZATION_1_26_0_2026-12-19.md](docs/OPTIMIZATION_1_26_0_2026-12-19.md) |
| v1.27 WHIP 服务端码本收敛 | 直接 SDP（`H264=0`）answer 视频仅 `102 108`，`video=h264 audio=aac bytes=172853 idr=5`，FLV 解码 H264 640×480 + AAC-LC 48k；PCMU + 过滤 `bytes=186462`；ffmpeg WHIP / 适配层 E2E / WHEP 155 ms 全部回归；`M7S_WHIP_ALL_CODECS=1` 回退 | [OPTIMIZATION_1_27_0_2026-12-19.md](docs/OPTIMIZATION_1_27_0_2026-12-19.md) |
| v1.28 Firefox 多浏览器 E2E + audio-only WHEP 修复 | Firefox 160 headless：WHEP audio-only `201 / connected / inbound 16,065 B / 150 包 / ms 2826`；WHIP audio-only `201 / connected`，stream `audio=aac bytes=17720`，FLV 解码 AAC-LC 48k stereo；Chrome 适配层回归 `errors: []`、prewarm296/play154/subscribe155、RAW_WHEP 15 ms | [OPTIMIZATION_1_28_0_2026-12-19.md](docs/OPTIMIZATION_1_28_0_2026-12-19.md) |
| v1.29 全场景复测（默认分配器，4 vCPU / 10.9 GB） | 30K `30000/30000` 433.7 MB；**50K `50000/50000`** 640.5 MB / 49.0 s；**60K `60000/60000`**（压测机端口 1024-65535）580.9 MB / 71.9 s；默认端口下 60K 53,886/60,000 为客户端端口上限；8K 流 672 MB；24K 扇出 689.8 MB / 20.69 GB；全部 0 错误 | [THRESHOLD_1_29_0_2026-12-19.md](docs/THRESHOLD_1_29_0_2026-12-19.md) |
| v1.30 Firefox 160 全音视频 E2E（OpenH264 GMP 2.6.0） | Firefox WHEP H264+AAC：201/connected，video `framesDecoded 64` 320×240、inbound 198,455 B/435 包；Firefox WHIP A/V：201/connected，answer H264 `126 105`，stream `video=h264 audio=aac bytes=65921`，FLV 解码 H264 320×240 30fps + AAC-LC 48k；无插件自动回退 audio-only | [OPTIMIZATION_1_30_0_2026-12-19.md](docs/OPTIMIZATION_1_30_0_2026-12-19.md) |
| v1.31 WHIP VP8→H264 opt-in（`M7S_WHIP_VP8=1`） | Chrome VP8：answer `m=video ... 96` → stream `video=h264 audio=aac bytes=436216 idr=4`，FLV 解码 H264 640×480 + AAC-LC 48k；Firefox 无 OpenH264（VP8）：stream `bytes=20522`，FLV 解码 H264 320×240 30fps + AAC-LC 48k（185 帧/6.23s）；默认 H264 直通不变 | [OPTIMIZATION_1_31_0_2026-12-19.md](docs/OPTIMIZATION_1_31_0_2026-12-19.md) |
| v1.32 `/api/streams` 直写序列化优化 | 同进程 8K 微基准 full 121.20→20.10 ms（-83.4%）、brief 56.09→8.91 ms（-84.1%），字节相同；真实 8K 流：`/api/streams` 中位 82.6 ms（4.8×）、`?brief=1` 34.8 ms（9.7×）、`/api/summary` 2.6–11 ms；峰值 RSS 664,668 KB（-3.4%）、CPU 2,021 ticks（-10.3%）、0 错误；新增 2 项逐字节对比测试 | [OPTIMIZATION_1_32_0_2026-12-19.md](docs/OPTIMIZATION_1_32_0_2026-12-19.md) |
| v1.33 `/api/streams` 序列化收尾（rfc3339 直写/精确预分配/缩短读锁） | 同进程 8K 微基准 old→new：full 117.50→13.64 ms（-88.4%，8.6×）、brief 51.83→7.54 ms（-85.4%，6.9×），字节相同；对比 v1.32 new：full 20.10→13.64 ms（-32.1%）、brief 8.91→7.54 ms（-15.4%）；真实 8K HTTP 两次运行受负载波动（load 9.93/15.34），full 中位 48.7–100.7 ms、brief 49.9–58.6 ms，未观察到稳定端到端提升/回归；80 组全 100/100、0 错误；新增 1 项时间格式测试 | [OPTIMIZATION_1_33_0_2026-12-19.md](docs/OPTIMIZATION_1_33_0_2026-12-19.md) |
| **v1.34 A/B：快速 JSON 追加**（字符串快速转义路径 + 手工十进制 `push_u64`） | 基线 v1.33 vs 候选 v1.34（A-B-B-A）：同进程 8K 微基准中位 full 20.46→**15.83 ms（-22.6%）**、brief 9.75→**7.92 ms（-18.7%）**；真实 HTTP 8K 流（无观众，24 样本）：full 36.5→**35.9 ms（-1.6%）**、brief 31.5→**28.6 ms（-9.2%）**、summary 未改 3.2 vs3.1 ms（噪声）；全部 8000 流、0 服务端错误、响应大小 A/B 相同；**达/超上一版本→保留发布** | [AB_1_34_0_2026-12-21.md](docs/AB_1_34_0_2026-12-21.md) |
| **v1.35 A/B：BTreeMap 有序流表 + p99 O(n) 选择** | 基线 v1.34 vs 候选 v1.35（A-B-B-A）：p99 算法 8K 流 ×样本 2/64/256/1024/4096 分别 **-65.8%/-84.0%/-74.5%/-75.8%/-77.7%**；同进程微基准 full 13.64→**8.75 ms（-35.8%）**、brief 6.75→**3.57 ms（-47.1%）**；真实 HTTP 8K 流：full 36.8→**30.7 ms（-16.6%）**、brief 28.5→**15.4 ms（-46.0%）**；全部 8000 流、0 服务端错误；**超上一版本→保留发布** | [AB_1_35_0_2026-12-21.md](docs/AB_1_35_0_2026-12-21.md) |
| **v1.36 A/B：快速 RFC3339 时间直写** | 基线 v1.35 vs 候选 v1.36（A-B-B-A，Kiri 重置后重建基线）：同进程 8K 微基准 full 8.58→**6.72 ms（-21.7%）**、brief 3.44→3.40 ms（未改，噪声）；真实 HTTP 8K 流 full 22.9→**17.1 ms（-25.3%）**、min 17.5→12.9、p95 42.1→21.0；brief/summary 未改无稳定退化；CPU ticks 增量约 -17.6%（辅助）；所有运行 8000 流、0 服务端错误；**保留发布** | [AB_1_36_0_2026-12-30.md](docs/AB_1_36_0_2026-12-30.md) |
| **v1.38 A/B：`/api/streams` 响应缓冲复用池**（Windows 实体机原生） | 同进程复用微基准 full -6.4%、brief -7.3%；实体机真实 HTTP 两轮：full 16.6→**13.0 ms（-21.7%）**、16.7→**13.5 ms（-19.2%）**；40 样本 brief 12.7→**11.0 ms（-13.4%）**（首轮 brief 偏高为噪声）、summary 不变；A-B-B-A、RSS ~707–722 MB、0 服务端错误；**保留发布 v1.38.0**（v1.37 已拒绝回退） | [AB_1_38_0_2026-12-30.md](docs/AB_1_38_0_2026-12-30.md) |
| v1.24 差异功能 | tcpdump 实测 8 包/1071 B pcap、二进制 pcap 200；IDR 索引 `idr_count/last_idr_ms`；WHIP Opus→AAC（浏览器 audio-only `audio_codec=aac`、ffmpeg WHIP 音视频 FLV 解码 `Audio: aac 48k`）；jemalloc 可选 feature | [OPTIMIZATION_1_24_0_2026-12-18.md](docs/OPTIMIZATION_1_24_0_2026-12-18.md) |
| 真实浏览器 E2E | `errors: []`；Zego 320×240 + WHIP 发布；Agora 320×240 + user-published；Chromium 158 headless | [OPTIMIZATION_1_21_0_2026-12-17.md](docs/OPTIMIZATION_1_21_0_2026-12-17.md) |
| 30K / 40K / 50K / 60K 观众阈值 | 30K 全量 421 MB；50K 全量（57.6 s）；60K 仅 26,222 连接 → 共置阈值 ~50K | [THRESHOLD_1_22_0_2026-12-18.md](docs/THRESHOLD_1_22_0_2026-12-18.md) |
| 高码率扇出阈值 | 24K 观众 **9.46 Gbps** 干净通过；30K `read_errors=4,004` 退化 | [THRESHOLD_1_22_0_2026-12-18.md](docs/THRESHOLD_1_22_0_2026-12-18.md) |
| 流数 × 观众阈值 | 8,000 流 + 8,000 观众全量、0 错误、632 MB；v1.23 优化后 `/api/summary` 20.5 ms、`?brief=1` 337 ms（默认 399 ms） | [THRESHOLD_1_22_0_2026-12-18.md](docs/THRESHOLD_1_22_0_2026-12-18.md)、[OPTIMIZATION_1_23_0_2026-12-18.md](docs/OPTIMIZATION_1_23_0_2026-12-18.md) |
| 独立 Windows 50K | **50,000/50,000**、峰值 787.5 MB、max 12.7–13.1 s、0 错误（首跑需等端口范围生效 1–2 min） | [FINAL_BENCHMARK_1_19_0_2026-12-17.md](docs/FINAL_BENCHMARK_1_19_0_2026-12-17.md) |
| 并发阶梯（100 流） | 1K/5K/10K 全量、0 错误；10K 峰值 35.8 MB；max 100/399/742 ms | [FINAL_BENCHMARK_1_19_0_2026-12-17.md](docs/FINAL_BENCHMARK_1_19_0_2026-12-17.md) |
| 全链路 100 推 + 100 拉 | 100/100、0 错误；RSS 峰值 142.6 MB；CPU 361 ticks；API 2.5→7.2 ms | [THRESHOLD_1_22_0_2026-12-18.md](docs/THRESHOLD_1_22_0_2026-12-18.md) |
| WaitQueue | FLV `200`/797,668 B/20 s；HLS `200`/73 B/4.76 s；缺失流 FLV 404@15.03 s、HLS 404@15.05 s；0 错误 | [THRESHOLD_1_22_0_2026-12-18.md](docs/THRESHOLD_1_22_0_2026-12-18.md) |
| HLS / SRT 真实推流解码 | HLS 320×240 解码 55 帧；SRT→FLV 解码 38 帧；0 错误 | [THRESHOLD_1_22_0_2026-12-18.md](docs/THRESHOLD_1_22_0_2026-12-18.md) |
| 24 h soak（100 推 + 1,000 拉） | 1000/1000、0 失败/0 读错误；RSS 峰值 38 MB；38.6 GB 交付 | [SOAK24_KIRI_2026-12-13.md](docs/SOAK24_KIRI_2026-12-13.md) |
| 15 分钟 / 10 分钟全链路 soak | 100 推 + 1,000 拉；0 失败；RSS 峰值 146–187 MB | [FULLCHAIN_1_7_3_2026-12-16.md](docs/FULLCHAIN_1_7_3_2026-12-16.md)、[OPTIMIZATION_1_9_0_2026-12-16.md](docs/OPTIMIZATION_1_9_0_2026-12-16.md) |
| 浏览器/协议 E2E | WHEP/WHIP/BatchV2/FLV/HLS、hls.js 320×240 播放、RTSP/RTMP/FLV 解码、SRT、GB28181 边界 | [REAL_STREAM_E2E_2026-12-14.md](docs/REAL_STREAM_E2E_2026-12-14.md)、[BROWSER_E2E_2026-12-13.md](docs/BROWSER_E2E_2026-12-13.md)、[docs/README.md](docs/README.md) |
| v6 文档/路由兼容 | 简介/快速上手/端口/配置/性能/API 逐项核对；补齐 8180 WHIP/WHEP 路由 | [MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md](docs/MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md) |

## 已知限制

- **WHEP 15 s 延迟已于 v1.25 修复**（根因：HTTP handler 等待 ICE 连接才关闭响应连接，代理等待 EOF；
  已改为后台任务，实测 152 ms–2.66 s）；真实桌面 Chrome/Edge 未验证；
- **共置 50K 全量**（v1.29：49.0 s、640.5 MB）；**60K 全量**需压测/客户端侧放宽 `ip_local_port_range=1024 65535` + `tcp_tw_reuse=1` + ≥90 s 窗口（v1.29：71.9 s、580.9 MB）；默认 `15000-65000` 时 60K 停在 53,886/60K 属客户端本地端口上限（服务端 0 错误）；100K 全量需 ≥2 台独立压测机/多源 IP（独立 Windows 50K 全量已验证）；
- **高码率扇出 ~9.5 Gbps 为本机上限**（24K 干净、30K 退化）；
- **8K 流时 `/api/streams` 完整响应 v1.32 实测中位 82.6 ms / 1.89 MB**（v1.23 为 399 ms/1.61 MB；差异含 v1.24 新增
  IDR 字段）；`?brief=1` 34.8 ms / 1.16 MB；`/api/summary` ~3–11 ms/125 B；更高流数仍需关注 fd 上限与 API 拉取频率；
- 未实现 JT1078、官方 Admin/三级上报运营大盘；Agora/Zego 为浏览器适配包（Node 55 assertions + Chromium E2E）；
  **多浏览器 E2E** 已覆盖 Firefox 160 headless 全音视频：安装 Cisco OpenH264 GMP 2.6.0 插件后，Firefox WHEP 解码
  H264（实测 64 帧 320×240）+ AAC，Firefox WHIP 发布 H264 320×240 + Opus→AAC（FLV 可解码）；无插件时自动回退
  audio-only WHEP/WHIP（v1.28 已测）；**真实物理摄像头/麦克风仍未覆盖**（Chromium/Firefox 均 fake device）；
  细粒度错误码与 Web Audio 增益已实现；
- **浏览器 WHIP 视频**：v1.27 服务端 answer 只含 H.264（含 H.264 的标准 SDP 自动协商 H.264；适配层偏好保留）；
  仅协商 **VP8** 的客户端可启用 `M7S_WHIP_VP8=1` 由服务端转码 VP8→H264（v1.31，opt-in）；仅协商 **VP9/AV1**
  的客户端仍无法视频 ingest；音频 Opus/PCMU/PCMA→AAC 不受影响；`M7S_WHIP_ALL_CODECS=1` 可恢复默认码本；
- WaitQueue 覆盖 HTTP-FLV/WS-FLV/HLS `.m3u8`（HLS `.ts` 不等待）；RTMP 播放天然支持订阅先于发布；
  `wait_timeout` 默认 0；
- 自动 **Opus→AAC 已实现**（WHIP 音频：Ogg Opus→ffmpeg AAC→FLV AAC；需 `ffmpeg` 在 PATH 或 `M7S_FFMPEG`）；
  **独立 IDR 索引已实现**（`idr_index` 64 条，`idr_count/last_idr_ms`，`cache_snapshot` 优先使用）；
  `out` 缓冲对象池已实现；**jemalloc 可选 feature**（Linux：`apk add jemalloc jemalloc-dev` +
  `--features jemalloc`；默认关闭，不新增 crate；实测见 v1.24 报告）；
- 快速路径覆盖所有 GET HTTP-FLV / WS-FLV（含 token/JWT/租户/WS）；其它路由仍走 `handle_inner`（约 77 KB future）；
- GB28181/ONVIF 未真机联调；未覆盖 VLC/Safari；未做物理磁盘满/网络分区注入；
- v6 代理元数据（name/on_start/enabled）为运行时注册表，重启按既有 DB restore；配置为 TOML + Env + reload，
  不提供 Monibuca 的 YAML + DB 多层配置；未与官方 v6 做同配置（裁剪插件）极限对比，本报告为默认配置同机对照。

## 仓库结构

```text
src/          引擎、HTTP/v6 API、集群、录制、监控、stress/RTP PS、WebRTC 代理等
crates/       31 个协议/插件 crate（rtmp/rtsp/hls/srt/webrtc/webtransport/gb28181/onvif/live/meeting/...）
examples/     压测与客户端示例（rtmp_push_load、flv_pull_load、whep_client、quic_* 等）
tests/        399 项单元/集成测试
web/          Admin / 播放器 / Web SDK / adapters（Agora/Zego 兼容层 + Node 测试）
tools/        压测、阈值、E2E、探测、soak、v6 对标脚本与浏览器测试页面
config/       示例配置（server.toml / cluster / 性能）
deploy/       K8s / Caddy / compose 部署清单
docs/         现行设计/优化/对标/阈值/运维文档；历史报告归档在 docs/archive/
```

## 文档与发布

- **当前版本**：[RELEASE_NOTES_1_38_0.md](docs/RELEASE_NOTES_1_38_0.md) · [DELIVERY_1_38_0.md](docs/DELIVERY_1_38_0.md) ·
  变更记录 [CHANGELOG.md](CHANGELOG.md)；
- **v1.38 A/B：响应缓冲复用池**：[AB_1_38_0_2026-12-30.md](docs/AB_1_38_0_2026-12-30.md)（Windows 实体机原生，full -21.7%/-19.2%、brief 40 样本 -13.4%，保留发布）；
- **v1.36 A/B：快速 RFC3339 时间直写**：[AB_1_36_0_2026-12-30.md](docs/AB_1_36_0_2026-12-30.md)（v1.35 vs v1.36，微基准 full -21.7%、真实 HTTP full -25.3%、A-B-B-A、验收与复现）；
- **v1.35 A/B：BTreeMap 有序流表 + p99 选择**：[AB_1_35_0_2026-12-21.md](docs/AB_1_35_0_2026-12-21.md)（v1.34 vs v1.35，p99 算法/微基准/真实 HTTP A-B-B-A、中位/最小值/p95、验收与复现）；
- **v1.34 A/B：快速 JSON 追加**：[AB_1_34_0_2026-12-21.md](docs/AB_1_34_0_2026-12-21.md)（v1.33 vs v1.34，微基准/真实 HTTP A-B-B-A、中位/最小值/p95、验收与复现）；
- **v1.33 `/api/streams` 序列化收尾**：[OPTIMIZATION_1_33_0_2026-12-19.md](docs/OPTIMIZATION_1_33_0_2026-12-19.md)（rfc3339 直写、260/165 B/流预分配、读锁内仅 Arc 快照；隔离微基准 full 13.64 ms、brief 7.54 ms；真实 HTTP 波动如实记录）；
- **v1.32 `/api/streams` 直写序列化优化**：[OPTIMIZATION_1_32_0_2026-12-19.md](docs/OPTIMIZATION_1_32_0_2026-12-19.md)（直写 JSON 字节、逐字节不变测试、8K 微基准/HTTP 实测：4.8×/9.7×）；
- **v1.31 WHIP VP8→H264**：[OPTIMIZATION_1_31_0_2026-12-19.md](docs/OPTIMIZATION_1_31_0_2026-12-19.md)（VP8 RTP→IVF→libx264→FLV、Chrome/Firefox 无插件实测、`M7S_WHIP_VP8=1`、默认 H264 直通不变）；
- **v1.30 Firefox 160 全音视频 E2E**：[OPTIMIZATION_1_30_0_2026-12-19.md](docs/OPTIMIZATION_1_30_0_2026-12-19.md)（OpenH264 GMP 2.6.0、Firefox WHEP 解码 64 帧 H264、Firefox WHIP H264+Opus→AAC、audio-only 回退）；
- **v1.29 全场景复测与阈值更新**：[THRESHOLD_1_29_0_2026-12-19.md](docs/THRESHOLD_1_29_0_2026-12-19.md)（30K/50K/60K 观众、8K 流、24K 扇出；60K 客户端端口上限分析）；
- **v1.28 Firefox 多浏览器 E2E**：[OPTIMIZATION_1_28_0_2026-12-19.md](docs/OPTIMIZATION_1_28_0_2026-12-19.md)（Firefox 160 headless WHEP/WHIP、audio-only WHEP 修复、Chrome 回归、限制）；
- **v1.27 WHIP 服务端码本收敛**：[OPTIMIZATION_1_27_0_2026-12-19.md](docs/OPTIMIZATION_1_27_0_2026-12-19.md)（H264-only 注册、直接 SDP answer、PCMU/ffmpeg/适配层回归、Firefox 尝试记录）；
- **v1.26 G.711→AAC + 回归对标**：[OPTIMIZATION_1_26_0_2026-12-19.md](docs/OPTIMIZATION_1_26_0_2026-12-19.md)（PCMU/PCMA 解码、30K/8K/24K 默认分配器容量复测、WebRTC 回归）；
- **v1.25 WHEP 根因修复**：[OPTIMIZATION_1_25_0_2026-12-19.md](docs/OPTIMIZATION_1_25_0_2026-12-19.md)（15 s 延迟根因/STUN+事件证据/修复、浏览器 WHIP H264+AAC 端到端、FLV hub 配置保留）；
- **v1.24 差异功能实现**：[OPTIMIZATION_1_24_0_2026-12-18.md](docs/OPTIMIZATION_1_24_0_2026-12-18.md)（tcpdump、独立 IDR 索引、Opus→AAC、错误码/Web Audio、jemalloc）；
- **阈值报告**：[THRESHOLD_1_29_0_2026-12-19.md](docs/THRESHOLD_1_29_0_2026-12-19.md)（当前复测）、[THRESHOLD_1_22_0_2026-12-18.md](docs/THRESHOLD_1_22_0_2026-12-18.md)（v1.22 基线/调优建议）；
- **v1.23 监控 API 优化**：[OPTIMIZATION_1_23_0_2026-12-18.md](docs/OPTIMIZATION_1_23_0_2026-12-18.md)（`/api/summary` 原子聚合、`?brief=1`、8K 流实测）；
- **全场景基线与 v6 对标**：[FINAL_BENCHMARK_1_19_0_2026-12-17.md](docs/FINAL_BENCHMARK_1_19_0_2026-12-17.md)；
- **优化评估系列**：[OPTIMIZATION_1_21_0](docs/OPTIMIZATION_1_21_0_2026-12-17.md)、
  [1_20_1](docs/OPTIMIZATION_1_20_1_2026-12-17.md)、[1_20_0](docs/OPTIMIZATION_1_20_0_2026-12-17.md)、
  [1_19_0](docs/OPTIMIZATION_1_19_0_2026-12-17.md)、[1_18_0](docs/OPTIMIZATION_1_18_0_2026-12-17.md)、
  [1_16_0](docs/OPTIMIZATION_1_16_0_2026-12-17.md)（自适应上限/对象池）、
  [1_15_0](docs/OPTIMIZATION_1_15_0_2026-12-17.md)（future 瘦身）、
  [1_14_0](docs/OPTIMIZATION_1_14_0_2026-12-17.md)（认证/WS 快速路径）、
  [1_12_0](docs/OPTIMIZATION_1_12_0_2026-12-17.md)（WaitQueue 等）；
- **适配层**：[ADAPTERS.md](docs/ADAPTERS.md)（API 映射、真实 Chromium E2E、prewarm、边界与测试命令）；
- **WebRTC**：[WEBRTC.md](docs/WEBRTC.md)；**兼容矩阵**：[COMPATIBILITY.md](docs/COMPATIBILITY.md)；
- **运维/FAQ/发布**：[OPERATIONS_1_0.md](docs/OPERATIONS_1_0.md)、[FAQ.md](docs/FAQ.md)、[RELEASE_PROCESS.md](docs/RELEASE_PROCESS.md)；
- **v6 上手与核对**：[MONIBUCA_V6_HANDS_ON_2026-12-15.md](docs/MONIBUCA_V6_HANDS_ON_2026-12-15.md)、
  [MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md](docs/MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md)；
- **全部文档索引**：[docs/README.md](docs/README.md)。

## 开发与测试

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
cargo build --release --offline --workspace --bins
node web/adapters/test/adapters.test.cjs           # 55 assertions
cargo build --release --features jemalloc -p m7s-rs --bin m7s-rs   # 可选 jemalloc（Linux，需 libjemalloc）
powershell -NoProfile -ExecutionPolicy Bypass -File tools/release_check.ps1 -Version 1.38.0
```

压测/阈值脚本（Kiri WSL，脚本内路径为仓库约定；重建环境需先构建二进制与 `examples`）：

```bash
EXTREME_VIEWERS='30000:60' bash tools/extreme_viewers_kiri.sh
EXTREME_FANOUT='4000 8000 12000 16000 24000 30000' bash tools/extreme_fanout_kiri.sh
EXTREME_GROUPS=80 bash tools/extreme_streams_kiri.sh
bash tools/wait_queue_e2e_kiri.sh
bash tools/adapter_browser_e2e_kiri.sh
```

贡献指南见 [CONTRIBUTING.md](CONTRIBUTING.md)，安全策略见 [SECURITY.md](SECURITY.md)。

## 许可

[MIT](LICENSE)。Monibuca 是其权利人的商标/产品；本项目与 Monibuca 官方无隶属关系。
