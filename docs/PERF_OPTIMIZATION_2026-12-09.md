# 性能优化记录（2026-12-09）

目标：对标 Monibuca Rust v6 的功能/性能指标，做可验证的代码重构与优化；
每次基准测试都从干净环境启动。

## 1. 测试环境

```text
OS       Windows 10 Pro 19045
CPU      Intel Core i5-4210M @ 2.60GHz（2 核 4 线程）
内存     11.7 GiB
Rust     1.94.1
基线     git 5881f2d（优化前）
工具     scripts/perf_clean_10k.ps1
```

干净环境协议：

1. 结束所有 `m7s-rs`/`ffmpeg`/`chrome` 进程；
2. 确认 8180 无监听，否则拒绝测试；
3. 扩大 Windows 动态端口（20000–59999）；
4. 启动一个新 release 进程；
5. 需要真实流时用 ffmpeg 推 `data/bench/h264a.flv` 到 `live/test`；
6. `loadgen` 建 10000 个 HTTP-FLV 观看连接；
7. 读取进程 CPU/RSS 与 `/api/summary`；
8. 结束进程并恢复端口范围。

脚本：

```powershell
powershell -File scripts/perf_clean_10k.ps1 -Binary target\release\m7s-rs.exe `
  -Viewers 10000 -Seconds 10 -PushFile data\bench\h264a.flv
