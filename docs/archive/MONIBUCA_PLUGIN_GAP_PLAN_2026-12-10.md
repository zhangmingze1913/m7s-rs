# Monibuca 协议插件差异分析与实施规划（2026-12-10）

## 0. 结论摘要

- 参考对象：
  - 开源仓库 [langhuihui/monibuca](https://github.com/langhuihui/monibuca)（默认 `master` 是 Go 版 v3/v5 框架，协议插件在独立仓库）；
  - Monibuca V6 官方文档（[插件总览](https://monibuca.com/plugins/overview/)、[插件系统](https://www.monibuca.com/en/concepts/plugin-system/)）描述的 Rust 版 25 个插件 crate + 内置 Room 服务。
  - V6 为闭源预编译产品，本文只依据公开文档和接口行为对标，不假设其内部实现。
- 本地 m7s-rs 当前：**28 个 `crates/m7s-plugin-*` crate、8 个协议全部有实现**；功能插件覆盖 V6 的 10 个工具插件、4 个设备插件、live/meeting 房间扩展；**缺少 customer-service 与内置 Room 服务**。
- 协议“有实现”不等于“能力等价”：主要差异集中在 **HLS DVR/LL-HLS、WebRTC/SRT/WebTransport 配置面、RTMP chunk/热重载、GB28181 级联/录像下载/事件推送、插件动态加载与生命周期契约**。
- 本轮已先落地一个低风险差距：**标准路径 `/flv/{app}/{name}.flv` 的 WebSocket-FLV 升级**（此前仅 `/jessica/` 旧路径），并新增回归测试。

## 1. 参考与说明

| 参考 | 版本/形态 | 用途 |
|---|---|---|
| `langhuihui/monibuca` master | Go v3/v5，AGPL；README 列出 RTMP/RTSP/HLS/HTTP-FLV/record/cluster/WS 等独立插件仓库 | 插件拆分方式、旧生态能力 |
| Monibuca V6 文档 | 闭源预编译二进制，Rust 插件架构；25 个独立插件 + Room | 协议能力、配置项、插件生命周期 |
| 本地 m7s-rs | Rust workspace，版本见 `Cargo.toml` | 被对标实现 |

> V6 文档自身有版本差异：部分页面写“26 个插件”，插件系统页写“25 个独立插件 + 1 个内置 Room 服务”。本文按后者统计，并在表中注明。

## 2. 插件清单差异

### 2.1 协议类（V6 8 个，本地 8/8 有 crate）

| V6 插件 | 配置节 | 本地 crate | 本地状态 |
|---|---|---|---|
| RTMP/RTMPS | `rtmp` | `m7s-plugin-rtmp` | 推拉流；`tls.rtmp` 可整体 TLS，`server.rtmps_bind` 可同时开独立 RTMPS 监听 |
| RTSP/RTSPS | `rtsp` | `m7s-plugin-rtsp` | TCP interleaved + UDP/multicast 播放；拉流客户端仅 TCP |
| HTTP-FLV/WS-FLV | `flv` | `m7s-plugin-flv` | HTTP-FLV、WS-FLV；本轮新增标准 `/flv/...` WebSocket 升级 |
| HLS | `hls` | `m7s-plugin-hls` | TS/fMP4、AES、`_HLS_msn` part、简易 ABR master；无 DVR/磁盘输出 |
| WebRTC/WHEP/WHIP | `webrtc` | `m7s-plugin-webrtc` | WHIP/WHEP；配置主要靠环境变量 |
| SRT | `srt` | `m7s-plugin-srt` | listener/egress、AES；配置靠环境变量 |
| WebTransport | `webtransport` | `m7s-plugin-webtransport` | QUIC datagram TS ingest/echo；配置靠环境变量 |
| GB28181 | `gb28181` | `m7s-plugin-gb28181` | SIP REGISTER/MESSAGE、Catalog/INVITE/PTZ/回放/广播；级联与下载弱 |

### 2.2 功能/设备/房间类

| V6 分类 | V6 插件 | 本地 crate | 差异 |
|---|---|---|---|
| Feature 10 | mp4/snap/transcode/logrotate/debug/sei/crontab/report/crypto/mix | 同名 crate 均存在 | 具体配置项与行为需逐项对齐（本次未展开） |
| Test | test | `m7s-plugin-test` | 存在 |
| Device 4 | onvif/v4l2/alsa/homekit | 同名 crate 均存在 | Linux 设备依赖；行为对标未展开 |
| Room 扩展 | live、meeting、customer-service | live、meeting；customer-service HTTP + `/customer-service/ws` 信令（accept/reject/transfer/end） | 🟡 | Room 统一回调、Admin 工作台、客服音频混音 |
| 内置服务 | Room（引擎内置） | `RoomApi` trait + 三适配器；HTTP、WS 广播、`RoomCallback`、**跨进程 webhook 转发/接收**（`M7S_ROOM_WEBHOOKS` + `/room/api/events`） | ✅ | 集群内鉴权/重试 |
| Advanced | cluster | `m7s-plugin-cluster` | 存在 |
| 内置 | auth/license | `src/auth.rs`/配置 | 无独立 license 插件 |

统计：本地协议 8/8、功能 10/10（crate 级）、设备 4/4、房间扩展 3/3（customer-service HTTP 基础版），仍缺统一 Room 内核。

## 3. 协议能力差异矩阵

状态：✅ 已有且行为可用；🟡 部分/有简化；❌ 未实现或未验证。

| 协议 | V6 公开能力 | 本地现状 | 状态 | 主要差距 |
|---|---|---|---|---|
| RTMP | 推/拉、RTMPS、chunk_size 配置且热重载、推流鉴权、GOP、断线重连替换发布者 | 推/拉、独立 RTMPS、publish_key、GOP、chunk_size 配置+热应用、新发布者替换旧连接 | 🟢 | 增强 RTMP 编码（HEVC/AV1）需确认 |
| RTSP | 推/拉、RTP over TCP/UDP、UDP 端口范围、RTSPS | 播放侧 TCP interleaved/单播 UDP/组播；拉流仅 TCP；Digest 鉴权 | 🟡 | 拉流 UDP；`udp_port_min/max` 配置；RTSPS；UDP 端口池 |
| HTTP-FLV | HTTP-FLV、WS-FLV、FLV 录制 API、AAC/G.711 | HTTP-FLV、WS-FLV（本轮补齐标准路径）、录制 API | 🟡 | G.711 透传/重封装需确认；WS-FLV 已复用 HTTP-FLV Hub（本轮完成） |
| HLS | TS、LL-HLS、AES、DVR 回看、ABR master、写磁盘/output_dir | TS/fMP4、AES、fMP4 `_HLS_msn` part、按 `_kbps` 后缀自动 master；无 DVR、无磁盘输出、无 ABR 配置节 | 🟡 | `dvr_window`/`_HLS_rewind`/VoD 导出；`write_to_disk`/`output_dir`；TS LL-HLS 完整 PART/PRELOAD；配置化 ABR |
| WebRTC | WHIP/WHEP、UDP/TCP ICE 双栈、port_range、public_ip、ICE/TURN、CORS、PLI/NACK | WHIP/WHEP、H.264、Opus、TURN 环境变量；`/webrtc/push|pull` 兼容代理；官方 stress WebRTC 推流 1/10 路已验证 | 🟡 | TCP ICE（webrtc-rs 0.11 限制）、WHEP 压测/浏览器矩阵 |
| SRT | SRT 推/拉、AES、latency_ms、max_bandwidth、listen_addr 配置 | listener/egress、AES、环境变量 passphrase；参数多为默认 | 🟡 | 插件配置节（listen/latency/bandwidth/passphrase）；调用端加密协商；弱网验收 |
| WebTransport | 推/拉、datagram/stream、TLS 证书配置、max_streams/idle/origins | QUIC datagram TS ingest/echo；证书/端口 env；仅 ingest/echo | 🟡 | 拉流 egress 标准化；配置节；浏览器兼容矩阵；stream 模式 |
| GB28181 | 注册/目录/实时/PTZ/级联/录像查询回放下载/WS 事件/Digest/NAT | 注册/心跳/Catalog/INVITE/PTZ/回放/录像列表/广播；`/gb28181/ws`；V6 API 别名；上级平台级联 REGISTER + Catalog 响应 + **级联媒体转发（INVITE y=app/name → AVCC→Annex-B、SPS/PPS、RTP/PS；本机 SIP+UDP RTP 端到端测试通过）**；设备录像下载 + PS→FLV/TS/MP4（FFmpeg 标准 MP4，失败回退 fMP4） | 🟡 | 级联转发真机验证、Digest/NAT 双 IP、多 SIP 域名 |

## 4. 插件架构与生命周期差异

| 维度 | V6 | 本地 | 影响 |
|---|---|---|---|
| 加载方式 | 内置预编译 + `.so/.dylib/.dll` 动态加载 + WASM（实验） | `src/dynamic.rs` C ABI、`src/wasm_plugin.rs`；PluginManager 状态；**运行时监听器真实 stop（HTTP/RTMP/RTSP/SRT/gRPC/WebRTC/GB/WebTransport/ONVIF/cluster）** | 🟡 | 停止后重新绑定/监督重启、WASM 能力边界 |
| 生命周期 | Created/Initialized/Running/Stopped/Disabled，`PluginManager` 统一管理 | 各插件 `run()` 任务 + 全局 enable 开关/`M7S_PLUGINS_DISABLED` | 无统一初始化顺序、依赖注入和优雅停机契约 |
| 配置 | `ConfigSchema` derive、`enable` 配置节、部分热重载 | 单一 `config.toml` + 环境变量 | 配置面不统一，运维体验差距 |
| 契约 | 只依赖 `monibuca-sdk`（EngineContext、StreamManagerApi、TransformApi、PlaybackApi） | 已有 `m7s-sdk`（EngineContext/StreamApi/TagSink），部分插件已迁移 | 已具备基础，未强制/未覆盖全部插件 |
| Room | 引擎内置 Room + RoomApi trait | 无 Room 内核 | live/meeting 无法复用统一房间/WS/回调 |

## 5. 差异实施规划

### 阶段 P0（1–2 天）：低风险配置/入口补齐

1. **WS-FLV 标准入口**（本轮已完成）
   - `/flv/{app}/{name}.flv` 带 `Upgrade: websocket` 走 WS-FLV；保留 `/jessica/` 兼容。
   - 测试：`tests/ws_flv.rs`。
2. **RTMP chunk_size 配置 + 热重载**
   - 配置 `rtmp.chunk_size`，与 V6 的 1–65536 限制一致；reload 时应用到新连接。
3. **协议配置节补齐**：`srt.listen_addr/latency_ms/max_bandwidth/passphrase`、`webtransport.max_streams/idle_timeout/allowed_origins`、`webrtc.port_range/public_ip/pli_interval/nack_buffer_size`。
   - 验收：配置 HTTP API 可读写；env 变量保持兼容。

### 阶段 P1（3–5 天）：核心协议能力对齐

1. **HLS DVR + 磁盘输出**
   - `hls.write_to_disk/output_dir`；`dvr_window`；`_HLS_rewind=YES` EVENT 播放列表；按累计时长清理。
   - 验收：DVR 窗口内回看、窗口外 404；重启后磁盘切片可恢复；`tests/hls_dvr.rs`。
2. **HLS ABR 配置化 + LL-HLS 完整化**
   - `hls.abr.master/renditions/bandwidth/resolution/codecs`；master 入口 `master.m3u8`；TS/fMP4 的 PART/PRELOAD 完整。
   - 验收：master 指向各档位；浏览器/ffplay LL-HLS 拉流；ABR 配置热更新限制明确。
3. **RTSP 拉流 UDP + 端口范围**
   - 拉流客户端支持 `RTP/AVP;unicast` UDP；配置 `udp_port_min/max`。
   - 验收：ffmpeg 推 RTSP UDP → HTTP-FLV；端口耗尽报错清晰。
4. **WebRTC 配置化与双栈 ICE**
   - port_range udp/tcp、public_ip、ice_servers、CORS、PLI/NACK；TCP candidate。
   - 验收：浏览器 WHIP/WHEP；`tests/whep_media.rs`/`whip_media.rs` + 浏览器手工矩阵。

### 阶段 P2（1–2 周）：设备/国标/转码深水区

1. **GB28181**：平台级联、录像下载/保留、WebSocket 事件、Digest 401/stale、NAT 双 IP、多 SIP 配置。
2. **RTMP 增强**：RTMPS 独立监听/证书、HEVC/AV1 增强 RTMP（如目标版本支持）、断线重连替换发布者测试。
3. **音频互通**：Opus↔AAC 自动转码接线（V6 宣称能力），确保 WebRTC/WebTransport → FLV/HLS 可播。
4. **WS-FLV 走 Hub（本轮已完成）**：`serve_ws` 用 `WsWriter` 适配 AsyncWrite，复用 Hub 的批处理/直写与背压路径。

### 阶段 P3（2–4 周）：插件架构

1. **动态插件加载**：`.so/.dylib/.dll` 稳定 ABI + `plugins_dir`；或先做进程内插件注册表，再评估 ABI 安全。
2. **WASM 沙箱**（实验）：仅内联/无网络能力，作为远期项。
3. **统一生命周期与 ConfigSchema**：`PluginManager`、`enable`、初始化顺序、优雅停机、配置热重载。
4. **Room 内核 + customer-service**：`RoomApi` trait、WebSocket/心跳/回调；1v1 客服通话/坐席/转接/满意度。

## 6. 质量与性能门（每个阶段必须执行）

**正确性**

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

新增协议必须有：正常路径 + 鉴权/边界/错误路径 + 与其它协议互通测试。

**性能（干净环境）**

- 运行 `scripts/perf_clean_10k.ps1`：先杀残留 `m7s-rs/ffmpeg`，确认 8180 空闲，新进程，ramp 后稳态采样；
- 10K HTTP-FLV 连接成功率 100%；记录稳态 RSS/CPU/p99；
- HLS 用 `scripts/hls_bench.ps1`，每轮新进程；
- 每次记录 commit、二进制、机器、轮次；结果写入 `docs/PERF_OPTIMIZATION_*.md` 或对应阶段文档。

**版本与文档**

- 每阶段合并前更新 `Cargo.toml` 版本、`README` 状态、`docs/README.md` 索引；
- 创建 `vX.Y.Z` 标签并推送 GitHub；
- 新配置项写入示例 `config/server.toml` 与配置文档。

## 7. 风险与依赖

- V6 闭源：配置名/行为只能按公开文档推断，需以实际抓包/互操作测试校准；
- `srt-tokio`/`rustls`/`quinn`/`webrtc-rs` 等第三方库版本升级会带来 API/安全变更；
- Linux 设备插件（V4L2/ALSA）与 Windows 开发机存在平台差异，需 CI/目标机验证；
- 动态插件 ABI 与 Rust 版本绑定，短期优先内置插件和配置对齐，动态加载作为独立里程碑；
- HLS DVR 与磁盘输出涉及清理/磁盘水位，需防止磁盘打满。

## 8. 本轮已落地

- 代码：`src/http.rs`
  - 新增 `is_websocket_upgrade`；
  - `/flv/{app}/{name}.flv` 检测 WebSocket 升级后走 WS-FLV；
  - WS-FLV 路径兼容 `.flv` 后缀。
- 测试：`tests/ws_flv.rs`（101 握手 + FLV 头）。
- **RTMP chunk_size 配置/热更新（本轮第二轮已完成）**\n  - `Config.rtmp.chunk_size`，默认 4096，范围 1–65536；\n  - `POST /api/config/rtmp?chunk_size=N` 保存配置并对新连接生效；\n  - 测试：`tests/rtmp_config.rs`。\n- **SRT/WebTransport/WebRTC 配置节（本轮第三轮已完成基础版）**\n  - `[srt] listen/passphrase`、`[webtransport] listen/cert_file/key_file`、`[webrtc] whep_bind/whip_bind/public_ip`；\n  - SRT 监听地址与 AES 口令、WebTransport 监听与证书、WHEP/WHIP 绑定与候选公网 IP 均由配置文件控制；\n  - **SRT latency_ms（本轮第十四轮已完成）**：映射到 sapflow `Config.latency`；\n  - `max_bandwidth` 在 sapflow-srt 0.2 的 `Config` 中无对应字段，暂不支持并在文档注明；\n- **WebTransport max_streams/idle_timeout（本轮第十五轮已完成）**：\n  - `max_streams` 限制每会话并发双向流，`idle_timeout` 无事件自动关闭；\n  - `allowed_origins` 依赖上游 `web-transport-quinn 0.13` 暴露请求头，当前未实现；\n- 仍是基础版：WebRTC PLI/TCP ICE 待补。\n- **HLS DVR + 磁盘输出（本轮第五轮已完成基础版）**\n  - `hls.write_to_disk/output_dir/dvr_window`；\n  - 普通播放列表仍保留 `max_segments` 短尾；`_HLS_rewind=YES` 返回 `EXT-X-PLAYLIST-TYPE:EVENT` 的完整保留窗口；\n  - 片段写盘、按累计时长淘汰并删除磁盘文件；\n  - 测试：`dvr_rewind_and_disk_retention`。\n- 仍待补：ABR 配置化、完整 LL-HLS、重启后从磁盘恢复 DVR、VoD 导出。\n- **RTSP UDP 端口范围（本轮第六轮已完成）**\n  - `rtsp.udp_port_min/udp_port_max`，默认 10000–20000；\n  - 单播 SETUP 从范围中分配连续 RTP/RTCP 端口，耗尽时明确报错；\n  - 拉流客户端 UDP 传输仍待补。\n- **RTSP 拉流 UDP（本轮第七轮已完成）**\n  - `rtsp_pull` 支持 `M7S_RTSP_PULL_TRANSPORT=udp` 或 URL `?transport=udp`；\n  - SETUP 绑定连续本地 RTP/RTCP 端口，解析 `server_port`；\n  - UDP RTP 并发读取，RTCP SR 触发 RR，H.264/AAC 入流；\n  - 测试：`tests/rtsp_pull_udp.rs`（本机 RTSP 服务端 → UDP 拉流 → 目标流收到视频 tag）。\n- **WebRTC UDP port_range（本轮第八轮已完成）**\n  - `[webrtc] port_range = "udp:9000-9100"`，映射到 ICE `EphemeralUDP` 端口范围；\n  - WHEP 与 WHIP 均应用；`public_ip` 已在上一轮接入 WHEP candidate；\n  - 仍待补：TCP ICE 双栈、PLI/NACK/CORS 配置、TURN 配置节化。\n- **WebRTC CORS/TURN 配置（本轮第九轮已完成）**\n  - `[webrtc] cors_origins` 首个来源写入 WHEP/WHIP 响应头；\n  - `turn_url/turn_user/turn_pass` 映射到 ICE server 配置，保持环境变量兼容；\n  - **WebRTC NACK 配置（本轮第十二轮已完成）**\n  - `[webrtc] nack_buffer_size`，按 64–32768 向上取 2 的幂；\n  - 注册 interceptor NACK Generator/Responder；WHEP/WHIP 媒体回归通过；\n  - **WebRTC PLI 间隔（本轮完成）**\n  - `[webrtc] pli_interval`（秒，0 关闭）；WHIP 对每个入站 track 周期发送 RTCP PLI；\n  - 仍待补：TCP ICE 双栈（webrtc-rs 0.11 未暴露 TCP mux）。\n- **HLS ABR 配置化（本轮第十轮已完成）**\n  - `[hls].abr`：`master` + `renditions{path,bandwidth,resolution,codecs}`；\n  - `/hls/<master>/master.m3u8` 与 `/hls/<master>/index.m3u8` 返回配置的 multivariant；\n  - 未配置时保留原有按流名后缀自动组 master 的行为；\n  - 测试：`abr_master_from_config`。\n- **HLS DVR/VoD 导出（本轮第十一轮已完成）**\n  - `POST /hls/api/dvr/export`（JSON：`stream_path`、`start`、`end`、`name`）；\n  - 从保留窗口导出 TS + `index.m3u8` 到 `output_dir/vod/<name>/`；\n  - 提供 `/hls/vod/<name>/index.m3u8`、`seg-*.ts`、`key.bin`；\n  - 测试：`dvr_export_creates_vod_asset`。\n- **HLS DVR 重启恢复（本轮第十三轮已完成）**\n  - 每次切片后写 `index.m3u8` 到磁盘；\n  - 启动时扫描磁盘 playlist 与 `seg-*.ts` 恢复 DVR 窗口；\n  - 测试：`dvr_reloads_from_disk`。\n- **HLS LL-HLS TS（本轮已完成基础版）**\n  - `/hls/<app>/<name>/index.m3u8?_HLS_msn=...` 返回 TS LL-HLS 播放列表：`PART-INF`、`PART`（BYTERANGE）、`PRELOAD-HINT`；\n  - 进行中 segment 支持 Range 请求，parts 使用字节区间；\n  - 与 fMP4 LL-HLS 入口并存；\n  - 已实现 `_HLS_msn` 阻塞重载（最多等待 2s 新 sequence）；\n  - 仍待补：ABR 热更新、各档位独立 LL-HLS 协调、浏览器完整矩阵。\n- 下一步（P1）：WebRTC TCP ICE / PLI/NACK，或 LL-HLS 完整化。

## 9. 参考链接

- https://github.com/langhuihui/monibuca
- https://monibuca.com/plugins/overview/
- https://monibuca.com/protocols/rtmp/
- https://monibuca.com/protocols/rtsp/
- https://monibuca.com/protocols/flv/
- https://monibuca.com/protocols/hls/
- https://monibuca.com/protocols/webrtc/
- https://monibuca.com/protocols/srt/
- https://monibuca.com/protocols/gb28181/
- https://monibuca.com/protocols/webtransport/

## 10. 交付状态（2026-12-10）

已落地的协议差异项：

- WebSocket-FLV 标准入口，并复用 HTTP-FLV Hub；
- RTMP `chunk_size` 配置/热应用、独立 RTMPS 监听、新发布者替换旧连接；
- RTSP UDP 端口范围、拉流客户端 UDP；
- HLS DVR 窗口/回看/磁盘保留/重启恢复、DVR→VoD 导出、ABR master、`/hls` LL-HLS 入口；
- WebRTC `port_range`/`public_ip`/CORS/TURN/NACK；
- SRT `latency_ms`；
- WebTransport `max_streams`/`idle_timeout`；
- GB28181 `/gb28181/ws` 设备事件。

仍为规划中的较大项：

- 完整 TS LL-HLS PART/PRELOAD；
- GB28181 平台级联、设备端录像下载/保留、完整 Digest/NAT/多 SIP；
- WebRTC PLI 间隔与 TCP ICE（后者受 webrtc-rs 0.11 上游限制）；
- 停止后重新绑定/监督重启；
- 真实硬件/浏览器/弱网联调。

每个已完成项均有对应单测或协议回归；全 workspace 测试 285 个通过，clippy/fmt 门通过。
## 11. 官方 stress / Go v5 SDK 复测（2026-12-10）

- 官方 Monibuca stress：100 路 RTMP 推 + 100 路 HTTP-FLV 拉，0 失败，RSS 38.2MiB，CPU 约 9% 单核。
- Go v5 框架（Go 1.24.10，`m7s.live/v5` v5 分支）以其 RTMP client 从本服务器拉流成功，HTTP-FLV 出口 200。
- 发现并修复 RTMP 互操作缺陷：播放路径缺 SetChunkSize、扩展时间戳（≥0xFFFFFF）编码错误；修复后 FFmpeg/Go v5 均可解析。
- 详见 [STRESS_MONIBUCA_OFFICIAL_2026-12-10.md](STRESS_MONIBUCA_OFFICIAL_2026-12-10.md)。