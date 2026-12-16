# Monibuca 核心设计借鉴与 v1.8.0 优化评估（2026-12-16）

## 1. 再次阅读的官网页面与提炼

本轮重点重读：

- 简介/快速上手/性能调优/流管理（`/guides/introduction/`、`/guides/quickstart/`、`/advanced/performance/`）；
- 系统架构（`/concepts/architecture/`）；
- RingBuffer（`/concepts/ringbuffer/`）；
- Dispatcher 分发架构（`/concepts/dispatcher/`）。

### 1.1 RingBuffer 设计要点

| Monibuca v6 设计 | 说明 | m7s-rs 对应/差距 |
|---|---|---|
| SPMC + 固定容量 + 写永不阻塞 | 单写者 `fetch_add` 推进位置，ArcSwap 存帧，旧帧自然覆盖 | `src/ring.rs`：ArcSwapOption 槽位 + 原子 seq，`push` 无锁；一致 |
| Arc 零拷贝共享 | 所有读者共享同一 `Arc<AVFrame>` | `SharedTag = Arc<FlvTag>`；一致 |
| 版本号/序列号校验 | 读侧检测覆写并 seek 到最新 IDR | `slot.seq` 校验 + `snapshot`/`RingReader`；一致 |
| IDR 列表（ArcSwap+COW） | 最多 16 个 IDR 节点，seek 无锁 | 用 `gop_cache` 快照 + `is_video_keyframe()` 扫描；无独立 IDR 列表 |
| 默认容量 Video 1024 / Audio 64 | 约 34 s / 1.3 s | 单 ring 默认 `gop_cache=256` tags（按帧率约 10 s@25fps）；可配置 |
| 读写约 50–100 ns 无锁 | 原子操作 + ArcSwap | 同量级；`for_each_recent` 新增无分配扫描（见 §2.2） |

### 1.2 Dispatcher 设计要点

| Monibuca v6 设计 | 说明 | m7s-rs 对应/差距 |
|---|---|---|
| O(1) 读 + O(N) 广播 | 每流 Dispatcher 读一次，`Arc` 克隆 `try_send` 到各订阅者 bounded queue | `dispatcher.rs`：tokio broadcast ring + `DispatchReader`；每流一个 HTTP-FLV hub 单读，再批量写各观众 |
| 订阅者队列容量 150，满则丢帧 | 慢订阅者不阻塞其它人 | HTTP-FLV hub 每观众 `out` 上限 1 MB（`M7S_FLV_HUB_MAX_BUFFER`），超限断开；等价背压 |
| 订阅者列表 ArcSwap+COW | 增删订阅无锁广播 | 使用 tokio broadcast 的订阅者计数；HTTP-FLV hub 用 `Vec<HubClient>` + 2 s sweep |
| `watch` 合并通知 | 多次写入只唤醒一次 | 每流 `broadcast` + `try_next` 批量 drain；hub 批处理 |
| DispatcherPool：`0`=Per-Stream、`N`=Pool | 官网文档语义 | m7s-rs v1.7.0 起 `0`=auto（按 CPU 核数），`N`=Pool；与 v6 二进制日志一致，但与 concepts 页面文字不同（已在文档注明） |
| 一致性哈希分片 | 同流同 worker | `DispatcherPool::worker_for` DefaultHasher；每流预计算 `worker_idx` |

### 1.3 可借鉴到本轮优化的原则

1. **零拷贝/共享引用**：RingBuffer/Dispatcher 的核心是“帧只序列化/拷贝一次，订阅者共享引用”。
   v1.7.4 极端测试显示 HTTP-FLV hub 的 **late-joiner backlog（config + keyframe）仍按观众复制**，
   30,000 观众连接期峰值 RSS 达 1.22 GB（约 42 KB/观众），违背该原则；
2. **避免热路径临时分配**：每观众加入时 `cache_snapshot_all()` 克隆 256 个 `Arc` + Vec，
   属于只为判断 “has_video/has_keyframe” 的浪费；RingBuffer 可提供无分配扫描；
3. **背压与顺序**：Dispatcher 满队列丢帧、慢订阅者隔离；共享 backlog 仍须保证
   `config → keyframe backlog → live bytes` 的字节顺序，超限慢观众由 `max_buffer` 断开。

