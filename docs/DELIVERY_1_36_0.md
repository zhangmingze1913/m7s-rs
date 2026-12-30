# m7s-rs v1.36.0 交付说明（A/B 驱动：快速 RFC3339 时间直写）

日期：2026-12-30  
版本：`1.36.0` · tag / Release：`v1.36.0`  
上一版：[DELIVERY_1_35_0.md](DELIVERY_1_35_0.md)；A/B 报告：[AB_1_36_0_2026-12-30.md](AB_1_36_0_2026-12-30.md)、
[RELEASE_NOTES_1_36_0.md](RELEASE_NOTES_1_36_0.md)

## 1. 候选改动（业务逻辑/JSON 字节不变）

| 项 | 内容 | 验证 |
|---|---|---|
| RFC3339 快速写入 | `time::write_rfc3339(ms,&mut Vec<u8>)` 改为直接字节追加：正年份手工 4 位十进制（补零/超 4 位原样），月/日/时/分/秒 `push_two` 两位直写，拼接引号/`-`/`T`/`:`/`Z`；负年份回退 `{y:04}`；日期算法与 `rfc3339()` 不变 | 扩展 `time::tests::write_rfc3339_matches_string_formatter`：负年份边界、2100、闰日及 -5000..5000 步长997 扫描与 `serde_json::to_string(&rfc3339(ms))` 逐字节相等；`stream_json_fast` 2 项 full/brief 与旧 `json!` 逐字节相等 |
| 环境恢复 | Kiri WSL 被重置（Alpine3.24/4vCPU/3.9GB）；本轮装回 Rust1.96.1、build-base、bash、curl，并从 v1.35.0 源码重建基线二进制/example/压测 examples | 基线 SHA256：v1.35-m7s-rs `84dd4515…`、v1.35-stream_json_bench `54dc5197…`（完整值见 A/B 报告） |

## 2. A/B 结果（基线 v1.35.0 → 候选 v1.36.0，A-B-B-A）

**同进程 `/api/streams` 微基准（8K 合成流，5 轮 best 中位）**
```text
full : 基线 8.58 ms -> 候选 6.72 ms (-21.7%)
brief: 基线 3.44 ms -> 候选 3.40 ms (-1.2%，brief 未改属噪声)
字节：full 2,048,031 / brief 1,304,044（完全一致；每次断言 old/new 相等）
```

**真实 HTTP A/B（8,000 RTMP 流、无观众；4 次运行×12 样本=24/组）**
```text
/api/streams         A 中位 22.9 ms -> B 17.1 ms (-25.3%)；min 17.5->12.9；p95 42.1->21.0
/api/streams?brief=1 A 中位 15.3 ms -> B 13.3 ms (-13.1% 观察值；未改路径，B2 有 1 个97.9ms离群点)
/api/summary          A 1.8 -> B 1.5 ms（观察值/噪声，未改）
运行 full 中位：A1 21.7、B1 17.2、B2 17.0、A2 24.4；两个候选运行均低于两个基线运行
CPU ticks 增量：A1 +57、A2 +68（中位 62.5）vs B1 +50、B2 +53（中位 51.5），约 -17.6%（整轮辅助证据）
4 次运行均 streams=8000、server_log_errors=0；full 1,886,431 B 为主（A 有 1,886,190 的实值变化）、brief 1,150,444 B、summary 124 B
```

- **判定：full 各项超过上一版本、brief 未改无稳定退化 → 保留并发布 v1.36.0**（未触发回退条件）。

## 3. 测试与发布

- 全量 Rust **399 passed, 0 failed**（函数数不变，扩展时间格式用例）；Node **55 assertions**；fmt/clippy；
  `release_check -Version 1.36.0` → READY；
- 文档：AB_1_36_0_2026-12-30.md、RELEASE_NOTES_1_36_0.md、本文件；README（v1.36、A/B 行/链接/当前版本）、
  CHANGELOG、docs index 更新；
- 版本 v1.36.0；commit/tag `v1.36.0`；main 推送；GitHub Release；
- 测试后恢复 Kiri sysctl（4096/256/2/32768-60999）、清理 A/B 日志/进程与仓库 data/temp；基线 v1.35 二进制保留
  `/root/m7s-ab/v1.35-m7s-rs`、`v1.35-stream_json_bench` 供复测；A/B 原始数据保留 `/root/api_ab_results_v136.tsv`、
  `/root/api_ab_micro_v136.txt`。

## 4. 边界

- 仅 `time::write_rfc3339`（`/api/streams` full 的 `started` 字段）CPU 路径；brief、`/api/summary`、其他 API、
  数据面、WebRTC 未改；`rfc3339(ms) -> String` 保留原实现；
- 真实 HTTP A/B 为无观众 8K 流负载（隔离序列化/格式化差异）；有观众满负载端到端受机器负载影响大，未据此宣称提升；
- 2026-12-30 Kiri 环境为重置后的 3.9 GB 配置（Alpine 3.24、4 vCPU、Rust 1.96.1），与 v1.35 报告时的 10.9 GB
  环境不同，故两轮绝对值不可直接比较；本轮 A/B 两侧均在相同重建环境内运行。
