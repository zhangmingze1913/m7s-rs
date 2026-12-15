# m7s-rs v1.4.0 Release Notes

发布日期：2026-12-15。

本版本复盘 m7s-rs 与 Monibuca 的功能差异，补齐剩余 stress API，并做性能回归。

## 新增功能

### 内置压测 API（`/stress/api/*`）

| 接口 | 说明 |
|---|---|
| `GET /stress/api/push/{protocol}/{count}[?prefix=live/stress_]` | 启动 `count` 路合成 H.264/AAC 流（内部 StreamManager）；1..=2000 |
| `GET /stress/api/pull/{protocol}/{count}[?stream=live/stress_0][&url=http://...]` | 启动 `count` 个 HTTP-FLV 客户端；`protocol` 支持 `flv`/`http-flv`/`http`；`url` 支持 `%d` |
| `GET /stress/api/stop/push`、`/stress/api/stop/pull` | 停止并返回停止数量 |
| `GET /stress/api/count` | 返回 `{"push":N,"pull":M}` |
| `GET /stress/api/status` | 每路 push 流与 pull 客户端字节/连接统计 |

- 新增模块 `src/stress_api.rs`；
- 任务上限 2000；停止 push 时移除合成流；
- 大规模/长稳压测仍建议外部 `examples/rtmp_push_load`、`examples/flv_pull_load`；
- 测试：`tests/stress_api.rs`、`src/stress_api.rs` 单元测试。

### 501 收敛

- 7 个 501 → **1 个**：仅剩 `/debug/api/tcpdump`（需 `CAP_NET_RAW`/主机抓包权限）；
- stress API 与 RTP/PS API 均已实现。

## 复盘与文档

- 新增 [MONIBUCA_GAP_REVIEW_2026-12-15.md](MONIBUCA_GAP_REVIEW_2026-12-15.md)：与 Monibuca v6 的能力对照、性能对照、差距与决策；
- 更新 `API_UNSUPPORTED_2026-12-13.md`、`PROTOCOL_MATRIX.md`、`README.md`、`FAQ.md`、`docs/README.md`。

## 性能与验证

- 数据面未改动；新增压测 API 为独立任务，不影响 RTMP/HTTP-FLV 热路径；
- 全量测试 **370 passed**；
- 发布门禁 READY；
- 全链路回归：
  - stress API：push 3 → pull 10 收到 FLV 字节；stop 后 count=0、streams=0；
  - 100 推 + 100 拉 ×2：CPU 328/309 ticks、RSS 150 MB、100/100、0 错误；
  - 1K/5K/10K：全部连接成功、0 失败、0 读错误；10K 最大建连 1040 ms、CPU 1207 ticks、峰值 RSS 94 MB；
  - 详见 [FULLCHAIN_1_4_0_2026-12-15.md](FULLCHAIN_1_4_0_2026-12-15.md)。

## 已知限制

- `/debug/api/tcpdump` 仍为 501；
- 内置 pull 压测仅支持 HTTP-FLV；push 为合成流，不经过真实 RTMP 网络栈；
- 无 V6 级 Admin/运营大盘、无 ZEGO 兼容层、无 YAML/DB 多层配置；
- GB28181/ONVIF 真机、VLC/Safari、物理故障注入未覆盖。
