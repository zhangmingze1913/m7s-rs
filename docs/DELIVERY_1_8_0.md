# m7s-rs v1.8.0 交付说明（借鉴 Monibuca 核心设计的零拷贝优化版）

日期：2026-12-16  
版本：`1.8.0`  
Tag / Release：`v1.8.0`  
基线：[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)（完整功能/部署/升级/限制）、
补丁：[DELIVERY_1_7_1.md](DELIVERY_1_7_1.md)、[DELIVERY_1_7_2.md](DELIVERY_1_7_2.md)、
全链路/极限：[DELIVERY_1_7_3.md](DELIVERY_1_7_3.md)、[DELIVERY_1_7_4.md](DELIVERY_1_7_4.md)

## 1. 本轮工作

| 项 | 内容 |
|---|---|
| 官网重读 | 简介/快速上手/性能调优/RingBuffer/Dispatcher/系统架构 |
| 设计借鉴 | RingBuffer SPMC Arc 零拷贝 + 序列号/IDR；Dispatcher O(1) 读+O(N) 广播、bounded queue、COW、watch；落地为 late-joiner backlog 共享 `Arc` 快照 + 无分配 ring 扫描 |
| 代码优化 | `src/http_flv.rs`（`PendingChunk`/`write_some`/共享快照、顺序与背压）、`src/ring.rs`（`for_each_recent`）、`src/stream.rs`（`cached_video_flags`） |
| 场景复测 | 20K/30K 观众、1K/2K/4K 扇出、500/1000 流、全链路 100 推+100 拉、1K/5K/10K 并发、v6 3 轮对标、10 分钟 soak、真实 FLV late-joiner 解码 |
| 文档 | 新增 `docs/OPTIMIZATION_1_8_0_2026-12-16.md`、`docs/RELEASE_NOTES_1_8_0.md`、本文件；README/CHANGELOG/docs 索引更新 |

## 2. 关键结果

| 指标 | v1.7.4 | v1.8.0 | 变化 |
|---|---:|---:|---:|
| 20K 观众峰值 RSS | 663 MB | **297 MB** | **-55.2%** |
| 20K 观众 max_connect | 11.8 s | **2.06 s** | **-82.5%** |
| 30K 观众峰值 RSS / max_connect | 1,276 MB / 16.7 s | 1,173 MB / 17.4 s | -8.1% / 持平 |
| 1K 观众 RSS（对标 100 推 30 s + 拉 12 s） | 175 MB | **145 MB** | -17% |
| 10K 观众峰值 RSS / CPU | 123.9 MB / 1158 ticks | **87.2 MB / 970 ticks** | -29.7% / -16% |
| 100 推+100 拉 CPU（2 轮） | 329/333 ticks | **247/267 ticks** | -19%/-20% |
| 高码率扇出 4,000 观众 | 3.12 Gbps | 3.11 Gbps | 持平 |
| 1,000 流 + 1,000 观众 | 366 ticks / 92 MB | 292 ticks / 90 MB | -20% CPU |
| 10 分钟同负载 soak 峰值 RSS | 186.7 MB（v1.7.3 15 min） | **148.0 MB** | **-20.7%** |
| v6 对标 100 推 CPU/RSS | 272 / 146 MB | 321 / 143 MB | 2.7× / 3.1× 优势（v6 本轮 864/445 MB） |
| v6 对标 1K CPU/RSS | 806 / 175 MB | 801 / 145 MB | 4.7× / 3.8× 优势（v6 本轮 3750/545 MB） |

- 正确性：真实 H.264/AAC HTTP-FLV late-joiner 解码 `frame=153` / `frame=125`，服务端 0 错误；
  全量测试 373 passed；各场景 0 failed / 0 read_errors / 0 ERROR·WARN·panic；
- 详细数据、Monibuca 设计对照与后续建议见 `docs/OPTIMIZATION_1_8_0_2026-12-16.md`。

## 3. 验证与门禁

- `cargo test --workspace --offline` → **373 passed, 0 failed**；
- `release_check.ps1 -Version 1.8.0` → READY（fmt / clippy -D warnings / tests / clean tree）；
- Kiri release 构建 20m22s；极限/全链路/对标使用同一构建；
- 测试环境：每轮清理进程/日志，独立端口 18080/11935；观众极限时临时
  `ip_local_port_range=15000-65000`，结束后恢复 `32768 60999`。

## 4. 升级/回滚

- 从 1.7.x 直接替换二进制；无配置/数据结构变化；FLV 字节与顺序不变；
- 回滚到 `v1.7.4` 或更早均可；已知限制同 `DELIVERY_1_7_0.md` 第 5 节及
  `OPTIMIZATION_1_8_0_2026-12-16.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.8.0`；
- 报告/文档：`docs/OPTIMIZATION_1_8_0_2026-12-16.md`、`docs/RELEASE_NOTES_1_8_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 脚本：新增 `tools/flv_latejoin_check_kiri.sh`；复用 `extreme_*`、`fullchain_*`、`head_to_head_v6_kiri.sh`；
- 部署与基线：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`docs/`。
