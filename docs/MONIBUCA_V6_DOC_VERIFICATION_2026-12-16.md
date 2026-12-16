# Monibuca v6 文档能力核对（2026-12-16，v1.7.0）

依据本轮重新阅读的官网页面（`/guides/introduction/`、`/guides/quickstart/`、
`/guides/configuration/`、`/guides/download/`、`/guides/stress/`、`/api/http-api/` 等）
逐项核对 m7s-rs 实现与证据。图例：✅ 已实现并验证；⚠️ 部分实现/有差异；❌ 未实现。

## 1. 核心特性（简介页）

| 官网能力 | m7s-rs | 证据/说明 |
|---|---|---|
| RTMP 推/拉 | ✅ | `RTMP.md`、`tests/rtmp_*.rs`、真实 ffmpeg E2E |
| RTSP 推/拉 | ✅ | `RTSP_ACCEPTANCE.md`、`RTSP_PULL.md`、ffmpeg 解码 |
| HTTP-FLV 拉 | ✅ | `http_flv.rs`；10K 观众 0 失败；实时 E2E |
| HLS 拉 | ✅ | `hls.rs`；TS/fMP4/LL-HLS/AES/ABR/DVR；hls.js |
| WebRTC 推/拉 | ✅ | WHIP 8082、WHEP 8081、BatchV2；v6 文档 8180 路由见 §2 |
| SRT 推/拉 | ✅ | `SRT.md`、`srt_e2e_kiri.sh`；默认 6000/udp |
| GB28181 推/拉 | ⚠️ | SIP/INVITE/Playback/RTP-PS 实现与边界测试；**未真机联调** |
| WebTransport 推/拉 | ✅ | `WEBTRANSPORT.md`、`webtransport` 测试 |
| 零拷贝 RingBuffer | ✅ | `ring.rs`（Arc/ArcSwap，SPMC），`ARCHITECTURE.md` |
| Dispatcher 分发 | ✅ | 单读广播 + 分片 worker；v1.7.0 起 0=auto（对齐 v6） |
| 插件化（内置/动态/WASM） | ✅ | 31 crate、`DYNAMIC_PLUGINS.md`、`PLUGINS.md` |
| 集群（跨节点分发） | ✅ | `QUIC_CLUSTER.md`（Origin/Edge QUIC + HTTP-FLV 回退） |
| 全链路监控与三级上报/运营大盘 | ⚠️ | 有 `/metrics`、告警、SSE、内置 Admin、房间/客服 API；**无官方级三级上报/直播大盘/房间质量图** |

## 2. 快速上手页步骤

| 官网步骤 | m7s-rs | 说明 |
|---|---|---|
| 默认配置直接运行 | ✅ | `./target/release/m7s-rs --config config/server.toml` |
| 指定配置文件 | ✅ | TOML（官网为 YAML；格式不通用，见差异） |
| Docker 启动 | ✅ | `Dockerfile`、`docker-compose.yml`、`deploy/` |
| RTMP 推流 `rtmp://host/live/test` | ✅ | ffmpeg/OBS 兼容 |
| SRT 推流 `srt://host:6000?streamid=publish:/live/test` | ✅ | 支持 streamid |
| WHIP 推流 `POST /webrtc/whip?app=live&stream=test`（8180） | ✅（v1.7.0 新增，v1.7.1 E2E） | ffmpeg WHIP 经 8180 推流，`/v6/api/streams/live/v6whip` 建流成功；`tests/webrtc_compat.rs` |
| HTTP-FLV `http://host:8180/flv/live/test.flv` | ✅ | 路径/鉴权/关键帧门控 |
| HLS `http://host:8180/hls/live/test/index.m3u8` | ✅ | 分片 4 s（v6 默认 6 s）；`seg-N.ts`（v6 `0.ts`） |
| WHEP 拉流 `POST /webrtc/whep?app=live&stream=test`（8180） | ✅（v1.7.0 新增，v1.7.1 E2E） | Chromium 经 8180 拉流：201 → `connected`、142,893 B / 256 包；另支持 `/webrtc/whep/live/test` |
| SRT 拉流 `srt://host:6000?streamid=subscribe:/live/test` | ✅ | |
| RTSP 拉流 `rtsp://host:8554/live/test` | ✅ | |
| Admin `/admin` | ✅ | 内置轻量 Admin（非官方前端） |
| Demo `/demo/live-room`、`/demo/meeting-room`、`/demo/customer-service` | ⚠️ | 房间/会议/客服 API 与 Web SDK 存在；**无同名官方 Demo 静态页** |
| 环境变量配置 | ✅ | `M7S_*` 覆盖 TOML |
| 常用 API | ✅ | v5 + v6 + config + stress + RTP/PS |

