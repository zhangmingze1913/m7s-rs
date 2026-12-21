# m7s-rs v1.35.0 交付说明（A/B 驱动：BTreeMap 有序流表 + p99 O(n) 选择）

日期：2026-12-21  
版本：`1.35.0` · tag / Release：`v1.35.0`  
上一版：[DELIVERY_1_34_0.md](DELIVERY_1_34_0.md)；A/B 报告：[AB_1_35_0_2026-12-21.md](AB_1_35_0_2026-12-21.md)、
[RELEASE_NOTES_1_35_0.md](RELEASE_NOTES_1_35_0.md)

## 1. 候选改动（业务逻辑/JSON 字节不变）

| 项 | 内容 | 验证 |
|---|---|---|
| 有序流表 | `StreamManager::streams` 由 `HashMap` 改为 `BTreeMap`；`streams_json()/list()/brief_list()` 直接 `values()` 顺序（已按 key 字典序），删除每次 8K 流 `sort_unstable_by`（约 10 万次字符串比较/次） | `stream_json_fast` 2 tests full/brief 与旧 `json!` 逐字节相等；真实 HTTP A/B |
| p99 选择算法 | `LatencySamples::p99()` 用 thread-local `RefCell<Vec<u32>>` 复用缓冲 + `select_nth_unstable(idx)` 取代每流分配 Vec + `sort_unstable`；过滤零值、`len`、`idx=(len*99/100).min(len-1)` 不变，结果与旧排序法逐值相同；记录路径不变 | 新增 `latency_tests::select_p99_matches_full_sort_reference`（0/1/2/5/64/100/257/1000/4096/5000，零值/重复值）；`examples/p99_bench` 每档断言 equal |
| 工具 | 新增 `examples/p99_bench.rs`；沿用 `api_ab_micro_kiri.sh`/`api_ab_kiri.sh`（`AB_BENCH_A`/`AB_BIN_A` 指向 v1.34 基线） | p99/微基准/HTTP A-B-B-A 均执行 |
| 基线 | `/root/m7s-ab/v1.34-m7s-rs` SHA256 `263cebcc…`；`v1.34-stream_json_bench` SHA256 `015a5308…` | 文档记录 |

## 2. A/B 结果（基线 v1.34.0 → 候选 v1.35.0，A-B-B-A）

**p99 算法（`examples/p99_bench`，8,000 流，毫秒）**
```text
样本/流    旧(分配+全排序)  新(复用缓冲+select_nth)   新vs旧
   2          0.41            0.14                  -65.8%
  64         10.51            1.69                  -84.0%
 256         35.20            8.99                  -74.5%
1024        147.93           35.86                  -75.8%
4096        621.17          138.65                  -77.7%
```

**同进程 `/api/streams` 微基准（8K 合成流，5 轮 best，中位）**
```text
full : 基线 13.64 ms -> 候选  8.75 ms (-35.8%)
brief: 基线  6.75 ms -> 候选  3.57 ms (-47.1%)
字节：full 2,048,031 / brief 1,304,044（完全一致）
```

**真实 HTTP A/B（8,000 RTMP 流、无观众；4 次运行×12 样本=24/组）**
```text
/api/streams         A 中位 36.8 ms -> B 30.7 ms (-16.6%)；min 29.6->20.0；p95 68.5->51.5
/api/streams?brief=1 A 中位 28.5 ms -> B 15.4 ms (-46.0%)；min 18.4->8.8；p95 46.7->37.6
/api/summary          A 2.6 -> B 1.7 ms（仅因 stats() 随 BTreeMap 迭代；观察值，含 curl 开销）
运行中位：A1 36.5/34.7、B1 33.0/14.2、B2 26.7/17.7、A2 37.9/21.5（full/brief）
4 次运行均 streams=8000、server_log_errors=0；响应大小 full 1,886,431 B（B1 首采样 1,886,188 时仍在收敛）、
brief 1,150,444 B、summary 124 B；JSON 字段/顺序/值与基线一致
```

- **判定：各项超过上一版本、无稳定退化 → 保留并发布 v1.35.0**（若退化则回退，本轮未触发）。

## 3. 测试与发布

- 新增 `stream::latency_tests::select_p99_matches_full_sort_reference` → 全量 Rust **399 passed, 0 failed**；
  Node **55 assertions**；fmt/clippy；`release_check -Version 1.35.0` → READY；
- 文档：AB_1_35_0_2026-12-21.md、RELEASE_NOTES_1_35_0.md、本文件；README（v1.35、399 测试、A/B 行/链接/当前版本）、
  CHANGELOG、docs index 更新；
- 版本 v1.35.0；commit/tag `v1.35.0`；main 推送；GitHub Release；
- 测试后恢复 Kiri sysctl（4096/256/2/32768-60999）、清理 A/B 日志/进程与仓库 data/temp；保留 `/root/m7s-ab/v1.34-*` 基线供复测。

## 4. 边界

- 仅 `/api/streams` full/brief、`list()/brief_list()` 与 `/api/summary` 流表迭代路径；`LatencySamples::record()`、
  其他 API、数据面、WebRTC 未改；
- `BTreeMap` 查找/插入变为 O(log n)（8K 流约 13 次比较）；本轮 8K 建流/推流/API 全量运行无回归迹象。