## 2. 基于 v1.7.4 测试结果的优化方案

### 2.1 优化 A：late-joiner backlog 共享快照（Arc 零拷贝）

**问题数据（v1.7.4 实测）**：

- 20K 观众：峰值 RSS 663 MB（优化前 1.06 GB）；
- 30K 观众：峰值 RSS **1,276 MB**（约 42 KB/观众），`max_connect` 16.7 s；
- 50K 请求：共置主机饱和，RSS 峰值 1.70 GB。

**根因**：低码率 100 流下 `key_batch`（GOP 约 50 KB）+ `config_batch` 在观众加入时若 socket
`Pending`，每个观众把未写尾部 `extend_from_slice` 到自己的 `out`。30K 观众同时加入时，
大量 50 KB 副本 → 约 1.2 GB 峰值。

**方案**：

- 保持 `config_batch`/`key_batch` 正常构建；为每个 batch 维护一个惰性共享快照
  `Option<Arc<Vec<u8>>>`（仅在出现 Pending join 时创建，batch 变化即失效）；
- `HubClient` 新增 `pending: Vec<PendingChunk { data: Arc<Vec<u8>>, off }>`；
- 加入时直接写 config/key：若 Pending，只保存 `Arc` 引用 + 偏移（每观众几十字节），
  不再复制 backlog 字节；config 未写完时 key 快照排在其后；
- 事件循环每轮先推进 `pending` 快照；若仍未写完，把 live batch 追加到该观众 `out` 排队
  （顺序仍为 config → keyframe → live）；待 `pending` 排空后按原逻辑写 `out`/live batch；
- `out` 排空且容量 >64 KB 时释放；背压上限与慢观众断开策略不变。

**预期**：30K 观众峰值 RSS 从 ~1.22 GB 显著下降（共享 backlog 后每观众仅 Arc 引用与少量
live 队列），连接时间与吞吐不退化；FLV 字节顺序与内容不变。

### 2.2 优化 B：加入路径无分配 GOP 扫描

- `RingBuffer::for_each_recent(limit, f)`：按 `snapshot` 相同的切片/seq 校验逻辑遍历最近帧，
  不分配 Vec、不克隆 `Arc`；
- `Stream::cached_video_flags()`：读 configs 标志 + `for_each_recent` 判断
  `has_video/has_keyframe`，替代 `cache_snapshot_all()`（每观众 256 个 Arc 克隆 + Vec 分配）；
- `http_flv::serve` 改用 `cached_video_flags()`，行为等价（判断逻辑与 ring 窗口一致）。

### 2.3 未采纳/后续项

- 合并每观众读任务（当前每观众 1 个 64 B read task 用于断连检测）：影响关闭检测语义，
  本轮不做；可作为下一轮（用 `try_read`/共享 poll 或 epoll 事件复用）；
- 独立 IDR 列表（Monibuca 模式）：当前 `gop_cache` 扫描已足够；IDR 列表可优化 seek 到
  旧 GOP 的性能，但每个流额外维护成本，暂不引入；
- 多机 50K/100K 压测：需独立压测机；本轮仍在共置 4 vCPU 上对比优化前后。

## 3. 实现摘要

- `src/http_flv.rs`：
  - `write_some`（非阻塞写 + 已写字节数）；
  - `PendingChunk` / `HubClient.pending` 共享快照队列；
  - 加入与事件循环的 config/key/live 顺序保证；
  - `cached_video_flags()` 替代 `cache_snapshot_all()`；
- `src/ring.rs`：`for_each_recent`；
- `src/stream.rs`：`cached_video_flags()`；
- 新增/复用测试：`cargo test --lib` 106 项（ring/http_flv 全过）、全量 373 项、极限/全链路脚本复测。

## 4. 复测结果

环境：Kiri 4 vCPU / 10 GB；Kiri release 构建（20m22s）；每次测试前清理进程与日志；
观众极限测试将 `ip_local_port_range` 临时设为 `15000-65000`（测试后恢复 `32768 60999`）；
服务端与压测客户端同机。

### 4.1 正确性：HTTP-FLV late-joiner 解码（`tools/flv_latejoin_check_kiri.sh`）

