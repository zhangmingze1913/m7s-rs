# 第三次评估：当前项目 vs Monibuca V6（Rust）

日期：2026-11-30

## 结论摘要

| 维度 | 当前项目 | V6 | 判断 |
|---|---|---|---|
| 100/500/1000 路推流 | 官方 stress 全部复现 | 支持 | 已对齐 |
| 100×10 | 1000/1000，0.2核 | 100/1000，1.2核 | 当前更低，但码率低 |
| 500×10 | 5000/5000，2.4核 | 500/5000，3.6核 | 当前更低，但码率低 |
| 1000×10 | 10000/10000，3.26核 | 无同口径 | 当前独有数据 |
| 2000×1 | 2000/2000，3.3核 | 10,000+ 路宣称 | 当前上限约 2000 |
| 5000×1 | 失败 | 10,000+ 路宣称 | 差 5× |
| 高码率 2.3Mbps | 50×10 402/500 | 未测 | 单节点网络受限 |
| 单流 fan-out | 50K 可靠，60K 不稳 | 10K+ | 当前数值更高，码率不同 |
| 功能广度 | 26 插件、V6 API 别名 | 25+ 插件、三 API 面 | 接近 |
| 功能深度 | 动态插件/大盘不足 | 动态 .so/WASM、监控大盘 | V6 领先 |

**总评：当前项目在多流 fan-out 上已从明显落后提升到与 V6 同一量级；1000×10 全通过是当前最强数据。但 10,000 路、真实高码率、Kiri 容器内 500/1000、动态插件/监控大盘仍是明确差距，不能宣称全面超越。**

## 1. 最新性能数据

### 官方 stress 推流

| 路数 | 流注册 | 服务端 RSS | CPU 秒 |
|---:|---:|---:|---:|
| 100 | 100 | 59MiB | 0.47s |
| 500 | 500 | 243MiB | 4.98s |
| 1000 | 1000 | 383MiB | 5.47s |

### 多流 fan-out（Windows 宿主 4C，低码率 test.mp4）

| 场景 | 成功 | CPU | RSS |
|---|---:|---:|---:|
| 100×10 | 1000/1000 | 0.2 核 | 193MiB |
| 500×10 | 5000/5000 | 2.4 核 | ~1GiB |
| 1000×10 | 10000/10000 | 3.26 核 | 1.52GiB |
| 2000×1 | 2000/2000 | 3.3 核 | 853MiB |
| 5000×1 | 失败 | — | — |

### Kiri 容器

| 场景 | 结果 |
|---|---:|
| 100×10 host | 927/1000，1.7核 |
| 500×10 host | 133/5000 |
| 500×10 bridge | 1590/5000 |
| 2.3Mbps 100×10 | 14/1000 |
| 2.3Mbps 50×10 | 402/500 |

K8s 可启动，但导入 server3 镜像时 Kiri 管道断开，500/1000 pod 网络未复现。

## 2. 与 V6 官方参考对比

V6（Intel Xeon 8C/32GB/万兆）：

```text
100 路/1000 订阅 -> CPU 15%（1.2核），RSS 800MB，P99<500ms
500 路/5000 订阅 -> CPU 45%（3.6核），RSS 3.5GB，P99<800ms
单流 10,000+ 订阅
最大 10,000+ 路
```

当前：

```text
100×10 -> 0.2核，193MiB
500×10 -> 2.4核，~1GiB
1000×10 -> 3.26核，1.52GiB
```

按订阅折算：

```text
V6 5000 订阅：0.72 mCPU/订阅
当前 5000 订阅：0.48 mCPU/订阅
当前 10000 订阅：0.33 mCPU/订阅
```

**注意：当前 test.mp4 约 264kbps，V6 基准码率更高；当前是 4C，V6 是 8C/32GB。因此不能把“每订阅 CPU 更低”直接等同于性能超越。**

## 3. 性能差距

