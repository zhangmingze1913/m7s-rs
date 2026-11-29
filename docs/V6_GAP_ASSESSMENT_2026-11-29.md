# 当前项目 vs Monibuca V6（Rust）差距评估

日期：2026-11-29

## 结论摘要

- **功能广度**：当前项目已覆盖 RTMP、HTTP-FLV、HLS、RTSP、WebRTC、SRT、GB28181、WebTransport、ONVIF、录制/截图/转码、房间/会议、QUIC 集群、gRPC、Admin、WASM 等，纸面功能接近 V6。
- **工程成熟度**：V6 是闭源商业产品，25+ 插件、三套 API 表面层、动态插件/WASM、监控大盘、Web SDK、独立 stress 工具和完整文档；当前项目仍是 v0.1.0 RC，真机/多流/长稳验证不足。
- **单流分发**：当前项目实测单流 50K 订阅者全通过（K8s Node 客户端，2C/10GB，低码率 demo），高于 V6 文档“单流 10,000+ 订阅者”的参考值；但测试条件不同，不能直接判定胜负。
- **多流规模**：V6 文档给出 500 流/5,000 订阅者、CPU 45%、内存 3.5GB（8C/32GB）；当前项目没有同口径多流数据，这是最大性能证据缺口。
- **架构**：V6 是 lock-free SPMC RingBuffer + `Arc<AVFrame>` 零拷贝 + 单读 Dispatcher + bounded channel + 对象池；当前项目是 Tokio broadcast/ring + `Arc<SharedTag>` + DispatcherPool 分片，仍有每连接缓冲和广播拷贝，热路径架构弱于 V6。
- **延迟口径**：V6 宣称 ~100ns 帧写入、P99 <500ms（1K 订阅）；当前项目 20K 时 API P99 约 2.6ms、30K 约 93ms，但指标口径不同，不能直接比较。

## 1. 性能对比

### 1.1 已有实测

| 项目 | 场景 | 结果 | 环境 |
|---|---|---:|---|
| 当前项目 | 单流 20K 订阅 | 20000/20000，P99 2.6ms | K8s Node，2C/10GB |
| 当前项目 | 单流 30K 订阅 | 30000/30000，P99 93.5ms | K8s Node，2C/10GB |
| 当前项目 | 单流 50K 订阅 | 50000/50000 两次 | K8s Node，2C/10GB |
| 当前项目 | 单流 60K 订阅 | 60000 一次，51573 复跑 | 不稳定 |
| 当前项目 | 单流 70K 订阅 | 69467 一次，56653 复跑 | 不稳定 |
| 当前项目 | 单流 80K 订阅 | 49754/80000 | 失败 |
| 当前项目 | 三语言单容器 | C/C++/Go 各 10K | Docker bridge |
| 当前项目 | C++ 5×10K | 17590/50000 | Docker bridge |
| 当前项目 | Go 5×10K | 22303/50000 | Docker bridge |

V6 官方参考（Intel Xeon 8C/32GB/万兆）：

| 场景 | 流数 | 订阅者 | CPU | 内存 | P99 |
|---|---:|---:|---:|---:|---:|
| RTMP→FLV | 100 | 1,000 | 15% | 800MB | <500ms |
| RTMP→FLV | 500 | 5,000 | 45% | 3.5GB | <800ms |
| RTMP→HLS | 100 | 10,000 | 25% | 1.2GB | 3-6s |
| 单流最大订阅者 | 1 | 10,000+ | — | — | — |
| 最大流数量 | 10,000+ | — | — | — | — |

### 1.2 能不能说当前项目性能超过 V6？

**不能直接下结论。**

原因：

1. 当前 50K 是**单流、低码率 demo、K8s Node 客户端**；V6 数据是**多流、真实编码、8C/32GB**。
2. 当前项目没有 100/500/1,000 路流 × 订阅者的同口径数据。
3. 当前项目没有 10K 路流、10K 订阅者组合、长时间稳定性数据。
4. V6 的 100ns 是帧写入微基准；当前 2.6ms/93ms 是端到端/分发采样，不可直接比较。

可以确认的是：**当前项目在单流 fan-out 上已具备 50K 级能力，但多流扩展性和架构效率尚未证明。**

## 2. 架构差距

