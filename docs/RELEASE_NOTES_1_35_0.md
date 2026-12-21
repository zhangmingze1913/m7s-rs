# m7s-rs v1.35.0 Release Notes

日期：2026-12-21。本轮为 **A/B 驱动算法优化**：
1. `StreamManager` 流表从 `HashMap` 改为 **`BTreeMap`**，迭代天然按 key 有序，`/api/streams`（full/brief）、
   `list()/brief_list()` 去掉每次 8K 流的排序；
2. `LatencySamples::p99()` 改为 **线程本地复用缓冲 + `select_nth_unstable`**（O(n) 平均）替代每流分配 + 全排序；
   返回值与旧排序法逐值相同。
通过 p99 算法 A/B、同进程微基准 A/B、真实 HTTP A/B（基线 v1.34 vs 候选 v1.35，A-B-B-A），候选各项均改善、
无稳定退化 → **保留并发布 v1.35.0**。业务逻辑/JSON 输出字节不变。

## 1. 改动

- `src/stream.rs`：
  - `use std::collections::{BTreeMap, HashMap}`；`StreamManager::streams: RwLock<BTreeMap<String, Arc<Stream>>>`；
    `new()` 用 `BTreeMap::new()`；`streams_json/list/brief_list` 直接按 `values()` 顺序克隆，删除
    `sort_unstable_by(|a,b| a.key.cmp(&b.key))`（保留 key 字典序输出，BTreeMap 迭代即该顺序）；
  - `LatencySamples::p99()`：`thread_local! RefCell<Vec<u32>>` 复用（clear 后 extend 正值），
    `select_nth_unstable((len*99/100).min(len-1))`；`record()`、容量 4096、`len()`、过滤 0 值、索引公式均不变；
    线程本地缓冲每线程最多保留 ~16 KiB；
- `examples/p99_bench.rs`：旧（分配+sort_unstable）vs 新（复用缓冲+select_nth）同进程 A/B，8,000 流 ×5 档样本数，
  每档断言结果相等；
- 新增单测 `stream::latency_tests::select_p99_matches_full_sort_reference`（n=0/1/2/5/64/100/257/1000/4096/5000，
  含零值、重复值）；
- A/B 工具沿用 `tools/api_ab_micro_kiri.sh` / `tools/api_ab_kiri.sh`（通过 `AB_BENCH_A` / `AB_BIN_A` 指定基线）。

## 2. A/B 结果摘要（详见 AB_1_35_0_2026-12-21.md）

**p99 算法**（8,000 流，毫秒，旧→新）：每流 2 样本 0.41→0.14（-65.8%）；64 样本 10.51→1.69（-84.0%）；
256 35.20→8.99（-74.5%）；1024 147.93→35.86（-75.8%）；4096 621.17→138.65（-77.7%）。

**同进程 `/api/streams` 微基准**（基线 v1.34 example vs 候选 v1.35 example，各 2 次 A-B-B-A，5 轮 best）：

| | new full | new brief |
|---|---|---|
| 基线中位 | 13.64 ms | 6.75 ms |
| 候选中位 | **8.75 ms** | **3.57 ms** |
| B vs A | **-35.8%** | **-47.1%** |

字节数一致：full 2,048,031、brief 1,304,044。

**真实 HTTP A/B**（8,000 RTMP 流、无观众；4 次运行×12 样本=24/组，A-B-B-A）：

| 端点 | A 中位 | B 中位 | B vs A | A min→B min | A p95→B p95 |
|---|---|---|---|---|---|
| `/api/streams` | 36.8 ms | **30.7 ms** | **-16.6%** | 29.6→20.0 | 68.5→51.5 |
| `?brief=1` | 28.5 ms | **15.4 ms** | **-46.0%** | 18.4→8.8 | 46.7→37.6 |
| `/api/summary`（仅随 BTreeMap 迭代） | 2.6 ms | 1.7 ms | -35%（观察值，含 curl 开销） | 1.5→0.9 | 10.3→7.1 |

- 每次运行均 `streams=8000`、`server_log_errors=0`；两个候选运行的 full/brief 中位均低于两个基线运行；
- 响应大小：full 1,886,431 B（B1 首次采样 1,886,188 B 时流仍在收敛，之后稳定）、brief 1,150,444 B、summary 124 B；
  JSON 字段/顺序/值与基线一致；
- **判定：各项超过上一版本，保留发布**；回退条件未触发。

## 3. 验证与发布

- 全量 Rust **399 passed**（v1.34 398 + 1 `latency_tests`）；Node 55 assertions；fmt/clippy `-D warnings`；
  `release_check.ps1 -Version 1.35.0` READY；
- 文档：AB_1_35_0_2026-12-21.md、RELEASE_NOTES_1_35_0.md、DELIVERY_1_35_0.md；README/CHANGELOG/docs index 更新；
- 版本 v1.35.0；tag/release `v1.35.0`；main 推送；测试后恢复 sysctl（4096/256/2/32768-60999）、清理 A/B 日志/进程与仓库 data/temp；
  基线二进制保留 Kiri `/root/m7s-ab/v1.34-m7s-rs`、`v1.34-stream_json_bench`（SHA256 见 A/B 报告）。

## 4. 范围

- 仅 `/api/streams` full/brief 与 `list()/brief_list()`、`/api/summary` 中 `stats()` 的流表迭代路径受益；
  `LatencySamples::record()`、`/api/summary` 原子聚合语义、其他 API/数据面/WebRTC 功能未改；
- 流表 `get/insert/remove` 由 O(1) 变 O(log n)（8K 流约 13 次比较）；本轮 8K 创建/推流/API 全量运行无回归迹象。
