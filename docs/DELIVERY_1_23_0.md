# m7s-rs v1.23.0 交付说明（8K 流监控 API 优化）

日期：2026-12-18  
版本：`1.23.0`  
Tag / Release：`v1.23.0`  
基线：[DELIVERY_1_22_0.md](DELIVERY_1_22_0.md)、[THRESHOLD_1_22_0_2026-12-18.md](THRESHOLD_1_22_0_2026-12-18.md)

- 优化（源自 8K 流阈值）：
  - `StreamManager::stats()` 原子聚合；`/api/summary` 不再构建 8K 个 `Value`；`subscriber_count()` 直接读原子；
  - `GET /api/streams?brief=1` 精简 8 字段视图（默认响应不变）；`tests/stream_brief.rs` 3 项测试 → 全量 **379**；
  - `EXTREME_API_BENCH=1` 测量 3 个接口。
- 8K 流/8K 观众实测（80 组全 100/100、0 错误、峰值655,740 KB、fd8020、CPU2142）：
  - `/api/streams` 中位 398.5 ms / 1,614,431 B；
  - `?brief=1` 中位 **336.6 ms（-15.5%）** / **1,038,444 B（-35.7%）**；
  - `/api/summary` 中位 **20.53 ms（~19× 快）** / 125 B（旧实现同 `list()` ~0.4 s 量级）。
- 验证：Rust **379 passed**；Node **44 assertions**；fmt/clippy；`release_check.ps1 -Version 1.23.0` → READY。
- 交付物：`main` @ `v1.23.0`、tag `v1.23.0`、GitHub Release、`docs/OPTIMIZATION_1_23_0_2026-12-18.md`。
