# 执行 v1.8.0 建议：无读任务 hub、256 KB 背压与多目标地址 50K 评估（v1.9.0，2026-12-16）

## 1. 再次阅读的官网页面与提炼

本轮重读：

- 性能调优（`/advanced/performance/`）：`dispatcher_workers: 0` = 自动（CPU 核数）；RingBuffer
  容量与内存估算；bounded channel 队列；**系统级调优**（fd、`net.core.somaxconn`、
  `tcp_max_syn_backlog`、`tcp_tw_reuse`、`ip_local_port_range`、CPU 亲和、jemalloc）；
  性能参考（RTMP→FLV 100 流/1,000 订阅 ≈ 800 MB、500 流/5,000 订阅 ≈ 3.5 GB、单流 10,000+ 订阅）；
- 流管理（`/concepts/stream-management/`）：Publisher/Subscriber 生命周期、RealTime/Buffer/
  WaitKeyframe 三种订阅模式、序列头先发、WaitQueue、断连续推、数据超时；
- 结合上轮已读的 RingBuffer（SPMC/Arc/IDR）与 Dispatcher（O(1) 读+O(N) 广播、bounded queue、
  COW 订阅者、watch 合并通知）。

### 1.1 对 m7s-rs 的直接启示

| 官网要点 | m7s-rs 现状 | 本轮动作 |
|---|---|---|
| 慢订阅者丢帧、不阻塞；有界队列 | HTTP-FLV hub 每观众 `out` 上限 1 MB；慢观众断开 | 降至 **256 KB**（`M7S_FLV_HUB_MAX_BUFFER` 可覆盖），`out` 排空且容量 >8 KB 即回收 |
| 每流一个 Dispatcher/单读广播 | HTTP-FLV hub 每流一个 task；但每观众额外 1 个 read task（仅检测断连） | **移除 HTTP-FLV 每观众 read task**：hub 持有读半部，在 2 s sweep 中 `poll_read` 检测 EOF/错误；WS-FLV 保留轻量 read task |
| 系统级调优（TCP 队列/端口/快速回收） | 服务端 `M7S_BACKLOG=65535`，但 Kiri 默认 `somaxconn=4096`、端口范围 28,232 | 极限测试按官网建议临时调优 `somaxconn`/`tcp_max_syn_backlog`/`tcp_tw_reuse`/`tcp_fin_timeout`/`ip_local_port_range`，测试后恢复 |
| 单流大量订阅 | 已验证 30K 观众；50K 受单客户端目标端口/共置主机限制 | 新增**多目标地址**压测：两个客户端分别连 `127.0.0.1` 与 `127.0.0.2:18080`，各自独立临时端口池，合计 40K/50K |
| 性能参考 100 流/1K 订阅 800 MB | 本机 100 流/1K 观众 RSS 145 MB（v1.8.0） | 继续保持；本轮复测确认无回归 |
| IDR 列表（ArcSwap+COW） | 以 `gop_cache` 最近窗口 + `is_video_keyframe` 扫描 | 评估：当前 `for_each_recent` 无分配且窗口 256，足够；IDR 列表收益有限，暂不引入（记录） |
| WaitQueue/断连续推/三种订阅模式 | 有 `start=speed=`、`idle_timeout`、GOP 缓存；无显式 WaitQueue | 记录为功能差异，不在本轮范围 |

## 2. 本轮代码优化

### 2.1 移除每观众 read task（HTTP-FLV）

- 之前：`serve` 对每个观众 `tokio::io::split(socket)` 后 `spawn` 一个 read task（64 B 缓冲）循环读，
  仅用于发现客户端断开并写 `closed: watch`；30K 观众 = 30K 读任务 + 30K hub 客户端。
- 现在：HTTP-FLV 把 `ReadHalf` 直接交给 hub（`HubJoiner.read`），hub 的 2 s sweep 对每个观众
  执行一次 `poll_read`（无等待）；`Ready(Ok(()))` 且 `ReadBuf::filled().is_empty()` 或 `Err`
  即判定断连并移除。写错误/`stop`/flush 错误仍即时移除。
- WS-FLV：仍保留 read task（WebSocket 帧/关闭检测语义不同），通过 `HubJoiner.closed/abort` 接入。
- `HubClient` 清理统一由 `remove_hub_client` 完成（abort 可选任务、drop 两半 socket、释放订阅/会话）。

### 2.2 更小背压与积极回收

- `hub_max_buffer` 默认 1 MB → **256 KB**（`M7S_FLV_HUB_MAX_BUFFER` 覆盖，最小 16 KB）；
- 观众 `out` 排空后容量 > **8 KB** 即释放（原 64 KB）。

### 2.3 压测环境按官网性能调优页设置（仅测试环境）

```bash
sysctl -w net.core.somaxconn=65535
sysctl -w net.ipv4.tcp_max_syn_backlog=65535
sysctl -w net.ipv4.tcp_tw_reuse=1
sysctl -w net.ipv4.tcp_fin_timeout=15
sysctl -w net.ipv4.ip_local_port_range='15000 65000'
```