### 3.1 已缩小

```text
多流 fan-out：5.4核/95.7% -> 2.4核/100%（500×10）
1000×10：63% -> 100%（ramp 20s + 客户端 drain）
100/500/1000 路推流：官方 stress 全部复现
```

### 3.2 仍落后

```text
1. 10,000 路流：当前 2000 路通过，5000 失败
2. 真实高码率：2.3Mbps 单节点网络/CPU 不足
3. Kiri K8s 容器内 500/1000：未复现
4. 长稳：无 30 分钟数据
5. 延迟：V6 100ns 微基准，当前 P99 口径不同
```

## 4. 架构差距

| 维度 | V6 | 当前 |
|---|---|---|
| RingBuffer | lock-free SPMC | Tokio broadcast + ring |
| 帧共享 | `Arc<AVFrame>` | `Arc<SharedTag>` + FLV 预序列化 |
| 分发 | 单读 Dispatcher + 多 worker | DispatcherPool + 每流 Hub |
| 背压 | bounded channel | 1MiB/连接，超限断连 |
| 对象池 | BytesPool/ObjectPool | 部分 Vec 复用 |
| 插件 | 内置 + `.so/.dylib` + WASM | 26 crate + WASM |
| API | V5/V6/Zego | `/api` + `/v6/api` 别名 |
| 监控 | 三级上报 + 大盘 | `/metrics` + 基础告警 |
| 集群 | QUIC | QUIC 集群 |

当前 Hub 已接近 V6 的“单读广播 + 非阻塞写”，但 RingBuffer、对象池、动态插件仍有差距。

## 5. 功能差距

已覆盖：

```text
RTMP、HTTP-FLV、HLS、RTSP、SRT、WebRTC/WHEP/WHIP、
WebTransport、GB28181、ONVIF、录制、截图、转码、
Room/Live/Meeting、鉴权/Admin、gRPC、SQLite、
QUIC 集群、WASM、告警、Web SDK、Prometheus /metrics、
/v6/api/streams、/v6/api/system/info、/v6/api/plugins
```

明确差距：

```text
动态 .so/.dylib 插件
V6 V5/Zego 完整兼容层
监控大盘/SSE
GB28181/ONVIF 真机
10,000 路流
高码率/30 分钟长稳
官方 stress FLV 拉流驱动
```

## 6. 最终评价

```text
性能：
  多流 fan-out 已达 V6 同量级
  1000×10 全通过、500×10 2.4核
  2000 路单节点上限
  10,000 路、高码率、容器内 500/1000 未完成

功能：
  广度接近 V6
  深度/生态/成熟度落后

结论：
  当前项目是“单流 50K、多流 1000×10”的开源实现
  不能宣称全面超越 V6
  但已不是早期“多流不可用”的状态
```

## 参考

- <https://monibuca.com/guides/introduction/>
- <https://monibuca.com/concepts/architecture/>
- <https://monibuca.com/advanced/performance/>
- <https://monibuca.com/guides/stress/>

## 5000 路推流复测（仅 push，无 FLV）

```text
官方 stress push 5000
观察点：streams=2749
服务端进程随后退出，RSS 采样为 0
```

结论：

```text
5000 路仅推流也在约 2750 路时崩溃
不是 FLV fan-out 导致
需继续定位：fd/任务数/内存峰值/客户端压力
2000 路仍是通过上限
```
## 5000 路推流复测修正

- 4000 路 25s：streams=2673，RSS 940MiB，服务端存活
- 5000 路 60s：streams=4681，RSS 797MiB，服务端存活
- 5000 路 60s 后启动 5000 FLV：服务端已退出（RSS 8MiB），FLV 全失败

结论：

```text
5000 路注册很慢（60s 仅 4681）
服务端在 5000 路长时间运行后仍会退出
2000 路是稳定上限
5000 路不是简单“FLV 导致”
```
## 5000 路监控复测

