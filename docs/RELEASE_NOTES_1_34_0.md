# m7s-rs v1.34.0 Release Notes

日期：2026-12-21。本轮为 **A/B 驱动优化**：`/api/streams` 的 JSON 字符串/整数改为快速直接追加，替代
per-string `serde_json::to_writer` 与 per-number `write!`（fmt）；通过同进程微基准 A/B 与真实 HTTP A/B
（v1.33.0 基线 vs v1.34.0 候选，A-B-B-A 顺序、8,000 流）验证候选不慢于基线，保留并发布。响应 JSON **逐字节不变**。

## 1. 改动

- `Stream::push_json_str`：不含 `"`/`\`/控制字节的字符串走 `"` + UTF-8 字节 + `"` 快速路径（UTF-8 直接通过，
  与 serde_json 默认 formatter 一致）；含特殊字符回退 `serde_json::to_writer`；
- `Stream::push_u64`：手工十进制写入（0、10 边界、超 65535、u64::MAX 等），替换 `write_json_to` 中 7 个整数
  字段的 `write!`（完整流对象 8K 响应约 56K 次 fmt 调用）；输出与 `Display` 一致；
- 新增单测 `stream::json_number_tests::push_u64_matches_decimal_display`；`tests/stream_json_fast.rs` 增加
  换行/反斜杠/控制字符名与 70,001 字节大整数负载，继续逐字节对比旧 `json!` 输出；
- 新增 A/B 工具：`tools/api_ab_micro_kiri.sh`（同进程微基准 A-B-B-A）、`tools/api_ab_kiri.sh`
  （真实 HTTP 8,000 流 A-B-B-A，12 次/端点/运行）；
- 其余 v1.33 优化（直接序列化、字段顺序、260/165 B/流预分配、Arc 快照短锁、rfc3339 直写）保持不变。

**业务逻辑不变**：HTTP 状态/头、JSON 字段集合/顺序/类型/值/排序、`code/data/brief/streams` 结构不变；测试逐字节相等。

## 2. A/B 结果摘要（详见 AB_1_34_0_2026-12-21.md）

**同进程 8,000 流微基准**（基线 v1.33 example vs 候选 v1.34 example，各 2 次 A-B-B-A，5 轮 best）：

| | new full | new brief |
|---|---|---|
| 基线中位 | 20.46 ms | 9.75 ms |
| 候选中位 | **15.83 ms** | **7.92 ms** |
| B vs A | **-22.6%** | **-18.7%** |

字节数一致（full 2,048,031、brief 1,304,044）；同一次运行内 old Value → new 降低约 87–89%。

**真实 HTTP A/B**（8,000 RTMP 推流、无观众；基线/候选 A-B-B-A 各 2 次，每次 12 样本，合并 24 样本）：

| 端点 | A 中位 | B 中位 | B vs A | A min | B min | A p95 | B p95 |
|---|---|---|---|---|---|---|---|
| `/api/streams` | 36.5 ms | **35.9 ms** | **-1.6%** | 30.8 | 23.5 | 66.0 | 64.6 |
| `/api/streams?brief=1` | 31.5 ms | **28.6 ms** | **-9.2%** | 19.2 | 16.1 | 54.3 | 44.0 |
| `/api/summary`（未改） | 3.2 ms | 3.1 ms | 噪声 | 1.6 | 1.6 | 11.0 | 10.2 |

- 4 次运行均 `streams=8000`、`server_log_errors=0`；响应大小 full 1,886,431 B、brief 1,150,444 B、summary 124 B
  A/B 完全相同；两次候选 brief 中位（28.6/26.2）都低于两次基线（31.1/32.0），full 中位接近（35.0/37.1 vs 38.0/36.5）
  但 min/p95/合并中位不劣；
- **判定：达到/超过上一版本性能，保留发布 v1.34.0**；未触发回退条件。

## 3. 验证与发布

- 全量 Rust **398 passed**（v1.33 397 + 1 `push_u64` 单测）；Node 55 assertions；fmt/clippy `-D warnings`；
  `release_check.ps1 -Version 1.34.0` READY；
- 文档：AB_1_34_0_2026-12-21.md、RELEASE_NOTES_1_34_0.md、DELIVERY_1_34_0.md；README/CHANGELOG/docs index 更新；
- 版本 v1.34.0；tag/release `v1.34.0`；main 推送；测试后 sysctl 恢复并清理 Kiri 日志/进程、仓库 data/temp；
- 基线二进制/example 保留在 Kiri `/root/m7s-ab/`（v1.33-m7s-rs、v1.33-stream_json_bench，含 SHA256 文档）供复测。

## 4. 范围

- 仅 `/api/streams`（full/brief）序列化 CPU/内存路径；`/api/summary` 未改（A/B 差异为测量噪声）；
- 数据面、其他 API、WebRTC 功能未改（v1.29–v1.31 结论沿用）。