| 维度 | Monibuca V6 | 当前项目 |
|---|---|---|
| RingBuffer | lock-free SPMC，`fetch_add` 写、`ArcSwap` 读 | Tokio broadcast + 自定义 ring/GOP |
| 帧共享 | `Arc<AVFrame>` 零拷贝 | `Arc<SharedTag>`，但仍有每连接序列化/缓冲 |
| 分发 | 单读 Dispatcher，多 worker 可配置 | DispatcherPool 分片，broadcast 64 |
| 背压 | bounded channel，慢订阅者丢帧 | broadcast Lagged，每连接 Vec 缓冲 |
| 对象池 | BytesPool / ObjectPool / ThreadLocal | 部分 Vec 复用，无完整对象池 |
| 平台 | Tokio、parking_lot、DashMap、ArcSwap、Quinn、Bytes | Tokio、DashMap、Quinn、Bytes |
| 插件 | 内置 + 动态 `.so/.dylib` + WASM 沙箱 | 26 crate + WASM 插件，动态原生不足 |
| API | V5/V6/Zego 三表面 + gRPC | `/api` + gRPC + 部分 Admin |
| 监控 | 三级上报 + 三大仪表盘 + SSE | 指标/告警/Admin，缺少同等级大盘 |
| 压测 | 官方独立 stress（Rust，多协议） | 自研 C/C++/Go HTTP-FLV |
| 集群 | QUIC 集群插件 | QUIC 集群/故障切换 |
| 源码 | 闭源，预编译 | 开源 Rust workspace |

## 3. 功能差距

### 当前项目已覆盖

- RTMP 推/拉、HTTP-FLV、HLS TS/fMP4/LL-HLS/AES、RTSP TCP/UDP/Digest、SRT、WHEP/WHIP、WebTransport、GB28181 信令、ONVIF。
- MP4/HLS 录制、截图、FFmpeg 转码、SEI、Mix、scale。
- Room/Live/Meeting、鉴权、Admin RBAC/审计、gRPC TLS/token、SQLite 迁移、QUIC 集群、WASM 插件、告警、Edition 授权。
- Web SDK 重连/ABR。

### 相对 V6 的明确差距

1. **多流规模未验证**：没有 100/500/1,000 路流官方同口径数据。
2. **单流 10K+ 订阅已达标，但 10K 路流未验证**。
3. **原生编解码/转码深度**：当前主要依赖 FFmpeg 转码；V6 codec 层和原生处理链更完整。
4. **动态插件生态**：V6 支持 `.so/.dylib` 动态加载；当前以编译期 crate/WASM 为主。
5. **API 兼容面**：V6 有 V5/V6/Zego + gRPC；当前 API 兼容层较少。
6. **监控大盘**：V6 有流级/房间级/全站三级监控和 SSE 图表；当前 Admin/指标较基础。
7. **GB28181/ONVIF 真机**：当前仍是部分/待联调。
8. **长稳/生产验证**：V6 有商业部署与基准；当前是 RC，长稳数据不足。
9. **官方 stress 工具**：V6 有 Rust 多协议独立压测；当前自研工具仅 HTTP-FLV，官方工具本机 FLV pull 未跑通。

## 4. 性能差距判断

| 维度 | 判断 |
|---|---|
| 单流 fan-out | 当前 50K 实测不弱于 V6 文档 10K+，但环境/码率不同 |
| 多流吞吐 | 当前缺数据；V6 有 500 流/5K 订阅参考，当前大概率落后或未证明 |
| 每连接内存 | 当前 50K 约 2.1–2.2GB，仍有优化空间；V6 对象池/零拷贝更优 |
| 延迟 | 指标口径不同；V6 帧写入 100ns 是微基准，当前 P99 是端到端采样 |
| 扩展性 | V6 的 lock-free + 对象池 + 动态插件更适合大规模多流 |
| 稳定性 | V6 商业验证；当前 60K+ 已出现不稳定 |

## 5. 建议的公平对比实验

1. 相同媒体：同一 H.264/AAC、相同码率/GOP。
2. 相同硬件：4C/10GB Kiri，分别跑当前项目与 V6 二进制。
3. 场景矩阵：
   - 1 流 × 10K/30K/50K 订阅
   - 100 流 × 10/50 订阅
   - 500 流 × 10 订阅
   - 1,000 流 × 1/10 订阅
4. 指标：CPU、RSS、P99 分发延迟、丢帧、连接成功率、30 分钟长稳。
5. 客户端：同一 C/C++/Go 压测器，避免 Node/Docker bridge 干扰。

## 6. 最终评价

- **功能**：当前项目“广度高、深度和成熟度不足”。协议/功能列表接近 V6，但动态插件、API 兼容面、监控大盘、真机验收、长稳验证明显落后。
- **性能**：当前项目**单流 fan-out 已达 50K 级**，是可验证亮点；但**多流吞吐、每连接内存、延迟微基准**没有同口径数据，不能宣称超越 V6。V6 的 lock-free RingBuffer/对象池/单读 Dispatcher 架构更适合大规模多流。
- **下一步重点**：先补 100/500/1,000 流多流基准和 4C/10G 同机对比，再谈“超越”；功能上优先补动态插件、监控大盘、GB28181/ONVIF 真机与长稳。

## 参考

- <https://monibuca.com/guides/introduction/>
- <https://monibuca.com/concepts/architecture/>
- <https://monibuca.com/advanced/performance/>
- <https://monibuca.com/guides/stress/>