```text
t=12 streams=3977 RSS=788MiB handles=4414
t=24 streams=4275 RSS=1514MiB
t=36 streams=4465 RSS=2045MiB
t=48 streams=4939 RSS=2519MiB
t=60 streams=5000 RSS=2378MiB
t=72 streams=5000 RSS=99MiB
t=84 streams=0 RSS=186MiB
```

结论：

```text
服务端可注册 5000 路，峰值 RSS 约 2.5GiB
但 72s 后 RSS 骤降、流被清空
5000 路长时间运行不稳定
2000 路仍是稳定上限
```

另一轮 5000 路 + 45s 后启动 5000 FLV：服务端 RSS 8MiB、FLV 全失败，进一步说明 5000 路不稳定。
## gop_cache=100 与多客户端 5000 路测试

gop_cache=100：

```text
t=12 streams=4498 RSS=675MiB
t=24 streams=4992 RSS=1518MiB
t=36 streams=5000 RSS=2285MiB
t=48 streams=5000 RSS=3264MiB
t=60 streams=5000 RSS=2672MiB
t=72 streams=0  RSS=934MiB
```

两个 stress 进程各 2500 路（a_/b_）：

```text
30s 时 streams=465
5000 FLV: ok=2 failed=4998
```

结论：

```text
5000 路可短暂注册到 5000，但官方 stress 客户端在 ~60s 停止/断开
两个 2500 客户端反而注册更慢（465 路）
当前 5000 路失败主要是客户端压力与注册速率，不是服务端明确崩溃
2000 路仍是可稳定验证上限
```
## SSE 监控

新增 GET /events，每秒推送 stream/subscriber 计数，已验证连续两帧输出。

## 5×1000 分布式推流

```text
5 个 stress 进程，各 1000 路，间隔 2s 启动
t=15 streams=4381 RSS=1250MiB
t=30 streams=0   RSS=538MiB
t=45 streams=0   RSS=124MiB
```

判断：

```text
服务端在 15s 内接收 4381 路，进程存活
30s 时所有流消失，5 个 stress 客户端均停止/崩溃
5000 路验证仍受客户端进程数/资源限制
```

单节点服务端容量不能由当前 Windows stress 多进程可靠验证；需要 K8s 或多台压测机。
## 5000 路慢速 ramp

官方 stress：

```text
--push 5000 --ramp-batch 50 --ramp-interval 2 --duration 240
```

监控：

```text
t=30  streams=749  RSS=464MiB
t=60  streams=1508 RSS=1408MiB
t=90  streams=2106 RSS=2549MiB
t=120 streams=2715 RSS=3786MiB
t=150 streams=3215 RSS=4846MiB
t=180 streams=3700 RSS=5968MiB
```

结论：

```text
慢速 ramp 可稳定注册到 3700 路，服务端存活
180s 仍在增长，需更长 duration 才能到 5000
每流 RSS 约 1.6MB，是 10K 路的主要障碍
5000 路需要约 8GB，10K 路单节点不可行
```

优化方向：降低每流缓存/缓冲，或对无订阅者的流不保留完整 GOP。
## 懒 GOP 缓存结果

无订阅者时不写 ring；5000 ramp 在 3165 路时 RSS 4582MiB（原约 4846MiB），仅小幅下降。每流约 1.45MB，说明 ring 不是主要内存来源，需继续查 Stream/缓冲/任务固定开销。

## 5000 路长 ramp 最终结果

```text
t=60  streams=1500 RSS=1174MiB
t=120 streams=2733 RSS=3478MiB
t=180 streams=3653 RSS=4738MiB
t=240 streams=0    RSS=29MiB
t=300 streams=0    RSS=302MiB
```

结论：

```text
3653 路时 RSS 4.7GiB，随后服务端崩溃/流清零
5000 路长 ramp 仍不可用
单节点稳定上限约 2000–3000 路
5000/10000 必须分片/多节点
```