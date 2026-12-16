# m7s-rs v1.9.0 Release Notes

发布日期：2026-12-16。

本轮执行 v1.8.0 建议：移除 HTTP-FLV 每观众读任务、256 KB 背压与积极回收、按 Monibuca 性能调优页
设置系统级参数、双目标地址 50K 观众验证；并重读性能调优/流管理页面评估设计（记录 IDR 列表、
WaitQueue 等差异）。全场景复测后发布。

## 本轮代码优化

### 1. 移除 HTTP-FLV 每观众读任务

- `HubJoiner.read`：HTTP-FLV 把 `ReadHalf` 交给 hub，hub 在 2 s sweep 中对每个观众 `poll_read`
  检测 EOF/错误；`ReadBuf::filled().is_empty()` 判定关闭；
- 不再为每个 HTTP-FLV 观众 `spawn` read task（30K 观众减少 30K 个 tokio 任务与 watch 通道）；
- WS-FLV 保留轻量 read task（WebSocket 关闭语义不同）；
- 统一 `remove_hub_client` 清理 abort/两半 socket/订阅/会话。

### 2. 更小背压与更积极回收

- `hub_max_buffer` 默认 1 MB → **256 KB**（`M7S_FLV_HUB_MAX_BUFFER` 可覆盖，最小 16 KB）；
- 观众 `out` 排空后容量 >8 KB 即释放（原 64 KB），限制慢客户端累积。

### 3. 按 Monibuca 性能调优页做系统级测试调优

- 极限测试临时设置：`net.core.somaxconn=65535`、`net.ipv4.tcp_max_syn_backlog=65535`、
  `net.ipv4.tcp_tw_reuse=1`、`net.ipv4.tcp_fin_timeout=15`、`ip_local_port_range=15000-65000`；
  测试后恢复默认（4096 / 256 / 2 / 60 / 32768-60999）；
- 新增 `tools/extreme_viewers_multi_kiri.sh`：两个客户端分别连 `127.0.0.1` 与 `127.0.0.2:18080`，
  独立临时端口池，合计 50,000 观众。

### 4. 设计评估（记录，不引入）

- IDR 列表（ArcSwap+COW）：当前 `gop_cache` 窗口 + `for_each_recent` 无分配扫描已满足；
  IDR 列表收益有限，暂不引入；
- WaitQueue/三种订阅模式/断连续推/自动 Opus→AAC：官网流管理能力，m7s-rs 无显式 WaitQueue，
  记录为后续功能差异；
- 性能参考（官网 100 流/1K 订阅 ≈ 800 MB）：m7s-rs 1K 观众 RSS 144 MB，约 1/5.5。

## 全场景复测结果（Kiri 4 vCPU，客户端同机）

### 观众规模

| 场景 | v1.8.0 | v1.9.0 |
|---|---:|---:|
| 20,000 观众峰值 RSS / max_connect | 297 MB / 2.06 s | 351 MB / **1.45 s**（建连 -29%；瞬时并发更高） |
| 30,000 观众峰值 RSS / max_connect | 1,173 MB / 17.40 s | **1,061 MB** / 17.30 s（RSS -9.5%） |
| **50,000 观众（双目标 2×25,000）** | — | **50,000/50,000、0 失败/0 读错误**；峰值 RSS 1,901 MB；max 4.43/4.25 s；API 34 ms；loadavg 7.18 |

- “30K 观众 RSS <700 MB”目标未达成（1.06 GB）；移除读任务使 30K RSS 下降约 10%；
- 50K 双目标验证证明服务端可承载 50,000 并发 HTTP-FLV；单目标 30K 建连 17 s 主要受单目标
  临时端口/连接风暴影响。

### 高码率扇出（100 路 4 KB/40 ms）

| 观众 | 吞吐 | CPU ticks | max_connect | RSS 峰值 | 结果 |
|---:|---:|---:|---:|---:|---|
| 1,000 | 808 Mbps | 902 | 93 ms | 145 MB | 0 错误 |
| 2,000 | 1.60 Gbps | 1569 | 152 ms | 146 MB | 0 错误 |
| 4,000 | **3.15 Gbps**（v1.8 3.11） | 2771（-16%） | 320 ms | 147 MB | 0 错误 |

### 高流数

| 流/观众 | 拉流成功 | CPU ticks | RSS 峰值 | fd | API |
|---:|---|---:|---:|---:|---:|
| 500 | 500/500 | 144 | 53 MB | 520 | 5.83 ms |
| 1,000 | 1000/1000 | 294 | 91 MB | 1020 | 8.81 ms |

### 全链路/并发

- 100 推 + 100 拉 2 轮：CPU 255/272 ticks、RSS 146 MB、max 22–28 ms、0 失败；
- 1K：max 98 ms、CPU 114；5K：max 322 ms、CPU 472；10K：**max 576 ms**、CPU 985、峰值 RSS **85.3 MB**
  （v1.8：1011 ms / 970 ticks / 87.2 MB）；
- 真实 H.264/AAC late-joiner 解码：`frame=150` / `frame=125`，0 服务端错误。

### 与 Monibuca v6.0.0 beta 同机对标（交替 3 轮中位）

| 场景 | v6 默认 | m7s-rs v1.9.0 | 对比 |
|---|---|---|---|
| 100 推 + 100 拉 | CPU 862 ticks、RSS 446 MB | CPU **283** ticks、RSS **143 MB** | CPU 3.05× 低、RSS 3.13× 低 |
| 1,000 观众 | CPU 3309 ticks、RSS 547 MB | CPU **717** ticks、RSS **144 MB** | CPU 4.61× 低、RSS 3.81× 低 |

### 10 分钟全链路 soak

- 100 路 RTMP（4 KB/40 ms）+ 1,000 路 HTTP-FLV，612 s；20 次采样全程 `streams=100`、
  `subscribers=1000`、`status=ok`；
- RSS 峰值 **146.1 MB**、结束 143.5 MB（v1.8 148.0 MB、v1.7.3 186.7 MB → -1.3% / -21.8%）；
- fd 峰值 1120、结束 1020；CPU 26,814 ticks；`/api/streams` 1.4–7.1 ms；0 `ERROR`/`WARN`/`panic`。

## 验证与文档

- 全量测试 **373 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.9.0` → READY；
- 新增 `tools/extreme_viewers_multi_kiri.sh`、`docs/OPTIMIZATION_1_9_0_2026-12-16.md`、`docs/DELIVERY_1_9_0.md`；
- 各场景服务端日志 0 `ERROR`/`WARN`/`panic`；sysctl 测试后恢复。

## 已知限制

- 30K 观众峰值 RSS 1.06 GB、建连 17.3 s，尚未达 700 MB 目标；主要来自连接期 handler 状态与
  live 队列，后续可考虑合并/精简 handler future、限制慢客户端队列、批量 accept；
- 50K 为双目标同机验证（峰值 RSS 1.86 GB、loadavg 7.18）；未做多机服务端极限；
- 官网流管理的 WaitQueue/断连续推/自动 Opus→AAC 未实现；IDR 列表暂未引入；
- 其余同 v1.8：`tcpdump` 唯一 501；无 JT1078/官方 Admin/三级上报/ZEGO 适配；
  v6 代理元数据为运行时注册表；配置 TOML+Env+reload；GB28181/ONVIF 未真机联调。