```

## 2. 改动

`src/http_flv.rs` 的每流 Hub：

- **共享批缓冲复用**：不再为每帧分配 `Vec`；所有当前可读 tag 写入同一个
  可复用 batch；
- **可写 socket 直写**：客户端 per-viewer 输出缓冲为空时，直接从共享 batch
  调用 `poll_write`，避免“复制到每客户端 Vec 再 drain”的双重拷贝；只有
  `Pending`/部分写才落入 per-client 缓冲；
- **按流合并写（默认 1ms）**：当单流观众数 ≥128 时，Hub 最多等待 1ms
  将多帧合并为一次 `write`，减少 10K 级观众下的 syscall/唤醒次数；
  可通过 `M7S_FLV_HUB_BATCH_MS=0` 关闭，`M7S_FLV_HUB_BATCH_MS=N` 调整；
- 小于 128 观众的流不增加任何延迟，保持低延迟和小流量测试行为不变。

## 3. 结果（干净环境，3 轮 A/B，交替运行）

负载：真实 RTMP 推流 `data/bench/h264a.flv`，10000 HTTP-FLV 观众，10s 保持。

| 版本 | CPU 秒（3 轮） | 平均 CPU | 成功连接 | RSS |
|---|---|---|---|---|
| 基线 5881f2d | 4.72 / 4.38 / 4.52 | 4.54 s | 10000/10000 | ~20 MiB |
| 优化后 | 2.83 / 3.08 / 3.36 | 3.09 s | 10000/10000 | ~20–22 MiB |

```text
平均 CPU 降幅：约 31.9%
所有轮次连接成功率：100%
```

低码率 demo 流（每 tag 仅 ~20B）几乎不受拷贝影响，优化收益主要来自
真实码流下的 per-client 拷贝与 syscall 合并；这也说明该优化针对生产负载。

## 4. 帧写微基准

`tests/perf_frames.rs`（默认 ignore）：

```powershell
cargo test --release --test perf_frames -- --ignored --nocapture
```

本机结果：

```text
frame_dispatch_ns=101.79
frame_serialize_ns=189.07
```

- `frame_dispatch_ns`：`Dispatcher::push` + 单订阅者 `try_next`，
  约 **102 ns/帧**，与 v6 公开宣称的 `~100ns frame write` 同一量级；
- `frame_serialize_ns`：`FlvTag::new` + 完整 FLV tag 序列化，
  首次序列化开销约 **189 ns/帧**（每 tag 只序列化一次并被所有观众共享）。

v6 为闭源商业产品，以上为其公开指标；本表是本环境可复现的自测值，不声称
逐项超越。

## 5. 正确性门（优化后）

```text
cargo fmt --all -- --check              exit 0
cargo test --workspace                  exit 0, 277 passed
cargo clippy --workspace --all-targets  exit 0, 0 warning
```

优化后行为回归覆盖：

- `tests/rtmp_publish.rs`：小流量（1 观众）不触发 1ms 合并，FLV tag 即时可读；
- HTTP-FLV 10K 连接全部成功；
- 全 workspace 测试通过。

## 6. 版本

代码版本：`0.4.0`；标签：`v0.4.0`。

## 7. 20K 观众扩展（单轮补充）

干净环境、真实 `h264a.flv` 推流、20000 HTTP-FLV 观众、10s：

| 版本 | 成功 | CPU | RSS |
|---|---|---|---|
| 基线 | 20000/20000 | 12.06s | 26.3 MiB |
| 优化后 | 20000/20000 | 11.38s | 415.6 MiB（采样时连接仍在关闭） |

20K 时内核发送与连接建立占比更高，1ms 合并的收益约为 5.6%；
RSS 采样受“连接刚断开、Hub 缓冲尚未释放”影响，不能与 10K 数值直接比较。
两个版本均 20000/20000 成功，未出现丢连接。
## 8. 含延迟采样的复测（同一轮干净环境）

为 Hub 增加每 64 帧一次的投递延迟采样后，同二进制 A/B：

| 版本 | CPU（2 轮） | 平均 CPU | p99 延迟 | 成功 |
|---|---|---|---|---|
| 基线 | 6.56 / 6.27 | 6.42s | 未采样 | 10000/10000 |
| 优化后（默认 1ms） | 4.86 / 4.73 | 4.80s | 20.4–21.0ms | 10000/10000 |

```text
CPU 降幅：约 25.2%
```

同一优化版本的两种模式对比：

| Hub 合并 | CPU 平均 | p99 |
|---|---|---|
| `M7S_FLV_HUB_BATCH_MS=0` | 6.8s | 6.2–9.5ms |
| 默认 1ms | 5.29s | 15.2–17.1ms |

1ms 合并用约 7–9ms 的 p99 换约 20% CPU；需要极低延迟时可用
`M7S_FLV_HUB_BATCH_MS=0` 关闭，1 万级观众默认仍保持约 20ms p99。

## 9. 版本

代码版本：`0.4.1`；标签：`v0.4.1`。
## 10. Hub 序列化零分配（v0.4.2）

Hub 的 batch 不再调用 `tag.bytes()`（首次序列化会分配一个独立 `Vec`），
改为 `tag.write_to(&mut batch)` 直接追加到复用缓冲。

微基准：

```text
frame_serialize_ns=267.05   （分配新 Vec + 序列化）
frame_write_to_ns=17.81     （复用缓冲，无分配）
```

真实 10K 观众负载下 CPU 基本不变（内核发送占主导）；该改动主要消除
每帧分配与内存抖动，对多流/高帧率场景更友好，且单流行为不变。

版本：0.4.2；标签 v0.4.2。
## 11. 微秒级合并窗口（v0.4.3）

合并窗口从毫秒改为微秒，支持：

```text
M7S_FLV_HUB_BATCH_US=500|1000|0   # 首选
M7S_FLV_HUB_BATCH_MS=1           # 兼容旧写法
默认 1000us（1ms）
```

干净环境 10K 真实推流、2 轮：

| 窗口 | CPU 平均 | p99 |
|---|---|---|
| 0（关闭） | 4.23s | 4.9–10.4ms |
| 500us | 2.89s | 17.9–24.6ms |
| 1000us | 3.19s | 18.4–20.6ms |

结论：500us 与 1ms 的 CPU 同档，p99 受调度抖动影响较大；默认保留
1000us，低延迟场景用 `M7S_FLV_HUB_BATCH_US=0`，需要更细粒度可调 500us。

版本：0.4.3；标签 v0.4.3。
## 12. Ring 懒分配（v0.4.4）

`RingBuffer` 的 slots 改为 `OnceLock`，首次 `push` 才分配：

- 未发布/空闲流只保留 header，不再预分配 1024 个 slot；
- 发布时首次写入分配，之后路径不变；
- 10K/20K 纯流目录场景内存明显下降，直播路径 10K 观众仍 10000/10000。

干净环境：

| 场景 | 优化前 RSS | 优化后 RSS |
|---|---|---|
| 10K 流 + 10K 观众 | 1211.5 MiB | 1054.5 MiB |
| 20K 流 + 20K 观众 | 2403.3 MiB | 2042.4 MiB |

10K 真实推流观众复测：CPU 3.12s，p99 约 18.7ms，10000/10000。\n\n注：20K 行的 lazy 轮有 588 个连接因客户端端口/时序失败，RSS 仅作趋势参考；\n10K 行为干净全成功对比（10000/10000）。

版本：0.4.4；标签 v0.4.4。
## 13. Dispatcher 懒分配（v0.4.5）

`Dispatcher` 的 broadcast ring 同样改为首次订阅才创建：

- 从未有观众的流不再为 150 容量 ring 分配内存；
- `push` 在无订阅者时直接跳过 send；
- 首个订阅者创建 ring，之后热路径不变。

干净环境，20K 空闲流（只创建、无观众）：

| 版本 | RSS |
|---|---|
| 基线（ring+dispatcher 均预分配） | 902.0 MiB |
| v0.4.4（仅 ring 懒分配） | 587.2 MiB |
| v0.4.5（ring+dispatcher 懒分配） | **425.4 MiB** |

相对基线下降约 **52.8%**；相对 v0.4.4 再降约 27.5%。

10K 真实推流观众复测：10000/10000，CPU 3.30s，p99 约 17.3ms。

版本：0.4.5；标签 v0.4.5。
## 14. Stream 旧通道懒分配（v0.4.6）

`Stream` 的 legacy broadcast（recorder/subscribe）与 tap broadcast 也改为
首次使用才创建；无订阅时 `push` 跳过 send。

干净环境，20K 空闲流（只创建、无观众）：

| 版本 | RSS |
|---|---|
| 基线 | 902.0 MiB |
| v0.4.4（ring 懒分配） | 587.2 MiB |
| v0.4.5（+ dispatcher 懒分配） | 427.1 MiB |
| v0.4.6（+ legacy/tap 通道懒分配） | **340.4 MiB** |

累计相对基线下降约 **62.3%**，相对 v0.4.5 再降约 20.3%。

10K 真实推流观众：10000/10000 成功，活跃路径正常。

版本：0.4.6；标签 v0.4.6。
## 15. 延迟直方图懒分配（v0.4.7）

每个 Stream 之前预分配 4096 个 `AtomicU32`（约 16KB）的延迟环形直方图；
改为首次 `record_latency` 才分配。

干净环境，20K 空闲流：

| 版本 | RSS |
|---|---|
| 基线 | 902.0 MiB |
| v0.4.6（ring/dispatcher/通道懒分配） | 338.2 MiB |
| **v0.4.7（+ 延迟直方图懒分配）** | **21.0 MiB** |

累计相对基线下降约 **97.7%**。

10K 真实推流观众：10000/10000，RSS 约 20MiB，p99 约 19.5ms。

版本：0.4.7；标签 v0.4.7。
## 16. 20K 观众活跃路径复测（v0.4.7）

干净环境、真实 `h264a.flv` 推流、20000 HTTP-FLV 观众、10s：

| 版本 | 成功 | CPU | RSS | p99 |
|---|---|---|---|---|
| 基线 `5881f2d` | 20000/20000 | 17.58s | 1236.2 MiB | 未采样 |
| v0.4.7 | 20000/20000 | 16.42s | **76.9 MiB** | 7.3ms |

活跃路径 RSS 下降约 **93.8%**，CPU 下降约 6.6%；连接全部成功。
基线 RSS 高主要来自旧 Hub 的每客户端缓冲与预分配结构。

版本保持 0.4.7（本轮仅复测与文档更新）。
## 17. 稳态内存与 Hub 缓冲上限（v0.4.8）

### 17.1 测量协议修正

此前部分 RSS 数字是在 loadgen 返回、连接关闭后采样（例如 10K 观众约
20MiB），不能代表连接保持期间的稳态内存。新的
`scripts/perf_clean_10k.ps1` 在 loadgen 后台运行时、ramp 完成后的保持
阶段采样 3 秒窗口，输出 `rss_mb`、`cpu_3s`、`subscribers_steady`。

下文第 3/16 节中的 `~20MiB` 是连接关闭后数值；以本节稳态值为准。

### 17.2 10K 观众稳态与 Hub 缓冲上限

负载：真实 `h264a.flv` 推流，10000 观众，ramp 10s，保持 15s，采样
ramp 后 2s 起的 3s 窗口；`M7S_FLV_HUB_MAX_BUFFER` 控制每客户端最多
积压多少字节，超过则断开该客户端。

| 缓冲上限 | 稳态 RSS | CPU/3s | 稳态 subscriber |
|---|---|---|---|
| 64 KiB | 57.3 MiB | 0.61s | 497（大量断开） |
| 128 KiB | 612.8 MiB | 1.09s | 4981 |
| 192 KiB | 1509.5 MiB | 0.84s | 9280 |
| 256 KiB | 1632.2 MiB | 0.64s | 10001 |
| 1 MiB（默认） | 1424.0 MiB | 0.69s | 10001 |

结论：

- 内存主要来自 10K 客户端在 Windows 上排空 TCP 的积压，而非结构泄漏；
- 上限越小越省内存，但更早断开慢客户端；
- 默认保留 1MiB 以保证 10000/10000 连接保持，可用
  `M7S_FLV_HUB_MAX_BUFFER=131072` 等在内存/保留率之间取舍；
- 所有配置下 loadgen 初始连接成功 10000/10000。

版本：0.4.8；标签 v0.4.8。
## 18. 客户端缓冲偏移优化尝试（未采用）

尝试在 HubClient 中把 `Vec::drain(..n)` 改为 `start` 偏移，减少部分写时的 memmove。

干净环境 10K 观众稳态：

| 版本 | 稳态 RSS | CPU/3s | subscriber |
|---|---|---|---|
| v0.4.8 | 1424.0 MiB | 0.69s | 10001 |
| start 偏移尝试 | 1546.5 MiB | 0.84s | 10000 |

偏移版本反而略差，已回退，不进入版本。
## 19. 默认参数稳态复核（v0.4.8）

10K 真实推流观众，稳态 3s 采样：

| 配置 | 稳态 RSS | CPU/3s | subscriber |
|---|---|---|---|
| Hub batch 0us | 1603.0 MiB | 1.02s | 10000 |
| Hub batch 默认 1000us | 1636.9 MiB | 0.73s | 10000 |

1ms 合并 CPU 更低、RSS 基本相同，默认保留。

HTTP send buffer：

| SNDBUF | 稳态 RSS | CPU/3s |
|---|---|---|
| 64KiB（默认） | 1615.3 MiB | 0.58s |
| 256KiB | 1571.2 MiB | 0.70s |

256KiB 只小幅降低进程 RSS（内存转入内核），CPU 反而更高，不调整默认。

结论：当前默认（1ms 合并、64KiB SNDBUF、1MiB Hub 积压上限）在本机
10K 稳态下是较好的折中；内存主要受慢客户端排空速度影响。
## 20. HLS 段响应合并写（v0.4.9）

HLS segment 响应之前先写 header、再写 TS body（两次 write），Nagle 已关闭，
因此产生两个 TCP 段。改为 `write_vectored` 一次提交两个 `IoSlice`。

HLS 基准（demo 流，20 并发，8s，每轮新进程；两轮）：

| 版本 | requests | rps 平均 | p99 平均 | CPU 平均 |
|---|---|---|---|---|
| v0.4.8 | 6269 / 6381 | 790.6 | 61.9ms | 37.6% |
| v0.4.9 | 6680 / 6372 | **815.8** | **51.2ms** | **34.0%** |

rps 约 +3.2%，p99 约 -17%，CPU 约 -9.6%（单机噪声仍存在，方向一致）。
`scripts/hls_bench.ps1` 每轮启动新进程；正式对比前手动清理残留进程。

版本：0.4.9；标签 v0.4.9。
## 21. HLS playlist 缓存尝试（未采用）

尝试按最后 segment seq 缓存生成的 m3u8，减少每次 playlist 请求的格式化。

HLS 基准（20 并发，8s，两轮）：

| 版本 | rps 平均 | p99 平均 | CPU 平均 |
|---|---|---|---|
| v0.4.9 | 807.7 | 48.6ms | 33.8% |
| playlist 缓存 | 824.1 | 41.2ms | 36.3% |

rps/p99 方向略好但 CPU 反而升高，且单机噪声大；缓存未证明收益，已回退。
HLS 主收益仍来自 v0.4.9 的 segment 合并写。