- 真实 H.264 320×240@25 + AAC 推流；推流 6 s 后开始拉流（触发缓存 config/keyframe backlog）；
- 解码 #1：`frame=153`、`exit=0`（stderr 5 行，为既有 non-monotonic DTS 提示）；
- 解码 #2：`frame=125`（5 s，约 25 fps）、`stderr_lines=0`；
- 服务端日志 0 `ERROR`/`WARN`/`panic`；共享 backlog 的字节顺序与内容正确。

### 4.2 观众规模（100 路低码率流，单独运行）

| 观众 | 建连/响应头 | 失败/读错误 | max_connect | CPU ticks | 峰值 RSS | 与 v1.7.4 对比 |
|---:|---|---|---:|---:|---:|---|
| 20,000 | 20000/20000 | 0/0 | **2.06 s** | 2503（31 s） | **297 MB** | RSS **-55.2%**（663→297 MB）；建连 **-82.5%**（11.8→2.1 s） |
| 30,000 | 30000/30000 | 0/0 | 17.40 s | 4828（62 s） | **1,173 MB** | RSS -8.1%（1,276→1,173 MB）；建连持平（16.7→17.4 s） |

- 20,000 对比最初版本（v1.7.4 优化前 1,062 MB / 14.6 s）：RSS **-72.0%**、建连 **-85.9%**；
- 30,000 在 20K 测试后立即运行会受 TIME_WAIT 端口竞争影响（峰值 1,405 MB / 建连 17.2 s）；
  表中的 1,173 MB 为等待 TIME_WAIT 回收后的干净结果；
- 30,000 仍受同机客户端连接风暴与每观众任务开销影响：30K 峰值 RSS 约 39 KB/观众，
  相比 20K 的约 15 KB/观众更高（连接期更长、慢客户端 live 队列累积），为下一轮优化重点。

### 4.3 高码率扇出（100 路 4 KB/40 ms 推流）

| 观众 | 成功率 | 拉流字节/20 s | 吞吐 | CPU ticks | max_connect | RSS 峰值 | API |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1,000 | 1000/1000 | 2.002 GB | 801 Mbps | 1069 | 124 ms | 145 MB | 1.35 ms |
| 2,000 | 2000/2000 | 3.938 GB | 1.58 Gbps | 1771 | 208 ms | 146 MB | 2.17 ms |
| 4,000 | 4000/4000 | 7.771 GB | **3.11 Gbps** | 3306 | 434 ms | 147 MB | 1.50 ms |

- 全部 0 失败/0 读错误；与 v1.7.4 的 3.12 Gbps 持平（±0.5%），RSS 持平（146–147 MB）；
- 说明共享 backlog/无分配扫描未引入扇出性能回归。

### 4.4 高流数（每流 1 观众）

| 流/观众 | 拉流成功 | 失败/读错误 | max_connect | CPU ticks | RSS 峰值 | fd | API |
|---:|---|---|---:|---:|---:|---:|---:|
| 500 | 500/500 | 0/0 | 11–26 ms | 190 | 53 MB | 520 | 5.20 ms |
| 1,000 | 1000/1000 | 0/0 | 10–27 ms | 292 | 90 MB | 1020 | 9.00 ms |

- 1,000 流 CPU 292 ticks（v1.7.4 366，-20%），RSS 90 MB（原 92 MB），0 错误；
- 千级流下 API 9.0 ms，正常。

### 4.5 全链路与并发回归（`tools/fullchain_kiri.sh`、`tools/concurrency_kiri.sh`）

| 场景 | v1.7.3 | v1.8.0 | 变化 |
|---|---:|---:|---|
| 100 推 + 100 拉（2 轮）CPU ticks | 329 / 333 | **247 / 267** | -19% / -20% |
| 100 推 + 100 拉 RSS 峰值 | 149.6 / 150.1 MB | 146.7 / 146.4 MB | 持平略降 |
| 10K 观众峰值 RSS | 123.9 MB | **87.2 MB** | **-29.7%** |
| 10K 观众 CPU ticks | 1158 | 970 | -16% |
| 1K/5K/10K 成功率 | 全成功 | 全成功（0 失败/0 读错误） | 一致 |

