# m7s-rs v1.34.0 交付说明（A/B 驱动：`/api/streams` 快速 JSON 追加）

日期：2026-12-21  
版本：`1.34.0` · tag / Release：`v1.34.0`  
上一版：[DELIVERY_1_33_0.md](DELIVERY_1_33_0.md)；A/B 报告：[AB_1_34_0_2026-12-21.md](AB_1_34_0_2026-12-21.md)、
[RELEASE_NOTES_1_34_0.md](RELEASE_NOTES_1_34_0.md)

## 1. 候选改动（业务逻辑/响应字节不变）

| 项 | 内容 | 验证 |
|---|---|---|
| JSON 字符串快速追加 | `Stream::push_json_str`：不含 `"`/`\`/控制字节直接 `"`+UTF-8+`"`（与 serde_json 默认输出一致）；否则回退 `serde_json::to_writer` | 特殊字符测试（引号/反斜杠/换行/制表/`\x01`/中文/`<&>`）逐字节相等 |
| 整数快速追加 | `Stream::push_u64` 手工十进制（替换 `write!`；完整流对象 7 个整数字段，8K 约 56K 次 fmt） | 新增单测 0/9/10/99/100/999/1000/65535/65536/u64::MAX-1/u64::MAX 等与 `to_string()` 相等；70,001 字节大整数覆盖 |
| A/B 工具 | `tools/api_ab_micro_kiri.sh`（同进程 A-B-B-A 微基准）、`tools/api_ab_kiri.sh`（真实 HTTP 8K 流 A-B-B-A，12 次/端点/运行） | 已执行并保留数据 `/root/api_ab_micro.txt`、`/root/api_ab_results.tsv` |

## 2. A/B 结论（基线 v1.33.0 → 候选 v1.34.0）

- **同进程 8K 流微基准**（各 2 次 A-B-B-A，5 轮 best，中位）：full 20.46→**15.83 ms（-22.6%）**；
  brief 9.75→**7.92 ms（-18.7%）**；字节 full 2,048,031 / brief 1,304,044 一致；
- **真实 HTTP A/B**（8K RTMP 流、无观众，4 次运行×12 样本，合并 24 样本）：
  - `/api/streams`：36.5→**35.9 ms（-1.6%）**，min 30.8→23.5，p95 66.0→64.6；
  - `?brief=1`：31.5→**28.6 ms（-9.2%）**，min 19.2→16.1，p95 54.3→44.0；两次候选 brief 中位（28.6/26.2）均低于两次基线（31.1/32.0）；
  - `/api/summary`（未改）：3.2 vs 3.1 ms（噪声）；
  - 4 次运行全部 `streams=8000`、`server_log_errors=0`，响应大小 A/B 完全一致（full 1,886,431 B / brief 1,150,444 B / summary 124 B）；
- **判定**：候选未出现稳定退化、微基准与真实 brief 指标提升 → 保留并发布。未触发“达不到上一版本直接回退”条件。

## 3. 测试与发布

- 新增 `stream::json_number_tests::push_u64_matches_decimal_display`（1），扩展 `stream_json_fast` 的边界数据 →
  全量 Rust **398 passed, 0 failed**；Node 55 assertions；fmt/clippy；`release_check -Version 1.34.0` READY；
- 文档：AB_1_34_0_2026-12-21.md、RELEASE_NOTES_1_34_0.md、本文件；README（v1.34、398 测试、A/B 行/链接/当前版本）、
  CHANGELOG、docs index 更新；
- 版本 v1.34.0；commit/tag `v1.34.0`；main 推送；GitHub Release；
- 测试后恢复 Kiri sysctl（4096/256/2/32768-60999）、清理 A/B 日志/推流进程与仓库 data/temp；基线二进制保留 `/root/m7s-ab/`
  （v1.33-m7s-rs SHA256 `e884dd3b…`、v1.33-stream_json_bench SHA256 `41a8bbe9…`）供复测。

## 4. 边界

- 仅 `/api/streams` 序列化 CPU 路径；/api/summary 未改（差异为噪声）；数据面/其他 API/WebRTC 未改。
- 真实 HTTP A/B 为无观众 8K 流负载（隔离序列化差异）；有观众满负载端到端受机器负载影响大，本轮未据此宣称提升。
