# 再评估：当前项目 vs Monibuca V6（Rust）

日期：2026-11-30

## 结论摘要

| 维度 | 结论 |
|---|---|
| 100/500/1000 路多流 | 当前项目已在 Windows 4C 环境做到 100/500/1000 路全通过 |
| 1000×10 | 10000/10000，CPU 约 3.26 核，RSS 1.52GB |
| 500×10 | 5000/5000，CPU 约 2.4 核 |
| 单流 fan-out | 50K 可靠，60K 不稳定 |
| 多流 CPU 效率 | 已从 5.4 核降到 2.4–3.3 核，进入 V6 同量级 |
| 流数量 | 当前只验证到 1000 路；V6 宣称 10,000+ 路，差 10× 未证明 |
| 功能广度 | 接近 V6 |
| 功能深度/成熟度 | V6 明显领先 |
| Kiri 容器复现 | Docker bridge 下 500×10 仍失败，需 K8s pod 网络 |

**总体判断：当前项目已经不再是“单流能跑、多流很差”的状态；多流 fan-out 已达到可对比水平。但“1000 路×10 订阅全通过”是在 Windows 宿主 4C、低码率 test.mp4 上取得，Kiri 容器内尚未复现，不能宣称全面超越 V6。**

## 1. 最新性能数据

### 当前项目

| 场景 | 成功 | CPU | RSS | 环境 |
|---|---:|---:|---:|---|
| 100×10 | 1000/1000 | 0.2 核 | 193MiB | Windows 宿主 4C |
| 500×10 | 5000/5000 | 2.4 核 | ~1GiB | Windows 宿主 4C |
| 1000×1 | 1000/1000 | 1.3 核 | 1.14GiB | Windows 宿主 4C |
| 1000×10 | 10000/10000 | 3.26 核 | 1.52GiB | Windows 宿主 4C |
| 单流 20K | 20000/20000 | 531m | 394MiB | K8s Node |
| 单流 50K | 50000/50000 | — | 2.1–2.2GiB | K8s Node |
| 单流 60K | 60000 一次，51573 复跑 | — | — | K8s Node |

### V6 官方参考

测试环境：Intel Xeon 8C/32GB/万兆。

| 场景 | 流 | 订阅 | CPU | 内存 | P99 |
|---|---:|---:|---:|---:|---:|
| RTMP→FLV | 100 | 1,000 | 15%（1.2核） | 800MB | <500ms |
| RTMP→FLV | 500 | 5,000 | 45%（3.6核） | 3.5GB | <800ms |
| RTMP→HLS | 100 | 10,000 | 25%（2.0核） | 1.2GB | 3–6s |
| 单流最大订阅 | 1 | 10,000+ | — | — | — |
| 最大流数量 | 10,000+ | — | — | — | — |

## 2. 性能差距判断

### 2.1 多流 fan-out：已进入同一量级

```text
V6 500×5000：3.6核，3.5GB
当前 500×10：2.4核，~1GB
当前 1000×10：3.26核，1.52GB
```

按订阅数折算：

```text
V6 5000 订阅：0.72 mCPU/订阅
当前 5000 订阅：0.48 mCPU/订阅
当前 10000 订阅：0.33 mCPU/订阅
```

当前每订阅 CPU 不低于 V6 参考，但这**不能直接等同于超越**：

1. 当前 test.mp4 约 99KB/3s，码率约 264kbps；V6 基准码率未公开，通常更高。
2. 当前是 Windows 宿主 4C，V6 是 8C/32GB。
3. 当前 1000×10 是 1000 路流、每流 10 订阅；V6 的 10,000 路流未测。
4. 当前 Hub 使用 1MiB/连接缓冲；高码率下 CPU/内存会上升。

### 2.2 流数量：最大差距

```text
当前已验证：1000 路
V6 宣称：10,000+ 路
```

1000 路×10 订阅已 3.26 核；10,000 路在 4C 下不可能，需要更多核/分片。**这是当前最明确的功能性性能差距。**

### 2.3 单流 fan-out

```text
当前：50K 可靠，60K 不稳定
V6：单流 10,000+ 订阅
```

当前单流 fan-out 数值更高，但同样是低码率 demo；不能据此说单流超过 V6。

### 2.4 延迟口径

```text
V6：约100ns 帧写入微基准；1K 订阅 P99<500ms
当前：20K 订阅 P99 2.6ms；30K P99 93ms
```

