# m7s-rs v1.7.0 Release Notes

发布日期：2026-12-16。

本版本聚焦性能对标优化、全量复查、文档/代码清理与交付资料补齐。

## 性能优化

- **Dispatcher 自动分片**：`server.dispatcher_workers = 0` 改为自动（每 CPU 核 1 个 worker，上限 16），
  与 Monibuca v6 语义一致；`N` 指定 worker 数（`1` 为单线程分发）；启动日志输出实际 worker 数。
- 每流预计算分片索引；worker 队列满时回退内联广播，不丢帧。
- **同机对标（Kiri 4 vCPU，各 3 轮中位，同一压测工具）**：

| 场景 | Monibuca v6.0.0 beta 默认 | m7s-rs v1.7.0 | 结果 |
|---|---|---|---|
| 100 推 + 100 拉（20 s） | CPU 1001 ticks、RSS 峰值 447 MB、100/100 | CPU **309** ticks、RSS **147 MB**、100/100 | CPU 3.2× 低、RSS 3.0× 低 |
| 1,000 观众（100 推 30 s + 拉 12 s） | CPU 3797 ticks、RSS 峰值 549 MB、1000/1000 | CPU **861** ticks、RSS **168 MB**、1000/1000 | CPU 4.4× 低、RSS 3.3× 低 |
| 5K / 10K 观众 | 默认 `max_connections=1000` 限制 | 5000/5000、10000/10000，0 错误 | 默认可承载更高并发 |

  - 全部轮次 0 failed / 0 read_errors；m7s-rs 1K 场景交付 ~1.18 GB（v6 ~0.85–0.89 GB）。
  - 报告与 A/B 数据：[PERFORMANCE_1_7_0_2026-12-16.md](PERFORMANCE_1_7_0_2026-12-16.md)。

## 代码复查与清理

- 全量扫描 `allow(dead_code)`、遗留常量与未使用导出，删除：
  - `main.rs`：`stdin_wait`、`require` 及无用 import；
  - `http_flv.rs`：`LEGACY_POLL_INTERVAL`；
  - `tls.rs`：未使用 DER `boolean`；
  - `m7s-plugin-gb28181`：未使用 `lost` 字段。
- 全量测试 373 passed；clippy `-D warnings`、fmt 通过。
- 复查 v6 REST/config 实现与官方文档差异：核心 v6 REST、proxies、tasks、aliases、config 读写/
  schema/validate/reset/debug/page 均已覆盖；详见 [COMPATIBILITY.md](COMPATIBILITY.md)。

### v6 文档能力核对与 WHIP/WHEP 兼容

- 按官网简介/快速上手/端口/配置/性能/API 逐项核对，结果见
  [MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md](MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md)；
- 发现并补齐 v6 快速上手的 8180 端口 WebRTC 路由：
  `POST /webrtc/whip?app=&stream=`、`POST /webrtc/whep?app=&stream=` 及
  `/webrtc/{whip,whep}/{app}/{name}`，转发到既有 WHIP 8082 / WHEP 8081；
- 新增 `tests/webrtc_compat.rs`（dummy upstream 验证目标路径、转发与 400 参数校验）。

## 文档整理

- **重写 README.md**：按“定位/亮点/性能/协议/架构/快速开始/端口/配置/API/验证/限制/结构/交付”组织，
  数据与链接对齐现有文档与代码；
- **重写 docs/README.md**：现行文档分类索引；
- 归档 18 份已被替代的历史报告到 `docs/archive/`（1.0–1.4 Release Notes、旧压测/验收/计划等）；
- 新增：
  - [COMPATIBILITY.md](COMPATIBILITY.md)（v5/v6/config 兼容矩阵，含已知差异）
  - [PERFORMANCE_1_7_0_2026-12-16.md](PERFORMANCE_1_7_0_2026-12-16.md)
  - [DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)
  - `CHANGELOG.md`、`CONTRIBUTING.md`、`SECURITY.md`、`SUPPORT.md`。

## 交付文件

- `CHANGELOG.md`、`CONTRIBUTING.md`、`SECURITY.md`、`SUPPORT.md`；
- `docs/DELIVERY_1_7_0.md`：交付范围、构建/测试/性能证据、升级与回滚、已知限制、验收清单；
- 现有 `Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`tools/`、`docs/OPERATIONS_1_0.md`。

## 验证

- 全量测试 **373 passed, 0 failed**（新增 `tests/webrtc_compat.rs`）；
- `release_check.ps1 -Version 1.7.0` → READY（fmt/clippy/test/release build/版本一致性）；
- 性能对标与 10K 并发回归通过；
- Kiri v1.6.0+v6 端点与 v1.7 dispatcher 优化均实机验证。

## 已知限制（未变）

- `tcpdump` 为唯一 501；
- 无 JT1078、官方 Admin/三级上报大盘、ZEGO/Agora 适配层；
- v6 代理元数据为运行时注册表，重启按既有 DB 恢复；
- 配置为 TOML+Env+reload，不做 YAML/DB 多层重构；
- GB28181/ONVIF 未真机联调；VLC/Safari、物理故障注入未覆盖。
