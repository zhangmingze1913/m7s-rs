# m7s-rs v1.7.3 交付说明（全链路压测版）

日期：2026-12-16  
版本：`1.7.3`  
Tag / Release：`v1.7.3`  
完整基线：[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)（功能/部署/升级/限制）、
补丁：[DELIVERY_1_7_1.md](DELIVERY_1_7_1.md)、[DELIVERY_1_7_2.md](DELIVERY_1_7_2.md)

## 1. 本版本增量

| 类别 | 内容 |
|---|---|
| 全链路压测 | 100 推+100 拉（2 轮）、1K/5K/10K 并发、15 分钟满载 soak、与 v6 同机 3 轮对标 |
| 工具 | 新增 `tools/fullchain_soak_kiri.sh`（可配置分钟/观众数的全链路 soak 采样脚本） |
| 文档 | 新增 [FULLCHAIN_1_7_3_2026-12-16.md](FULLCHAIN_1_7_3_2026-12-16.md)；README 性能与验证表更新 |
| 代码 | 无数据面变更；v1.7.2 构建用于本轮压测（release 构建 20m58s，24.7 MB） |

## 2. 压测结果摘要（Kiri 4 vCPU，干净环境）

| 场景 | 结果 |
|---|---|
| 全链路 100 推 + 100 拉（20 s，2 轮） | 100/100、0 失败/0 读错误；CPU 329–333 ticks、RSS 峰值 150 MB、max 14–19 ms、API 1.5–2.0 ms |
| 1,000 观众 | 1000/1000、0 失败；CPU 133 ticks、max 77 ms、RSS 22.6 MB |
| 5,000 观众 | 5000/5000、0 失败；CPU 581 ticks、max 461 ms、RSS 26.4 MB |
| 10,000 观众 | 10000/10000、0 失败；CPU 1158 ticks、max 810 ms、峰值 RSS 124 MB |
| v6 对标 100 推+100 拉（3 轮中位） | m7s CPU **272** vs v6 **987** ticks；RSS **146** vs **445** MB（CPU 3.6× 低、RSS 3.0× 低） |
| v6 对标 1,000 观众（3 轮中位） | m7s CPU **806** vs v6 **3759** ticks；RSS **175** vs **547** MB（CPU 4.7× 低、RSS 3.1× 低） |
| 15 分钟 soak（912 s，30 次采样） | 全程 `streams=100`、`subscribers=1000`、status=ok；RSS 峰值 186.7 MB、结束 184.0 MB；fd 峰值 1120、结束 1020；CPU 40413 ticks；API 1.4–15.0 ms；无 ERROR/WARN/panic |

## 3. 验证证据

- 全量测试 **373 passed, 0 failed**；`cargo fmt --check`、`clippy -D warnings` 通过；
- `release_check.ps1 -Version 1.7.3` → READY；
- 服务端日志（fullchain/concurrency/soak）无 `ERROR`/`WARN`/`panic`；
- Windows release 构建（v1.7.2 源码）实机验证 `M7S_GB28181_ENABLED=1` 与 `M7S_ONVIF_ENABLED=0`
  生效（GB SIP 监听 15060、无 ONVIF 监听）；
- 测试环境清理：每次测试前终止残留进程、使用独立端口/临时配置/新日志，结束后清理仓库日志与
  `%TEMP%`、Kiri `/root` 与 `/tmp` 测试产物。

## 4. 升级/回滚

- 从 1.7.x 替换二进制即可；无配置/数据结构变更；
- 回滚到 `v1.7.2`/`v1.7.1`/`v1.7.0` 均可；
- 已知限制同 `DELIVERY_1_7_0.md` 第 5 节。

## 5. 交付物

- 源码与 tag：`main` @ `v1.7.3`；
- 报告：`docs/FULLCHAIN_1_7_3_2026-12-16.md`、`docs/RELEASE_NOTES_1_7_3.md`、本文件；
- 脚本：`tools/fullchain_kiri.sh`、`tools/concurrency_kiri.sh`、`tools/head_to_head_v6_kiri.sh`、
  `tools/fullchain_soak_kiri.sh`、`tools/webrtc_v6_proxy_e2e_kiri.sh`；
- 部署与基线文档：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`docs/`。
