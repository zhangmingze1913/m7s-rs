# m7s-rs v1.7.3 Release Notes

发布日期：2026-12-16。

全链路压测版本：完成 100 推+100 拉全链路、1K/5K/10K 并发、15 分钟满载 soak 与
Monibuca v6.0.0 beta 同机 3 轮对标；无数据面行为变更。

## 全链路压测结果（Kiri 4 vCPU，干净环境）

### 100 推 + 100 拉（20 s，2 轮）

- 100/100 连接、0 failed / 0 read_errors；推流 100 路全程存活；
- CPU 329 / 333 ticks；RSS 峰值 149.6 / 150.1 MB；最大建连 19 / 14 ms；
- `/api/streams` 延迟 1.53→1.64 ms / 1.65→2.00 ms。

### 并发阶梯（100 路推流 + 1K/5K/10K HTTP-FLV）

| 观众 | 建连 | 失败/读错误 | 最大建连 | CPU ticks | 峰值 RSS |
|---:|---|---:|---:|---:|---:|
| 1,000 | 1000/1000 | 0/0 | 77 ms | 133 | 22.6 MB |
| 5,000 | 5000/5000 | 0/0 | 461 ms | 581 | 26.4 MB |
| 10,000 | 10000/10000 | 0/0 | 810 ms | 1158 | 123.9 MB |

### 与 Monibuca v6.0.0 beta 同机对标（交替 3 轮中位）

| 场景 | v6 默认 | m7s-rs v1.7.2 构建 | 结果 |
|---|---|---|---|
| 100 推 + 100 拉 | CPU 987 ticks、RSS 峰值 445 MB、100/100 | CPU **272** ticks、RSS **146 MB**、100/100 | CPU **3.6× 低**、RSS **3.0× 低** |
| 1,000 观众 | CPU 3759 ticks、RSS 峰值 547 MB、1000/1000 | CPU **806** ticks、RSS **175 MB**、1000/1000 | CPU **4.7× 低**、RSS **3.1× 低** |

- 全部轮次 0 failed / 0 read_errors；m7s 1K 场景 12 s 交付约 1.19 GB（v6 约 0.97 GB）；
- 最大建连：100 推两侧 18–22 ms；1K m7s 84–105 ms vs v6 103–135 ms；
- 说明：v6 默认 30 静态插件、未调优；m7s 默认数据面 + auto dispatcher、关闭部分空闲监听；
  属默认开箱对比，非引擎极限对比；宿主负载 0.2–1.4 波动，已用交替顺序与中位降低偏差。

### 15 分钟全链路 soak

- 100 路 RTMP 推流（4000 B / 40 ms）+ 1,000 路 HTTP-FLV，持续 15 分钟；
- 912 s 内 30 次采样均为 `streams=100`、`subscribers=1000`、`status=ok`；
- RSS 起始 14.2 MB → 峰值 **186.7 MB** → 结束 184.0 MB（平台期 186.6–186.7 MB，无持续增长）；
- fd 峰值 **1120**、结束 1020；CPU 累计 40,413 ticks（约 404 CPU 秒/912 s）；
- `/api/streams` 延迟 1.4–15.0 ms（典型 1.4–7.7 ms）；服务端日志无 `ERROR`/`WARN`/`panic`。

完整数据、原始轮次与复现命令：[FULLCHAIN_1_7_3_2026-12-16.md](FULLCHAIN_1_7_3_2026-12-16.md)。

## 工具与文档

- 新增 `tools/fullchain_soak_kiri.sh`（可配 `SOAK_MINUTES` / `SOAK_VIEWERS`，30 s 采样）；
- README 性能表与验证表更新为最新 3 轮对标与全链路结果；
- 新增 [DELIVERY_1_7_3.md](DELIVERY_1_7_3.md)。

## 验证

- 全量测试 **373 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.7.3` → READY；
- fullchain / concurrency / soak 服务端日志无 `ERROR`/`WARN`/`panic`；
- 测试前后清理进程、临时配置、日志与临时目录；Kiri 无残留服务。

## 已知限制

同 v1.7.2：`tcpdump` 唯一 501；无 JT1078、官方 Admin/三级上报大盘、ZEGO/Agora；
v6 代理元数据为运行时注册表；配置为 TOML+Env+reload；GB28181/ONVIF 未真机联调。