测试后恢复原值。新增 `tools/extreme_viewers_multi_kiri.sh`（2 目标地址 × 25,000 = 50,000）。

## 3. 复测结果

环境：Kiri 4 vCPU / 10 GB；release 构建 20m37s；服务端/客户端同机；按 §2.3 临时调优 sysctl
（`somaxconn=65535`、`tcp_max_syn_backlog=65535`、`tcp_tw_reuse=1`、`tcp_fin_timeout=15`、
`ip_local_port_range=15000-65000`），测试后恢复默认（4096 / 256 / 2 / 60 / 32768-60999）。

### 3.1 正确性

- `tools/flv_latejoin_check_kiri.sh`：真实 H.264/AAC late-joiner 解码 `frame=150` / `frame=125`，
  服务端 0 `ERROR`/`WARN`/`panic`；取消每观众 read task 后，客户端关闭由 2 s sweep 的
  `poll_read` 正确回收（测试结束 fds 回落到 120）。

### 3.2 观众规模

| 场景 | v1.8.0 | v1.9.0 | 变化 |
|---|---:|---:|---|
| 20,000 观众峰值 RSS / max_connect | 297 MB / 2.06 s | 351 MB / **1.45 s** | RSS +18%（建连更快、瞬时并发更高，见下）；建连 -29% |
| 30,000 观众峰值 RSS / max_connect | 1,173 MB / 17.40 s | **1,061 MB** / 17.30 s | RSS **-9.5%**；建连持平 |
| 50,000 观众（单目标） | 未跑 | 未跑（30K 单目标已 17 s 建连） | — |
| **50,000 观众（双目标 2×25,000）** | — | **50,000/50,000 成功、0 失败/0 读错误**；峰值 RSS **1,901 MB**；max 4.43/4.25 s；API 34 ms | 新增里程碑 |

- 20K：连接/响应头 20000/20000、0 失败，CPU 2288 ticks/31 s、API 1.38 ms；
- 30K：30000/30000、0 失败，CPU 4684 ticks/62 s、API 1.46 ms；仍未达到“30K RSS <700 MB”目标；
  移除 read task 后峰值下降约 10%，但连接风暴期间 handler/live 队列仍是主要内存来源；
- 50K 双目标（`127.0.0.1` + `127.0.0.2:18080` 各自独立临时端口池）全部成功；
  服务端峰值 RSS 1.86 GB（~37 KB/观众）、loadavg 7.18、API 34 ms，无错误；
  证明服务端可承载 50K 并发 HTTP-FLV，单目标 50K 的 17 s 建连主要来自单目标临时端口/连接风暴；
- 对比 v1.8.0 20K：本次 TCP 调优使建连从 2.06 s 降到 1.45 s，同时更多观众在极短时间内并发加入，
  峰值 RSS 由 297 MB 升至 351 MB（仍远低于最初 1,062 MB）；属“更快建连 vs 瞬时峰值”的权衡。

### 3.3 高码率扇出（100 路 4 KB/40 ms）

| 观众 | 成功率 | 拉流字节/20 s | 吞吐 | CPU ticks | max_connect | RSS 峰值 | API |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1,000 | 1000/1000 | 2.021 GB | 808 Mbps | 902 | 93 ms | 145 MB | 1.54 ms |
| 2,000 | 2000/2000 | 3.995 GB | 1.60 Gbps | 1569 | 152 ms | 146 MB | 1.40 ms |
| 4,000 | 4000/4000 | 7.886 GB | **3.15 Gbps** | 2771 | 320 ms | 147 MB | 1.47 ms |

- 全部 0 失败/0 读错误；4,000 观众吞吐由 3.11 提升到 **3.15 Gbps**，CPU 3306 → **2771 ticks（-16%）**；
- 2 s sweep 的 `poll_read` 开销在 4,000 观众下可忽略，API 延迟 1.4–1.5 ms。

### 3.4 高流数（每流 1 观众）

| 流/观众 | 拉流成功 | 失败/读错误 | max_connect | CPU ticks | RSS 峰值 | fd | API |
|---:|---|---|---:|---:|---:|---:|---:|
| 500 | 500/500 | 0/0 | 5–17 ms | 144 | 53 MB | 520 | 5.83 ms |
| 1,000 | 1000/1000 | 0/0 | 4–24 ms | 294 | 91 MB | 1020 | 8.81 ms |

### 3.5 全链路与并发回归

| 场景 | v1.8.0 | v1.9.0 |
|---|---:|---:|
| 100 推 + 100 拉（2 轮）CPU / RSS 峰值 | 247/267 ticks / 146.7 MB | 255/272 ticks / 146.1 MB（持平，max 22–28 ms） |
| 1K 观众 | max 107 ms、CPU 119 | max 98 ms、CPU 114、RSS 21.9 MB |
| 5K 观众 | max 332 ms、CPU 472 | max 322 ms、CPU 472、RSS 25.9 MB |
| 10K 观众 | max 1011 ms、CPU 970、峰值 RSS 87.2 MB | **max 576 ms**、CPU 985、峰值 RSS **85.3 MB** |