### 4.6 与 Monibuca v6.0.0 beta 同机对标（交替 3 轮中位）

| 场景 | v6 默认 | m7s-rs v1.8.0 | 对比 |
|---|---|---|---|
| 100 推 + 100 拉（20 s） | CPU 864 ticks、RSS 峰值 445 MB、100/100 | CPU **321** ticks、RSS **143 MB**、100/100 | CPU **2.7× 低**、RSS **3.1× 低** |
| 1,000 观众（100 推 30 s + 拉 12 s） | CPU 3750 ticks、RSS 峰值 545 MB、1000/1000 | CPU **801** ticks、RSS **145 MB**、1000/1000 | CPU **4.7× 低**、RSS **3.8× 低** |

- 1K 场景 m7s RSS 由 v1.7.3 的 179 MB 降至 148 MB（-17%）；交付约 1.19 GB/12 s（v6 约 0.84–0.99 GB）；
- 100 推场景 v6 CPU 本轮为 864（v1.7.3 轮为 987），m7s 为 321（上轮 272），存在宿主负载波动，
  但 3 轮中位仍保持 2.7× 以上 CPU 优势与 3× 以上内存优势。

### 4.7 10 分钟全链路 soak

- 负载：100 路 RTMP（4000 B / 40 ms）+ 1,000 路 HTTP-FLV；持续 612 s（10.2 min）；
- 20 次采样全部 `streams=100`、`subscribers=1000`、`status=ok`，推流 `100` 路存活；
- RSS：起始 14.3 MB → 峰值 **148.0 MB** → 结束 145.2 MB；平台期 147.5–148.0 MB（10 min 仅 +0.5 MB）；
- 对比 v1.7.3 15 min 同负载 soak：峰值 186.7 MB、结束 184.0 MB → **RSS -20.7%**；
- fd 峰值 1120、结束 1020；CPU 27,705 ticks（约 277 CPU 秒 / 612 s，与 v1.7.3 的 44.3 ticks/s 同量级）；
- `/api/streams` 延迟 1.3–4.8 ms；服务端日志 0 `ERROR`/`WARN`/`panic`。


## 5. 结论与后续

- 借鉴 Monibuca RingBuffer/Dispatcher 的零拷贝/COW 原则后，HTTP-FLV 加入路径不再复制
  config/keyframe backlog 字节，也不再为每个观众克隆 GOP 快照：
  - **20K 观众峰值 RSS 663 MB → 297 MB（-55.2%）**，建连 11.8 s → **2.06 s（-82.5%）**；
  - 相对最初版本（1,062 MB / 14.6 s）：RSS **-72.0%**、建连 **-85.9%**；
  - 10K 观众峰值 RSS 123.9 MB → **87.2 MB（-29.7%）**；1K 对标 RSS 175 MB → 145 MB（-17%）；
  - 10 min 同负载 soak RSS 186.7 MB → **148.0 MB（-20.7%）**；
  - 高码率扇出 3.11 Gbps、1,000 流 + 1,000 观众、100 推+100 拉全部 0 错误，性能无回归；
- 与 Monibuca v6.0.0 beta 默认配置同机 3 轮中位：100 推+100 拉 CPU 2.7× 低、RSS 3.1× 低；
  1K 观众 CPU 4.7× 低、RSS 3.8× 低；满足“性能持平”并保持明显优势；
- 剩余瓶颈：30K 观众连接风暴期峰值仍约 1.17 GB（~39 KB/观众），主要来自每观众 2 个 tokio
  任务、连接期 live 队列与同机客户端争抢；50K 请求仍超出共置 4 vCPU 主机能力；
- 下一轮建议：
  1. 合并/去除每观众读任务（用 `try_read`/共享 poll 或 epoll 事件复用），目标 30K RSS < 700 MB；
  2. 对慢客户端 live `out` 做更积极的容量回收/更小 `max_buffer`（如 256 KB）并压测；
  3. 多机/多客户端与独立压测机复测 50K–100K，区分服务端上限与客户端/主机瓶颈；
  4. 参考 Monibuca IDR 列表（ArcSwap+COW）优化 seek 到旧 GOP 的性能（当前 `gop_cache` 扫描已满足）。