指标口径不同，不能直接比较。当前需要补“帧写入微基准”和“端到端播放延迟”。

### 2.5 Kiri 容器内复现

```text
server3（Hub 默认开启）在 Kiri Docker bridge 500×10：
ok=1590/5000
```

原因指向 Docker Desktop/Kiri bridge 的端口/NAT/conntrack，以及 Docker 仅暴露 2 CPU；不是 Hub 代码回归。**Kiri 容器内的 500×10 尚未复现，多流数据目前主要来自 Windows 宿主。**

## 3. 架构差距

| 维度 | V6 | 当前 |
|---|---|---|
| RingBuffer | lock-free SPMC，`ArcSwap` 读 | Tokio broadcast + 自定义 ring |
| 帧共享 | `Arc<AVFrame>` 零拷贝 | `Arc<SharedTag>` + 预序列化 FLV |
| 分发 | 单读 Dispatcher + 多 worker | DispatcherPool + 每流 fan-out Hub |
| 背压 | bounded channel，慢订阅者丢帧 | 1MiB/连接缓冲，超限断连 |
| 对象池 | BytesPool/ObjectPool/ThreadLocal | 部分 Vec 复用，无完整对象池 |
| 插件 | 内置 + `.so/.dylib` + WASM | 26 crate + WASM，动态原生不足 |
| API | V5/V6/Zego + gRPC | `/api` + gRPC + Admin |
| 监控 | 三级上报 + 三大仪表盘 | `/metrics` + 基础告警/Admin |
| 集群 | QUIC 集群 | QUIC 集群/故障切换 |
| 压测 | 官方 Rust 多协议 stress | 官方 stress + 自研 C/C++/Go |

**当前 Hub 已接近 V6 “单读广播 + 非阻塞写”的思路，但 RingBuffer/对象池/动态插件仍有明显差距。**

## 4. 功能差距

当前已覆盖：

```text
RTMP、HTTP-FLV、HLS、RTSP、SRT、WebRTC/WHEP/WHIP、
WebTransport、GB28181、ONVIF、录制、截图、转码、
Room/Live/Meeting、鉴权/Admin、gRPC、SQLite、
QUIC 集群、WASM、告警、Web SDK、Prometheus /metrics
```

相对 V6 的明确差距：

1. **10,000 路流未验证**：当前只到 1000 路。
2. **动态原生插件**：V6 支持 `.so/.dylib`；当前以编译期/WASM 为主。
3. **API 兼容面**：V6 有 V5/V6/Zego 三表面；当前兼容层少。
4. **监控大盘**：V6 有流/房间/全站三级大盘和 SSE；当前只有指标端点。
5. **GB28181/ONVIF 真机**：当前仍部分/待验收。
6. **高码率/长稳**：当前基准是低码率 demo，缺 30 分钟以上长稳。
7. **官方 stress FLV 拉流**：Linux stress 的 FLV pull 驱动未跑通，当前用自研 Go 客户端补位。

## 5. 最终评价

### 性能

```text
单流 fan-out：当前 50K 级，数值高于 V6 的 10K+ 宣称，但码率不同
多流 fan-out：当前 1000×10 全通过，3.26 核，已进入 V6 同量级
流数量：当前 1000 vs V6 10,000+，最大差距
延迟：口径不同，未证明
Kiri 容器：Docker bridge 下多流未复现
```

### 功能

```text
广度接近，深度和成熟度落后
动态插件、API 面、监控大盘、真机验收、长稳是主要短板
```

### 结论

**当前项目已经从“多流 CPU 不可用”提升到“1000×10 全通过、500×10 2.4 核”的水平；在多流 fan-out 上已可与 V6 同口径讨论。但 V6 的 10,000 路流、锁自由 RingBuffer、对象池、动态插件和商业验证仍是明确领先项。当前不能宣称全面超越 V6。**

## 6. 下一步优先级

1. 在 K8s pod 网络复现 500×10 / 1000×10（绕开 Docker bridge）。
2. 用 1–2Mbps 真实媒体复测，校准码率影响。
3. 10,000 路流分片/多节点验证。
4. 动态原生插件 + V6 API 兼容层。
5. 监控大盘/SSE。
6. 30 分钟长稳。

## 参考

- <https://monibuca.com/guides/introduction/>
- <https://monibuca.com/concepts/architecture/>
- <https://monibuca.com/advanced/performance/>
- <https://monibuca.com/guides/stress/>