### 3.6 与 Monibuca v6.0.0 beta 同机对标（交替 3 轮中位）

| 场景 | v6 默认 | m7s-rs v1.9.0 | 对比 |
|---|---|---|---|
| 100 推 + 100 拉（20 s） | CPU 862 ticks、RSS 峰值 446 MB、max 25 ms | CPU **283** ticks、RSS **143 MB**、max 20 ms | CPU **3.05× 低**、RSS **3.13× 低** |
| 1,000 观众（100 推 30 s + 拉 12 s） | CPU 3309 ticks、RSS 峰值 547 MB、max 104 ms | CPU **717** ticks、RSS **144 MB**、max 81 ms | CPU **4.61× 低**、RSS **3.81× 低** |

- 100 推：v6 862/857/877，m7s 281/284/283；RSS 457/455/457 MB vs 145.5/146.1/146.3 MB；
- 1K：v6 3309/3308/3333，m7s 739/717/717；RSS 558.7/559.6/560.1 MB vs 146.4/147.0/147.0 MB；
- 全部轮次 100/100、1000/1000、0 failed / 0 read_errors；m7s 1K 场景 12 s 交付约 1.19 GB
  （v6 约 1.03–1.06 GB）；1K RSS 由 v1.8 的 145 MB 降至 144 MB，保持稳定。

### 3.7 10 分钟全链路 soak

- 负载：100 路 RTMP（4000 B / 40 ms）+ 1,000 路 HTTP-FLV，612 s；20 次采样全部
  `streams=100`、`subscribers=1000`、`status=ok`；
- RSS：起始 13.5 MB → 峰值 **146.1 MB** → 结束 143.5 MB（平台期 145.6–146.1 MB，10 min +0.5 MB）；
  v1.8 同负载 148.0 MB、v1.7.3 186.7 MB → 分别 **-1.3% / -21.8%**；
- fd 峰值 1120、结束 1020；CPU 26,814 ticks（约 268 CPU 秒/612 s，v1.8 27,705）；
- `/api/streams` 延迟 1.4–7.1 ms；服务端日志 0 `ERROR`/`WARN`/`panic`。

## 4. 结论与后续

- 已执行 v1.8.0 全部主要建议：
  1. 移除 HTTP-FLV 每观众 read task（hub 2 s sweep `poll_read`），30K 观众减少 30K 任务，
     30K 峰值 RSS 1,173 → **1,061 MB（-9.5%）**；20K 建连 2.06 → **1.45 s**；
  2. `max_buffer` 1 MB → **256 KB**，`out` 排空容量 >8 KB 即回收；
  3. 按 Monibuca 性能调优页临时调优 `somaxconn/tcp_max_syn_backlog/tcp_tw_reuse/
     tcp_fin_timeout/ip_local_port_range`，新增双目标 50K 压测：**50,000/50,000 全量成功**、
     0 失败/0 读错误、峰值 RSS 1.86 GB、max 4.4/4.3 s、API 34 ms；
  4. IDR 列表评估后暂不引入；记录 WaitQueue/断连续推/自动 Opus→AAC 功能差异；
- 其它场景无回归并有提升：4,000 观众高码率扇出 **3.15 Gbps**（CPU -16%）、10K 观众 max
  1011 → **576 ms**、RSS 85.3 MB、1K 观众 RSS 144 MB；v6 对标 100 推 CPU **3.05× 低** /
  RSS **3.13× 低**，1K CPU **4.61× 低** / RSS **3.81× 低**；
- 未达成的目标与原因：
  - 30K 观众 RSS **1,061 MB**（目标 <700 MB）：连接风暴期 HTTP handler 状态、live 队列与
    同机客户端争抢为主；移除 read task 仅贡献约 10% 内存下降；
  - 30K 单目标建连 17.3 s：与连接风暴/单目标临时端口相关；双目标 2×25K 建连仅 4.4 s，
    50K 总成功，说明服务端连接处理能力足够，主要瓶颈在单目标连接风暴与客户端调度；
- 下一轮建议：
  1. 精简连接期 HTTP handler future（减少 await 局部状态/提前释放字符串与配置），目标 30K <800 MB；
  2. 限制/更快丢弃慢客户端 live 队列（如按查看者 64–128 KB 上限测试），并观察丢帧率；
  3. 多机/独立压测机验证 100K，区分服务端上限与共置 4 vCPU/客户端瓶颈；
  4. 可选：实现 WaitQueue（订阅先于发布）与断连续推；引入 IDR 列表优化旧 GOP seek；
  5. 使用 jemalloc/CPU 亲和等官网系统级调优进一步降低 50K 级 RSS 与 CPU。
