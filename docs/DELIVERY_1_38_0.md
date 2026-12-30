# m7s-rs v1.38.0 交付说明（A/B 驱动：`/api/streams` 响应缓冲复用池）

日期：2026-12-30  
版本：`1.38.0` · tag / Release：`v1.38.0`  
上一版：[DELIVERY_1_36_0.md](DELIVERY_1_36_0.md)；A/B 报告：[AB_1_38_0_2026-12-30.md](AB_1_38_0_2026-12-30.md)、
[RELEASE_NOTES_1_38_0.md](RELEASE_NOTES_1_38_0.md)  
（v1.37 候选被拒绝并回退，无发布：见 [AB_1_37_0_2026-12-30_REJECTED.md](AB_1_37_0_2026-12-30_REJECTED.md)）

## 1. 候选改动（业务逻辑/JSON 字节不变）

| 项 | 内容 | 验证 |
|---|---|---|
| 响应缓冲复用 | `StreamManager::streams_json_into(brief,&mut Vec<u8>)` 清空并写入调用方 buffer（输出同 `streams_json`，保留容量）；`streams_json` 保持包装 | 复用脏 3 MB buffer 后 full/brief 与旧 `json!` 逐字节相等、容量保持 |
| HTTP 缓冲池 | `src/http.rs` 全局池最多 4 个、每个容量 ≤4 MB 的 Vec：`take_streams_json_buffer` → `streams_json_into` → `respond_bytes` → `put_streams_json_buffer`（失败也归还）；每请求省去约 2 MB/1.2 MB Vec 分配/释放 | 池不缓存内容（每次 clear 重写）；Windows 实体机 HTTP A/B |
| 基准 | 新增 `examples/stream_json_reuse_bench.rs`：fresh vs reuse 同进程微基准 | full -6.4%、brief -7.3%，字节相等 |

## 2. Windows 实体机 A/B（最终验收，不使用 WSL/Kiri）

环境：Intel i5-4210M，2 核/4 逻辑线程，12 GB RAM，Windows 原生，Rust 1.94.1 MSVC；8,000 条 RTMP 推流、无观众，
A-B-B-A 各 2 次（`tools/api_ab_windows.ps1`）；基线 v1.36 release 16m33s，候选增量 9m32s。

**同进程复用微基准（8K 流，5 轮 best）**
```text
full : fresh 5.31 ms -> reuse 4.97 ms (-6.4%)  bytes 2,048,031（相同）
brief: fresh 2.98 ms -> reuse 2.77 ms (-7.3%)  bytes 1,304,044（相同）
```

**真实 HTTP A/B 第一轮（-Iters 12，24 样本/组）**
```text
/api/streams          A 16.6 -> B 13.0 ms (-21.7%)；p95 27.3 -> 36.8
/api/streams?brief=1  A 10.5 -> B 12.6 ms（+20%，噪声，40 样本复测为改善）
/api/summary（未改）   A 2.3 -> B 2.8 ms（噪声）
运行 full 中位：A1 18.1 / A2 15.0；B1 13.7 / B2 12.5；streams=7984/7980/7983/7982；server_log_errors=0
```

**真实 HTTP A/B 第二轮确认（-Iters 40，80 样本/组）**
```text
/api/streams          A 16.7 -> B 13.5 ms (-19.2%)；min 6.8->7.2；p95 34.2->27.5
/api/streams?brief=1  A 12.7 -> B 11.0 ms (-13.4%)；min 6.6->4.9；p95 28.9->27.9
/api/summary（未改）   A 2.7 -> B 2.7 ms (0%)
运行 full 中位：A1 17.9 / A2 16.3；B1 15.3 / B2 12.9
运行 brief 中位：A1 13.4 / A2 11.3；B1 11.3 / B2 10.0
streams=7978/7971/7989/7971；server_log_errors=0；RSS ~707–722 MB
```
- 两轮 full 均改善（-21.7%、-19.2%），两个候选运行均低于两个基线运行；第二轮较大样本 brief 改善 -13.4%，
  首轮 brief 偏高属噪声；summary 未改且不变；响应字节与旧实现相同；
- **判定：达标，保留并发布 v1.38.0**（v1.37 候选已拒绝/回退，无发布）。

## 3. 测试与发布

- Rust 全量 **399 passed, 0 failed**（测试函数数不变，扩展复用 buffer 断言）；Node **55 assertions**；fmt/clippy；
  `release_check -Version 1.38.0` → READY；
- 文档：AB_1_38_0_2026-12-30.md、RELEASE_NOTES_1_38_0.md、本文件；README（v1.38、A/B 行/链接/当前版本）、
  CHANGELOG、docs index 更新；v1.37 拒绝报告保留；
- 版本 v1.38.0；commit/tag `v1.38.0`；main 推送；GitHub Release；
- 测试后停止所有 Windows 压测/服务进程；基线 `target/release/ab-baseline/v1.36-m7s-rs.exe` 与结果
  `target/release/ab-windows-results-v138b.tsv`、`ab-win-run-v138.txt`/`v138b.txt` 保留供复测（构建产物未跟踪）。

## 4. 边界

- 仅 `/api/streams` full/brief 响应缓冲复用；`/api/summary`、其他 API、数据面、WebRTC 未改；
- 缓冲池上限 4×4 MB（约 8 MB），只复用容量、不缓存内容；并发请求各自持有缓冲，池只减少重复分配；
- Windows 8K 推流实际约 7,970–7,990 条/8,000（少量推流连接未建立，A/B 两侧一致），`server_log_errors=0`；
- 所有本轮测试均为 Windows 实体机原生进程（未使用 WSL/Kiri）。
