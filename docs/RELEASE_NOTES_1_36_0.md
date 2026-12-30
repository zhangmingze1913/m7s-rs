# m7s-rs v1.36.0 Release Notes

日期：2026-12-30。本轮为 **A/B 驱动 CPU 优化**：`/api/streams` 的 `started` 字段（RFC3339 时间）由
`write!`/`std::fmt` 改为直接字节写入，消除每流 1 次格式化（8K full 响应 8,000 次）。经 v1.35 基线 vs v1.36 候选
A-B-B-A 微基准与真实 HTTP A/B 验证：full **-21.7% / -25.3%**，brief 未改且无退化，**保留并发布 v1.36.0**。
输出 JSON 逐字节不变，业务逻辑不变。

## 1. 改动

- `src/time.rs::write_rfc3339(ms, &mut Vec<u8>)`：
  - 直接 `out.reserve(24)` + `push(b'"')`，正年份手工十进制写 4 位（补零/超 4 位原样），月/日/时/分/秒用
    `push_two` 直接写两位数字，拼接 `- : T Z "`；负年份回退 `write!(out, "{y:04}")` 保持格式一致；
  - `secs/days/sod/civil()` 计算不变；`rfc3339(ms) -> String` 原函数保留；
  - 新增 `push_two` 辅助函数；不再需要 `std::fmt` 格式化时间戳。
- 测试扩展 `time::tests::write_rfc3339_matches_string_formatter`：新增 `-62_167_219_200_000`、
  `-62_167_219_200_001`、`-100_000_000_000_000`（负年份回退）、2100-01-01、2024-02-29 闰日，以及
  `-5000..5000` 步长 997 扫描；与 `serde_json::to_string(&rfc3339(ms))` 逐字节比较；
  `tests/stream_json_fast.rs` 2 项 full/brief 与旧 `json!` 逐字节比较继续通过。
- 环境说明：2026-12-30 Kiri WSL 被重置为 Alpine 3.24 / 4 vCPU / 3.9 GB、Rust 1.96.1；本轮重新安装
  `rust cargo build-base bash curl`，从 v1.35.0 源码重建基线二进制/example/压测 examples（SHA256 见 A/B 报告）。

## 2. A/B 结果摘要（详见 AB_1_36_0_2026-12-30.md）

**同进程 `/api/streams` 微基准**（8K 合成流，基线/候选 example 各 2 次 A-B-B-A，5 轮 best）：

| | new full | new brief |
|---|---|---|
| 基线 v1.35 中位 | 8.58 ms | 3.44 ms |
| 候选 v1.36 中位 | **6.72 ms** | 3.40 ms |
| B vs A | **-21.7%** | -1.2%（brief 未改，噪声） |

字节数一致：full 2,048,031、brief 1,304,044。

**真实 HTTP A/B**（8,000 RTMP 流、无观众；A-B-B-A 4 次运行×12 样本=24/组）：

| 端点 | A 中位 | B 中位 | B vs A | A min→B min | A p95→B p95 |
|---|---|---|---|---|---|
| `/api/streams` | 22.9 ms | **17.1 ms** | **-25.3%** | 17.5→12.9 | 42.1→21.0 |
| `/api/streams?brief=1`（未改路径） | 15.3 ms | 13.3 ms | -13.1%（观察值，含波动；B2 有 1 个 97.9 ms 离群点） | 11.5→10.4 | 28.8→32.8 |
| `/api/summary`（未改） | 1.8 ms | 1.5 ms | 观察值/噪声 | 1.2→0.9 | 4.6→4.0 |

- 4 次运行均 `streams=8000`、`server_log_errors=0`；两个候选运行 full 中位（17.2/17.0）均低于两个基线
  （21.7/24.4）；服务端 CPU ticks 增量 A 中位 62.5 vs B 51.5（约 -17.6%，整轮含建流/推流/采样，仅辅助证据）；
- 响应大小：full 1,886,431 B 为主（A 有样本 1,886,190 B，因实值随推流变化）、brief 1,150,444 B、summary 124 B；
  JSON 字段/顺序/值不变（逐字节单测保证）；
- **判定：full 各项超过上一版本、brief 未改无稳定退化 → 保留并发布 v1.36.0**（回退条件未触发）。

## 3. 验证与发布

- 全量 Rust **399 passed, 0 failed**（测试函数数不变，扩展了时间格式用例）；Node 55 assertions；fmt/clippy
  `-D warnings`；`release_check.ps1 -Version 1.36.0` READY；
- 文档：AB_1_36_0_2026-12-30.md、RELEASE_NOTES_1_36_0.md、DELIVERY_1_36_0.md；README/CHANGELOG/docs index 更新；
- 版本 v1.36.0；tag/release `v1.36.0`；main 推送；测试后恢复 sysctl（4096/256/2/32768-60999）、清理 A/B 日志/进程与
  仓库 data/temp；基线 v1.35 二进制/example 保留 `/root/m7s-ab/`（重建后 SHA256 见 A/B 报告）。

## 4. 范围

- 仅 `time::write_rfc3339`（供 `/api/streams` full 的 `started` 字段使用）的 CPU 路径；brief、`/api/summary`、
  其他 API、数据面、WebRTC 未改；
- `rfc3339(ms) -> String` 保持原实现，其他调用者输出不变。
