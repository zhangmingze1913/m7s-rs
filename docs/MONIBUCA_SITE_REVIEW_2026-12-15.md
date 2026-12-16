# Monibuca 官网文档审阅与 m7s-rs 对照（2026-12-15）

## 1. 审阅范围

读取 <https://monibuca.com/> 及其 `sitemap-0.xml` 主要页面：

- 首页、简介、快速上手、配置说明、安装部署、下载、端口与防火墙、商业服务、压力测试工具；
- 系统架构、RingBuffer、Dispatcher、插件系统、流管理、监控与运营；
- 协议总览、插件总览、HTTP API 概览；
- 性能调优、流鉴权、集群架构；
- `guides/stress`、`guides/ports-and-firewall`、`guides/installation`、`guides/download`。

## 2. 官网核心信息摘要

- Monibuca V6 为 Rust 重写、**商业闭源**产品：官网提供免费预编译包/镜像，不公开源码；
- 核心卖点：零拷贝 SPMC RingBuffer、Dispatcher 单读广播、插件化、QUIC Origin-Edge 集群、全链路监控；
- 协议：RTMP、RTSP、HTTP-FLV、HLS、WebRTC（WHIP/WHEP）、SRT、GB28181、WebTransport；
- 插件：26 个官方插件 + 内置 Room 服务，分协议类、工具类、房间扩展、设备类；
- 插件加载：内置、动态（`.so/.dylib`）、WASM（实验）；
- 配置：YAML（`config.yaml`），优先级 Runtime > DB > Env > File > Default；
- 端口：8180 HTTP、1935 RTMP、8554 RTSP、6000 SRT、9000-9100 UDP WebRTC、
  50051 gRPC、8002 UDP QUIC、10000-20000 RTSP UDP；
- 鉴权：JWT 管理面 + `secret/expire` 流鉴权 + admission webhook + Signed Policy；
- 压测：独立 stress 程序（非服务内置），支持 CLI 与 8787 控制台；
- 性能参考：Ring ~100ns 写入、10K+ 订阅、<1s 启动（官网数据，需自行复测）。

## 3. 与 m7s-rs 的对照

| 维度 | Monibuca V6 | m7s-rs |
|---|---|---|
| 许可/源码 | 闭源，免费二进制 | MIT 独立实现，公开源码 |
| 配置 | YAML 多层配置（Runtime/DB/Env/File/Default） | TOML + `M7S_*` 环境变量子集；运行时可改 config 文件并 reload |
| API 表面 | `/api`、`/v6/api`、`/zego/api` 等 | `/api`、`/v6/api` 别名、`/cluster/api`、gRPC；无 ZEGO 兼容层 |
| RingBuffer | SPMC + ArcSwap + IDR 列表 | SPMC + ArcSwap + 序号校验；GOP/keyframe 启动门控在 Stream/HTTP-FLV 层 |
| Dispatcher | 单读广播 + 固定池 | 单读广播；`server.dispatcher_workers` 可选分片池（v1.7.0 起默认 0=auto CPU 核数） |
| 协议 | 8 协议 | 8 协议；实现细节/端口略有差异（如 WHEP/WHIP 独立端口 8081/8082） |
| 插件 | 26 官方插件 + Room；动态/WASM | 31 个 workspace crate（含 core/sdk/config/pool/task）；动态/WASM 能力 |
| 压测 | 独立 `stress` 程序 | `examples/rtmp_push_load`、`flv_pull_load`；服务内 stress API 明确 501 |
| 监控/运营 | 三级上报 + 三大仪表盘 | `/api/summary`、`/api/streams`、`/metrics`、告警/事件/SSE、Admin/Web SDK；无 V6 级运营大盘 |
| 端口 | SRT 6000、QUIC 8002 | SRT 6000（本次修正）、QUIC 9443、WHEP 8081/WHIP 8082 等 |

## 4. 本次决策

### 4.1 决定执行的优化/修复

1. **SRT 默认端口 9000 → 6000**
   - 官网与常见部署均使用 SRT 6000；
   - 原配置 SRT UDP 9000 与 WebRTC 媒体段 `udp:9000-9100` 冲突；
   - 同步修改 `config.rs`、`config/server.toml`、`config/perf_stress.toml`、测试、Dockerfile EXPOSE。
2. **`server.dispatcher_workers` 纳入 TOML 配置**
   - 官网以配置项控制分发线程数；
   - 原实现只能通过 `M7S_DISPATCHER_WORKERS` 设置；
   - 现支持 `[server] dispatcher_workers` 与 `M7S_DISPATCHER_WORKERS` 覆盖；
- （v1.7.0 更新：对标 v6 后改为 0 = auto CPU 核数，N = 精确 worker 数；见 `PERFORMANCE_1_7_0_2026-12-16.md`。）
3. **README 全面重写**
   - 旧 README 混杂历史版本、验收矩阵和大量失效链接/过时声明；
   - 新 README 按官网信息架构重组：定位、协议、架构、快速开始、端口、配置、API、鉴权、集群、监控、插件、性能证据、已知限制、文档索引；
   - 明确“独立 MIT 实现，非官方 Monibuca 源码/发行版”，避免误导。
4. **文档补充**
   - 本对照文档；
   - 操作手册端口/配置同步；
   - Release Notes v1.1.0。

### 4.2 决定不做的重构

- **不复制官网闭源代码/前端/Admin 大盘**：保持独立实现与 MIT 许可；
- **不引入 YAML + DB 多层配置重构**：当前 TOML + env + reload 已满足 1.0 验证，风险高收益低；
- **不实现内置 stress 服务端 API**：与官网一致，压测应独立部署；继续使用 examples，并保留 501 明确语义；
- **不更改 QUIC 9443 / WHEP 8081 / WHIP 8082 端口**：已有集群/浏览器测试与部署文档依赖，改动破坏兼容；
- **不实现 ZEGO API 兼容层**：不属于当前产品目标。

## 5. 结论

- 官网信息确认 m7s-rs 的总体架构方向（RingBuffer、Dispatcher、插件化、集群、协议矩阵）是正确的；
- 真实配置缺陷是 SRT 与 WebRTC 端口冲突，已修复；
- 配置可发现性（dispatcher_workers）已补齐；
- README 与官网信息对齐并纠正过时/夸大描述；
- 后续 1.x 可按需补：独立 stress 工具、更多 Admin/监控大盘、ZEGO 兼容层。
