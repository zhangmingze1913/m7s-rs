# m7s-rs v1.8.0 Release Notes

发布日期：2026-12-16。

本轮重读 Monibuca 官网 RingBuffer/Dispatcher 设计，借鉴其“帧只序列化一次、订阅者共享引用/COW”
的零拷贝原则，针对 v1.7.4 极限测试暴露的 late-joiner 内存热点做了两项优化，并重新执行全部场景压测。

## 借鉴的 Monibuca 核心设计

- **RingBuffer**：SPMC + Arc 零拷贝 + 序列号/IDR 校验；m7s-rs 的 `ring.rs` 已采用 ArcSwapOption
  槽位与原子 seq，本轮新增无分配扫描 `for_each_recent`；
- **Dispatcher**：每流读一次 O(1)、Arc 共享、bounded queue、COW 订阅者列表、watch 合并通知；
  m7s-rs 的 HTTP-FLV hub 已是“每流单读 + 批量写各观众”，本轮把其 config/keyframe backlog
  改为共享 `Arc<Vec<u8>>` 快照，消除每位观众的字节副本；
- 详见 `docs/OPTIMIZATION_1_8_0_2026-12-16.md`（含设计对照与差距评估）。

## 代码优化

### 1. late-joiner backlog 共享快照（Arc 零拷贝）

- `HubClient` 新增 `pending: Vec<PendingChunk { data: Arc<Vec<u8>>, off }>`；
- config/keyframe backlog 仅在出现 `Pending` 加入时惰性创建共享快照（同一 tag 批次内所有观众共享）；
- `write_some` 直接写 socket；未写完只保存 `Arc` 引用 + 偏移，不再逐观众复制 backlog 字节；
- config → keyframe backlog → live 字节顺序严格保持；live batch 在 backlog 未排空时排入 `out`；
  慢观众仍受 1 MB `max_buffer` 约束；`out` 排空且容量 >64 KB 释放。

### 2. 加入路径无分配 GOP 扫描

- `RingBuffer::for_each_recent(limit, f)`：无 Vec 分配、无 Arc 克隆遍历最近帧；
- `Stream::cached_video_flags()`：替代 `cache_snapshot_all()`（原每观众克隆 256 个 Arc）；
- `http_flv::serve` 改用新方法，行为等价。

## 各场景复测（Kiri 4 vCPU，客户端同机）

### 观众规模（100 路低码率流 + HTTP-FLV）

| 观众 | v1.7.4 | v1.8.0 | 变化 |
|---:|---|---|---|
| 20,000 | 峰值 RSS 663 MB / max_connect 11.8 s | **297 MB / 2.06 s**（20000/20000，0 错误） | **RSS -55.2%，建连 -82.5%** |
| 30,000 | 1,276 MB / 16.7 s | **1,173 MB / 17.4 s**（30000/30000，0 错误） | RSS -8.1%，建连持平 |
| 50,000 | 共置主机饱和（25,919 建连） | 未重跑（同机边界结论不变） | — |

- 20,000 相对最初版本（1,062 MB / 14.6 s）：RSS **-72.0%**、建连 **-85.9%**；
- 30,000 仍受同机客户端连接风暴/每观众任务开销影响（~39 KB/观众），列为下一轮优化项。

### 高码率扇出（100 路 4 KB/40 ms）

| 观众 | 吞吐 | CPU ticks | max_connect | RSS 峰值 | 结果 |
|---:|---:|---:|---:|---:|---|
| 1,000 | 801 Mbps | 1069 | 124 ms | 145 MB | 0 错误 |
| 2,000 | 1.58 Gbps | 1771 | 208 ms | 146 MB | 0 错误 |
| 4,000 | **3.11 Gbps** | 3306 | 434 ms | 147 MB | 0 错误 |

### 高流数（每流 1 观众）

| 流/观众 | 拉流成功 | CPU ticks | RSS 峰值 | API |
|---:|---|---:|---:|---:|
| 500 | 500/500 | 190 | 53 MB | 5.2 ms |
| 1,000 | 1000/1000 | 292 | 90 MB | 9.0 ms |

### 全链路/并发回归

- 100 推 + 100 拉 2 轮：CPU 247/267 ticks（v1.7.3 329/333，-19%/-20%）、RSS 146 MB、0 失败；
- 1K/5K/10K：全成功、0 失败/0 读错误；10K 峰值 RSS **87.2 MB**（v1.7.3 123.9 MB，-29.7%）、
  CPU 970 ticks（-16%）、max_connect 1011 ms；
- 真实 H.264/AAC late-joiner 解码：`frame=153` / `frame=125`，0 服务端错误（`tools/flv_latejoin_check_kiri.sh`）。

### 与 Monibuca v6.0.0 beta 同机对标（交替 3 轮中位）

| 场景 | v6 默认 | m7s-rs v1.8.0 | 对比 |
|---|---|---|---|
| 100 推 + 100 拉 | CPU 864 ticks、RSS 445 MB | CPU **321** ticks、RSS **143 MB** | CPU 2.7× 低、RSS 3.1× 低 |
| 1,000 观众 | CPU 3750 ticks、RSS 545 MB | CPU **801** ticks、RSS **145 MB** | CPU 4.7× 低、RSS 3.8× 低 |

- 1K 场景 m7s RSS 由 179 MB 降至 148 MB（-17%）；全部轮次 0 失败/0 读错误。

### 10 分钟全链路 soak

- 100 路 RTMP（4000 B / 40 ms）+ 1,000 路 HTTP-FLV，持续 612 s；20 次采样全程
  `streams=100`、`subscribers=1000`、`status=ok`；
- RSS 起始 14.3 MB → 峰值 **148.0 MB** → 结束 145.2 MB（平台期 147.5–148.0 MB，10 min +0.5 MB）；
- 对比 v1.7.3 同负载 15 min soak（峰值 186.7 MB）：**RSS -20.7%**；
- fd 峰值 1120、结束 1020；CPU 27,705 ticks/612 s；`/api/streams` 1.3–4.8 ms；无 `ERROR`/`WARN`/`panic`。

## 验证与文档

- 全量测试 **373 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.8.0` → READY；
- 新增 `tools/flv_latejoin_check_kiri.sh`、`docs/OPTIMIZATION_1_8_0_2026-12-16.md`、`docs/DELIVERY_1_8_0.md`；
- 各极限/全链路/对标服务端日志 0 `ERROR`/`WARN`/`panic`。

## 已知限制

- 30K 观众峰值 RSS 仍约 1.17 GB（~39 KB/观众），50K 共置主机饱和；进一步方向：合并每观众
  读任务、共享/限制慢客户端 live 队列、多机 50K/100K；
- 其余同 v1.7.4：`tcpdump` 唯一 501；无 JT1078/官方 Admin/三级上报/ZEGO 适配；
  v6 代理元数据为运行时注册表；配置 TOML+Env+reload；GB28181/ONVIF 未真机联调。