## 3. 端口对照

| 官网默认 | m7s-rs 默认 | 说明 |
|---|---|---|
| HTTP 8180 | 8180 | 一致 |
| RTMP 1935 | 1935 | 一致 |
| RTSP 8554 | 8554 | 一致 |
| SRT 6000/udp | 6000/udp | 一致（v1.1 起与 WebRTC 9000-9100 错开） |
| WebRTC ICE 9000-9100/udp | 9000-9100/udp | 一致；m7s 另提供 WHEP 8081 / WHIP 8082 |
| WebTransport 4433 | 4443 | 不同（可配置） |
| 集群 QUIC 8002/udp | 9443/udp | 不同（可配置） |
| GB28181 SIP 5060 | 可配置（`gb28181.bind`） | 默认以配置为准 |
| JT1078 12051/12052 | — | 未实现 |
| gRPC 50051 | 50051 | 一致 |

## 4. 配置与性能调优页

| 官网能力 | m7s-rs | 说明 |
|---|---|---|
| 配置文件 + Env + 默认值 | ✅（TOML） | 不含 YAML/DB 多层配置；`/config/` 兼容读写 |
| `dispatcher_workers: 0` = 自动 | ✅ v1.7.0 | 每 CPU 核 1 worker（上限 16）；`N` 精确 worker |
| 默认 HTTP 连接上限 1000 | ⚠️ | m7s 默认不设上限；`M7S_MAX_CONNECTIONS` 可选（高并发更友好） |
| RingBuffer/GOP 配置 | ✅ | `gop_cache`、`backlog`、`idle_timeout` |
| 性能数字（官网 10K+ 订阅/~100ns 写） | ✅/已记录 | 10K HTTP-FLV 实测 10000/10000；与 v6 同机对标见 `PERFORMANCE_1_7_0_2026-12-16.md` |
| 压测工具 | ✅ | 独立 `examples/*` + `/stress/api/*`；无 Web 控制台 |

## 5. 结论与剩余差异

本轮核对发现并修复：**v6 快速上手的 8180 端口 WHIP/WHEP 路由**（`/webrtc/whip?app=&stream=`、
`/webrtc/whep?app=&stream=` 及路径形式）此前只能走 8082/8081 独立端口；v1.7.0 已兼容并加回归测试。

v1.7.1 复测中发现并修复了请求体读取问题：`Content-Length` 解析此前只接受少量精确写法，
某些客户端（小写 `content-length`、`Content-Length:6035` 无空格）会导致 SDP 被截断、
末尾 `a=candidate` 丢失、ICE 停在 `connecting`。现已统一改为大小写不敏感、容忍空白，
并覆盖主 HTTP 服务、WHEP/WHIP、ONVIF、license server；`tests/webrtc_compat.rs` 用小写
`content-length` + 分段写入回归。修复后 Kiri 实机验证：

```text
WHIP via 8180: /v6/api/streams/live/v6whip -> {"path":"live/v6whip",...}
WHEP via 8180: whep_status=201, state=connected, inbound_bytes=142893, inbound_packets=256
```

脚本：`tools/webrtc_v6_proxy_e2e_kiri.sh`、`tools/whep_v6_probe.html`（官方 Chromium headless）。

仍存在的差异（非缺陷，已记录决策）：

1. 无 JT1078、官方 Admin/三级上报运营大盘、ZEGO/Agora 适配层；
2. 无 `/demo/live-room` 等官方 Demo 静态页（有对应 API/Web SDK）；
3. GB28181/ONVIF 未真机联调；
4. 配置为 TOML+Env+reload，不提供 YAML+DB 多层配置；
5. 默认端口 WebTransport/集群/JT1078 与 v6 不同（可配置）；
6. 压测与 Admin 为轻量实现，非官方全栈生态。

证据索引：`README.md`、`docs/COMPATIBILITY.md`、`docs/PERFORMANCE_1_7_0_2026-12-16.md`、
`docs/MONIBUCA_V6_HANDS_ON_2026-12-15.md`、`tests/webrtc_compat.rs`、`tests/http_v6.rs`。
