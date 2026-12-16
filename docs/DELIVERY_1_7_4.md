# m7s-rs v1.7.4 交付说明（极致性能压测与优化版）

日期：2026-12-16  
版本：`1.7.4`  
Tag / Release：`v1.7.4`  
基线：[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)（完整功能/部署/升级/限制）、
补丁：[DELIVERY_1_7_1.md](DELIVERY_1_7_1.md)、[DELIVERY_1_7_2.md](DELIVERY_1_7_2.md)、
全链路：[DELIVERY_1_7_3.md](DELIVERY_1_7_3.md)

## 1. 本版本增量

| 类别 | 内容 |
|---|---|
| 代码优化 | `src/http_flv.rs`：late-joiner 的 config/keyframe backlog 直接写 socket，仅缓冲未写尾部；20K 观众峰值 RSS 1.06 GB → 663 MB（-37.6%），max_connect -19% |
| 极限压测 | 20K/30K/50K 观众、1K/2K/4K 高码率扇出（最高 3.12 Gbps）、500/1000 流+观众 |
| 工具 | 新增 `tools/extreme_viewers_kiri.sh`、`tools/extreme_fanout_kiri.sh`、`tools/extreme_streams_kiri.sh` |
| 文档 | 新增 [EXTREME_1_7_4_2026-12-16.md](EXTREME_1_7_4_2026-12-16.md)、[RELEASE_NOTES_1_7_4.md](RELEASE_NOTES_1_7_4.md)；README 更新 |

## 2. 极限结果摘要

| 维度 | 结果 |
|---|---|
| HTTP-FLV 观众 | **30,000/30,000 全量成功**（0 失败/0 读错误，RSS 峰值 1.22 GB，max_connect 16.7 s）；50K 请求时共置 4 vCPU 饱和（25,919 建连、12,762 响应头，服务端无错误） |
| 高码率扇出 | 100 推（10 MB/s）+ 4,000 观众：**3.12 Gbps** 出流、0 错误、RSS 146 MB、API 1.6 ms |
| 高流数 | 1,000 流 + 1,000 观众：0 错误、CPU 366 ticks、RSS 92 MB、fd 1,020、API 8.2 ms |
| 观众规模优化 | 20K 峰值 RSS 1.06 GB → 663 MB；连接 11.8 s |
| 基础回归 | 373 passed；v1.7.3 全链路/对标/15 min soak 结果沿用 |

说明：极限测试服务端与压测客户端同机（4 vCPU）；测试前清理残留进程/临时配置，并临时将
`ip_local_port_range` 调为 `15000-65000` 以突破单客户端 28,230 端口上限。

## 3. 验证证据

- 优化后 Kiri release 构建 19m13s（24.7 MB）；三类极限服务端日志 0 `ERROR`/`WARN`/`panic`；
- 全量测试 **373 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.7.4` → READY；
- 极端测试后清理：进程/临时日志/端口范围恢复（见下）。

## 4. 升级/回滚与配置

- 从 1.7.x 直接替换二进制；无配置/数据结构变化；
- 回滚到 `v1.7.3` 或更早均可；`http_flv` 优化仅影响内存/写入路径，不改变 FLV 字节与订阅行为；
- 极端压测临时设置：`sysctl -w net.ipv4.ip_local_port_range='15000 65000'`（仅测试环境；
  恢复默认 `32768 60999` 可用 `sysctl -w net.ipv4.ip_local_port_range='32768 60999'`）。

## 5. 已知限制

- 未做多机 50K/100K 服务端极限；50K 结果受同机客户端 CPU 与连接风暴限制；
- 30K 观众连接期 RSS 1.22 GB（~42 KB/观众）；进一步优化方向见报告第 7 节
  （共享 `Bytes` backlog、合并每观众读任务、控制面优先级）；
- 其余同 `DELIVERY_1_7_0.md` 第 5 节。

## 6. 交付物

- 源码/tag：`main` @ `v1.7.4`（`src/http_flv.rs` 优化）；
- 报告：`docs/EXTREME_1_7_4_2026-12-16.md`、`docs/RELEASE_NOTES_1_7_4.md`、本文件；
- 脚本：`tools/extreme_viewers_kiri.sh`、`tools/extreme_fanout_kiri.sh`、
  `tools/extreme_streams_kiri.sh`、`tools/fullchain_soak_kiri.sh`、既有压测/发布脚本；
- 基线：`README.md`、`CHANGELOG.md`、`docs/`（现行）与 `docs/archive/`。
