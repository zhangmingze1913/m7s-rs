# m7s-rs v1.9.0 交付说明（执行 v1.8 建议：无读任务 hub / 256 KB 背压 / 50K 双目标验证）

日期：2026-12-16  
版本：`1.9.0`  
Tag / Release：`v1.9.0`  
基线：[DELIVERY_1_8_0.md](DELIVERY_1_8_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)（完整功能/部署/升级/限制）

## 1. 执行的上轮建议

| v1.8.0 建议 | v1.9.0 执行 |
|---|---|
| 合并/去除每观众读任务 | HTTP-FLV 不再 spawn read task；hub 持有读半部并在 2 s sweep `poll_read` 检测关闭；30K 观众减少 30K 任务 |
| 慢客户端 `out` 积极回收/更小 `max_buffer` | `max_buffer` 1 MB → 256 KB；`out` 排空后容量 >8 KB 释放 |
| 多机/多客户端验证 50K–100K | 新增双目标地址压测（2×25,000，各自独立临时端口池）→ **50,000/50,000 成功**；按 Monibuca 性能调优页临时调优 sysctl |
| 参考 IDR 列表 | 评估后暂不引入（`gop_cache`+`for_each_recent` 已足够），记录在优化文档 |
| 再读官网、更新文档 | 重读性能调优/流管理页面并更新 `OPTIMIZATION_1_9_0_2026-12-16.md`、README、CHANGELOG |

## 2. 关键结果

| 指标 | v1.8.0 | v1.9.0 |
|---|---:|---:|
| 20K 观众峰值 RSS / max_connect | 297 MB / 2.06 s | 351 MB / **1.45 s** |
| 30K 观众峰值 RSS / max_connect | 1,173 MB / 17.4 s | **1,061 MB** / 17.3 s（-9.5%） |
| 50K 观众（双目标） | 未测 | **50,000/50,000、0 错误**；峰值 RSS 1,901 MB；max 4.4/4.3 s；API 34 ms |
| 4,000 观众高码率扇出 | 3.11 Gbps / 3306 ticks | **3.15 Gbps / 2771 ticks（-16%）** |
| 1,000 流 + 1,000 观众 | 292 ticks / 90 MB | 294 ticks / 91 MB |
| 100 推 + 100 拉（2 轮） | 247/267 ticks / 146.7 MB | 255/272 ticks / 146.1 MB |
| 10K 观众 | max 1011 ms / RSS 87.2 MB | **max 576 ms / RSS 85.3 MB** |
| v6 对标 100 推 CPU/RSS | 321 / 143 MB | **283 / 143 MB**（v6 862/446 MB） |
| v6 对标 1K CPU/RSS | 801 / 145 MB | **717 / 144 MB**（v6 3309/547 MB） |
| 10 min soak 峰值 RSS | 148.0 MB | **146.1 MB**（-1.3%；较 v1.7.3 186.7 MB -21.8%） |
| FLV late-joiner 解码 | frame153/125 | frame150/125，0 服务端错误 |

- 目标“30K RSS <700 MB”未达成（1,061 MB）；已如实记录原因与后续方向；
- 50K 双目标验证为新增里程碑；单目标 30K 建连 17.3 s 主要受单目标临时端口/连接风暴限制。

## 3. 验证与门禁

- 全量测试 **373 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.9.0` → READY；
- Kiri release 构建 20m37s；全场景服务端日志 0 `ERROR`/`WARN`/`panic`；
- 测试环境：独立端口/日志、清理进程；sysctl 调优后恢复默认（4096/256/2/60/32768-60999）。

## 4. 升级/回滚

- 从 1.8.x 直接替换二进制；无配置/数据结构变更；FLV 字节顺序/内容不变；
- `M7S_FLV_HUB_MAX_BUFFER` 默认从 1 MB 变为 256 KB；需要更大慢客户端缓冲可显式设置；
- 回滚到 `v1.8.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_9_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.9.0`；
- 文档：`docs/OPTIMIZATION_1_9_0_2026-12-16.md`、`docs/RELEASE_NOTES_1_9_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 脚本：新增 `tools/extreme_viewers_multi_kiri.sh`；复用 `extreme_*`、`fullchain_*`、`head_to_head_v6_kiri.sh`、`flv_latejoin_check_kiri.sh`；
- 部署与基线：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`docs/`。
