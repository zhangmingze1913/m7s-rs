# m7s-rs v1.29.0 交付说明（全场景复测与阈值更新）

日期：2026-12-19  
版本：`1.29.0` · tag / Release：`v1.29.0`  
上一版：[DELIVERY_1_28_0.md](DELIVERY_1_28_0.md)；详细报告：[THRESHOLD_1_29_0_2026-12-19.md](THRESHOLD_1_29_0_2026-12-19.md)、
[RELEASE_NOTES_1_29_0.md](RELEASE_NOTES_1_29_0.md)

## 1. 本轮（仅基准/文档，无数据面代码改动）

- 环境：Kiri WSL2 **4 vCPU / 10.9 GB RAM**（v1.22 报告 3.9 GB），Alpine 3.24，rust 1.96.1，**默认分配器**，
  **v1.28.0 默认二进制**（`cargo build --release -p m7s-rs --bin m7s-rs`）；
- 压测机调优：`somaxconn=65535, tcp_max_syn_backlog=65535, tcp_tw_reuse=1, ip_local_port_range='15000 65000'`
  （60K 宽端口实验改为 `1024 65535`）；每场景前 pkill/等待；测试后恢复 `4096/256/2/32768-60999`；
- 脚本：`tools/extreme_viewers_kiri.sh`、`extreme_streams_kiri.sh`、`extreme_fanout_kiri.sh`（examples 二进制沿用既有构建）。

## 2. 结果

| 场景 | 结果 | 峰值 RSS | max connect | CPU | API |
|---|---|---|---|---|---|
| 30K 观众 | 30000/30000，0 错误 | 433.7 MB | 12.68 s | 4,270 | 2.79 ms |
| 50K 观众 | **50000/50000**，0 错误 | 640.5 MB | 49.02 s | 5,598 | 1.85 ms |
| 60K（默认端口 15000-65000） | 53,886/60,000（failed 6,114；120s 仍 53,205） | 642.3/625.7 MB | 84.66 s | 6,089/7,158 | — |
| 60K（**端口 1024-65535**，90s） | **60000/60000**，0 错误，bytes 536,295,360 | 580.9 MB | 71.89 s | 5,919 | 2.75 ms |
| 8K 流 + 8K 观众 | 80 组全 100/100，0 错误 | 672 MB | —（fd 8,020） | 2,252 | 0.638 s |
| 24K 高码率扇出 | 24000/24000，0 错误，20.69 GB | 689.8 MB | 3.44 s | 4,938 | 3.51 ms |

- 全部 `server_log_errors=0`、`read_errors=0`（60K 默认端口失败的 6,114 为客户端连接失败，服务端 0 错误）；
- **60K 默认端口失败根因**：单客户端本地临时端口范围不足（15000–65000≈5 万端口），窗口90→120s 不改善；
  放宽到 `1024-65535` 后全量通过，验证服务端无瓶颈；
- 与 v1.22（3.9GB）：30K 421.5→433.7 MB；50K 350→640.5 MB（环境/窗口变化，仍全量）；60K 26,222→53,886→**60,000**；
- 评估：保持现有数据面算法与默认分配器；50K 安全、60K 需压测客户端端口/窗口配置、100K 需多机/多源 IP；
  高码率 ≤12–16K 单机；8K 流 API 用 `/api/summary`/`?brief=1`。

## 3. 验证与发布

- Rust **392 passed**、Node 55 assertions、fmt/clippy、`release_check -Version 1.29.0` READY；
- 文档：THRESHOLD_1_29_0_2026-12-19.md、RELEASE_NOTES_1_29_0.md、本文件；README（当前版本/阈值/已知限制）、
  CHANGELOG、docs/README 更新；
- commit/tag `v1.29.0`、main 推送、GitHub Release `v1.29.0`；测试后清理 Kiri 日志/临时文件与仓库 data/temp。
