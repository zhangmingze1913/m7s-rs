# m7s-rs v1.23.0 Release Notes

发布日期：2026-12-18。基于 8K 流阈值结果的监控 API 优化（`/api/summary` 原子聚合 + `/api/streams?brief=1`）。

## 1. 问题（来自 v1.22 阈值测试）

- 8,000 流 + 8,000 观众时 `GET /api/streams` 约 247 ms（响应 1.61 MB）；
- `GET /api/summary` 仅为求 `streams/subscribers/bytes`，旧实现也调用 `list()` 构建 8K 个完整 JSON Value 再遍历；
- `subscriber_count()` 也逐流 `s.json()`。

## 2. 代码改动

- `src/stream.rs`
  - 新增 `StreamManager::stats() -> (stream_count, subscribers, bytes)`：单次读锁 + 原子 load，**零 JSON Value 构建**；
  - `subscriber_count()` 改为直接读原子；
  - 新增 `Stream::brief_json()` / `StreamManager::brief_list()`：8 字段精简视图
    （`key/app/name/subscribers/bytes/video_codec/audio_codec/cached_tags`，不含 latency/started），按 key 排序；
- `src/http.rs`
  - `/api/summary` 改用 `stats()`（响应字段/格式不变）；
  - `/api/streams?brief=1`（兼容 `brief=true`/`lite=1`/`lite=true`）返回精简列表 + `"brief":true`；
  - **默认 `/api/streams` 响应不变**；
- `tests/stream_brief.rs` 新增 3 项测试（精简字段/排序、身份与计数、stats/subscriber_count 与 list 一致）
  → 全量测试 **379 passed**；
- `tools/extreme_streams_kiri.sh` 新增 `EXTREME_API_BENCH=1`：对 `/api/streams`、`?brief=1`、`/api/summary`
  各 3 次计时+响应大小。

## 3. 实测（8,000 流 + 8,000 观众，同一轮压测内）

80 组全 100/100、0 错误；RSS 峰值 655,740 KB、fd 8,020、CPU 2,142 ticks、load≈10.9（80 个 push 客户端仍在推流）。

| 接口 | 3 次耗时（ms） | 中位 | 响应大小 | 说明 |
|---|---|---:|---:|---|
| `GET /api/streams` | 316.6 / 514.1 / 398.5 | 398.5 ms | 1,614,431 B | 默认完整（不变） |
| `GET /api/streams?brief=1` | 402.3 / 336.6 / 248.4 | **336.6 ms（-15.5%）** | **1,038,444 B（-35.7%）** | 精简 8 字段 |
| `GET /api/summary` | **2.39** / 20.53 / 35.27 | **20.53 ms（~19× 快）** | 125 B | 新 `stats()` 聚合；旧实现走 `list()` ~0.4 s 量级 |

- 建议：仅需总数/订阅/字节用 `/api/summary`；逐流精简监控用 `?brief=1`；全字段兼容用默认 `/api/streams`；
- 8K 流仍 100% 成功、0 错误；数据面无改动，性能结果/阈值继续适用。

## 4. 验证与文档

- 新增 3 测试；Rust 全量 **379 passed, 0 failed**；fmt/clippy `-D warnings`；Node 44 assertions；
- `release_check.ps1 -Version 1.23.0` → READY；
- 新增 `docs/OPTIMIZATION_1_23_0_2026-12-18.md`、`docs/RELEASE_NOTES_1_23_0.md`、`docs/DELIVERY_1_23_0.md`；
  更新 `THRESHOLD_1_22_0`（优化后结果）、README（API/测试数）、CHANGELOG、docs 索引。

## 5. 已知限制（不变）

- WHEP 每次连接 ~15 s（WHEP 方向特定；适配层 30 s 超时）；
- 共置 50K 饱和/60K 失败；100K 需 ≥2 台独立压测机；高码率扇出本机 ~9.5 Gbps；8K 流全量 `/api/streams` 仍 ~0.4 s（用 summary/brief 优化）；
- Opus→AAC、独立 IDR、jemalloc、真实物理摄像头/多浏览器、GB28181/ONVIF 真机、`tcpdump` 501 等。
