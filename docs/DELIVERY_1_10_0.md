# m7s-rs v1.10.0 交付说明（架构/流管理对标、WaitQueue 与 80K/100K 验证）

日期：2026-12-17  
版本：`1.10.0`  
Tag / Release：`v1.10.0`  
基线：[DELIVERY_1_9_0.md](DELIVERY_1_9_0.md)、[DELIVERY_1_8_0.md](DELIVERY_1_8_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 本轮工作

| 项 | 内容 |
|---|---|
| 官网重读 | 系统架构（三套 HTTP 表面层、核心模块、技术栈、5 条性能原则）、性能调优、流管理（WaitQueue/订阅模式/断连续推/Opus→AAC） |
| 差异实现 | WaitQueue：`[server] wait_timeout`/`M7S_WAIT_TIMEOUT`，HTTP-FLV/WS-FLV 订阅先于发布；schema/config/tests/E2E |
| 极限验证 | 80K（4×20K）与 100K（4×25K）多目标地址观众；服务端承载 >65K 连接、0 错误；50K 全量（v1.9） |
| 全场景复测 | 扇出 1K/2K/4K、流数 500/1000、全链路 100 推+100 拉、1K/5K/10K、v6 3 轮对标、10 分钟 soak |
| 文档 | 新增 `OPTIMIZATION_1_10_0_2026-12-16.md`、`RELEASE_NOTES_1_10_0.md`、本文件；README/CHANGELOG/docs 索引更新 |

## 2. 关键结果

| 指标 | 结果 |
|---|---|
| WaitQueue 单测 | 先请求后推流 → 200 且等待≥250 ms；无发布者 → 2 s 后 404 |
| WaitQueue E2E | 先请求、0.5 s 后推流 → 200、FLV、610,983 B/20 s；缺失流 404 @15.0 s；0 服务端错误 |
| 50K 观众（双目标，v1.9） | 50,000/50,000 全量成功；峰值 RSS 1.86 GB；max 4.4/4.3 s；loadavg 7.18 |
| 80K 观众（4 目标×20K） | 63,629 连接/响应头；16,371 失败（5 s 连接超时）；峰值 RSS 1.80 GB；loadavg 21.9；0 服务端错误 |
| 100K 观众（4 目标×25K） | 65,434 连接/响应头；34,566 失败（5 s 连接超时）；峰值 RSS 1.86 GB；loadavg 34.2；0 服务端错误 |
| 扇出 4,000 观众 | 3.13 Gbps、CPU 3367 ticks、RSS 148 MB、0 错误 |
| 流数 1,000 | 1000/1000、CPU 346、RSS 91 MB、fd 1,020、API 9.5 ms |
| 全链路 100 推+100 拉 | CPU 289/283 ticks、RSS 145.7 MB、max 18/13 ms、0 失败 |
| 1K/5K/10K | 全成功、0 错误；max 88/397/769 ms；CPU 133/566/1158；10K 峰值 RSS 123.5 MB（残留负载影响） |
| v6 对标 100 推 CPU/RSS | **303 vs 968 ticks、143 vs 445 MB**（3.19× / 3.12×） |
| v6 对标 1K CPU/RSS | **805 vs 3757 ticks、143 vs 545 MB**（4.67× / 3.81×） |
| 10 min soak | RSS 峰值 **147.7 MB**、结束 145.0 MB；fd 1120/1020；CPU 27,694 ticks；0 错误（较 v1.7.3 186.7 MB -20.9%） |
| 全量测试 | **374 passed, 0 failed**（新增 `tests/flv_wait_queue.rs`） |

## 3. 验证与门禁

- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；
- `release_check.ps1 -Version 1.10.0` → READY；
- Kiri release 构建 24m02s；各场景服务端日志 0 `ERROR`/`WARN`/`panic`；
- 测试环境：清理进程/日志、独立端口；TCP 调优后恢复默认（4096/256/2/60/32768-60999）。

## 4. 升级/回滚

- 从 1.9.x 直接替换二进制；新增 `wait_timeout` 默认 0，行为与旧版一致（可选开启 WaitQueue）；
- 回滚到 `v1.9.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_10_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.10.0`；
- 文档：`docs/OPTIMIZATION_1_10_0_2026-12-16.md`、`docs/RELEASE_NOTES_1_10_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 测试/脚本：`tests/flv_wait_queue.rs`、`tools/wait_queue_e2e_kiri.sh`、`tools/extreme_viewers_multi_kiri.sh`（支持 `EXTREME_DESTS`）等；
- 部署与基线：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`（含 `wait_timeout`）、`docs/`。
