# m7s-rs v1.10.0 Release Notes

发布日期：2026-12-17（工作日期 2026-12-16 深夜）。

本轮重读 Monibuca **系统架构 / 性能调优 / 流管理**页面，实现 **WaitQueue（订阅先于发布）** 差异能力，
完成 80K/100K 多目标地址极限验证、全场景复测与 v6 对标。

## 差异实现：WaitQueue（订阅先于发布）

- 新增 `[server] wait_timeout`（秒，默认 0 保持旧 404 行为；`M7S_WAIT_TIMEOUT` 环境变量可覆盖），
  写入配置 schema 与 `config/server.toml` 注释；
- `http_flv::serve` / `serve_ws`：流不存在且无集群分片重定向时，以 50 ms 步长等待发布者，
  超时后按原逻辑返回 307/404；上限 600 s；
- 新增 `tests/flv_wait_queue.rs`（全量测试由 373 → **374**）：
  - 先请求、300 ms 后创建流并推 config/keyframe → 200 且等待 ≥250 ms；
  - 无发布者 → 约 2 s 后 404；
- Kiri E2E `tools/wait_queue_e2e_kiri.sh`（`M7S_WAIT_TIMEOUT=15`）：
  - 先请求 FLV、0.5 s 后 ffmpeg 推流 → **200、`FLV` 头、20 s 收到 610,983 字节**；
  - 缺失流 → 404，等待 **15.0 s**；服务端 0 `ERROR`/`WARN`/`panic`。

## 其余差异评估（记录）

- ZegoCompat `/zego/api`、自动 Opus→AAC、独立 IDR 列表、全局对象池：未引入；
- 断连续推：流在无帧/有订阅时保持、同路径可续推；无独立超时配置；
- WaitQueue 仅覆盖 HTTP-FLV / WS-FLV（HLS/RTMP 仍即时 404）；详见 `OPTIMIZATION_1_10_0_2026-12-16.md`。

## 80K / 100K 多目标观众极限（4 vCPU 共置，临时 TCP 调优）

| 场景 | 结果 |
|---|---|
| 50,000（v1.9，2 目标×25K） | 50,000/50,000 全量成功；峰值 RSS 1.86 GB；max 4.4/4.3 s；loadavg 7.18；0 错误 |
| 80,000（4 目标×20K） | 63,629/80,000 连接并收到响应头；16,371 失败（5 s 连接超时，host 饱和）；峰值 RSS 1.80 GB；loadavg 21.9；0 读错误/0 服务端错误 |
| 100,000（4 目标×25K） | 65,434/100,000 连接并收到响应头；34,566 失败（5 s 连接超时）；峰值 RSS 1.86 GB；loadavg 34.2；API 34 ms；0 读错误/0 服务端错误 |

- 单台 4 vCPU 共置主机可承载 **>65,000 并发 HTTP-FLV 连接**；80K/100K 差距来自主机 CPU 饱和
  与 `flv_pull_load` 固定 5 s 连接超时（客户端任务失败），服务端始终存活无错误；
- 继续冲 100K 需独立压测机/多机与更长连接超时。

## 全场景复测

- 高码率扇出（100 路 4 KB/40 ms）：1K/2K/4K = 795 Mbps / 1.60 Gbps / **3.13 Gbps**，0 错误、RSS 148 MB；
- 高流数：500（CPU 169、RSS 53 MB）/ 1,000（CPU 346、RSS 91 MB、fd 1,020），0 错误；
- 全链路 100 推+100 拉（2 轮干净复测）：CPU 289/283 ticks、RSS 145.7 MB、max 18/13 ms、0 失败；
- 1K/5K/10K 并发：全成功、0 失败/0 读错误；max 88/397/769 ms、CPU 133/566/1158；
- 真实 H.264/AAC late-joiner 解码：`frame=150`/`frame=125`，0 服务端错误（v1.9 构建，本轮数据面未改）；
- 与 Monibuca v6.0.0 beta 同机 3 轮中位：
  - 100 推+100 拉：CPU **303 vs 968** ticks、RSS **143 vs 445 MB**（3.19× / 3.12×）；
  - 1,000 观众：CPU **805 vs 3757** ticks、RSS **143 vs 545 MB**（4.67× / 3.81×）。
- 10 分钟全链路 soak：612 s、20 次采样全部 ok；RSS 峰值 **147.7 MB**、结束 145.0 MB；
  fd 峰值 1120、结束 1020；CPU 27,694 ticks；API 1.5–7.8 ms；0 错误。

## 验证与文档

- 全量测试 **374 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.10.0` → READY；
- 新增 `docs/OPTIMIZATION_1_10_0_2026-12-16.md`、`docs/DELIVERY_1_10_0.md`、`tools/wait_queue_e2e_kiri.sh`、`tests/flv_wait_queue.rs`；
- 测试后 sysctl 恢复默认、Kiri 清理进程/日志/临时文件。

## 已知限制

- 80K/100K 未全量成功（共置主机/客户端 5 s 超时限制）；50K 全量、>65K 连接已验证；
- 30K 单目标峰值 RSS 仍约 1.06 GB（v1.9），未达 <700 MB 目标；handler 状态/live 队列为主要来源；
- Zego `/zego/api`、自动 Opus→AAC、IDR 列表、对象池、HLS/RTMP WaitQueue 未实现；
- 其余同前：`tcpdump` 唯一 501；无 JT1078/官方 Admin/三级上报；GB28181/ONVIF 未真机联调。
