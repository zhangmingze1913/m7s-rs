# m7s-rs v1.38.0 Release Notes

日期：2026-12-30。本轮为 **A/B 驱动 IO/内存分配优化**：`/api/streams` 响应 buffer 复用池，避免每请求分配/释放
约 2 MB（full）或 1.2 MB（brief）的 Vec。Windows 实体机原生真实 HTTP A/B 两轮确认 full 显著改善、较大样本 brief
改善、summary 不变；**保留并发布 v1.38.0**（v1.37 原子 codec 缓存候选已拒绝回退，未发布）。业务逻辑/JSON 字节不变。

## 1. 改动

- `src/stream.rs`：
  - 新增 `StreamManager::streams_json_into(brief, &mut Vec<u8>)`：`out.clear()` 后与 `streams_json` 相同逻辑写入
    （BTreeMap 有序、260/165 B/流预分配下限、直接字节序列化）；已足够容量时不 realloc；
  - `streams_json(brief) -> Vec<u8>` 保留为 `Vec::new()` + `streams_json_into` 的包装（测试/旧调用不变）；
- `src/http.rs` `/api/streams`：
  - 新增全局响应用缓冲池 `STREAMS_JSON_BUFFERS: OnceLock<Mutex<Vec<Vec<u8>>>>`，最多保留 4 个容量 ≤4 MB 的 Vec；
  - `take_streams_json_buffer()` 取缓冲、`streams_json_into` 写入、`respond_bytes` 发送后 `put_streams_json_buffer()`
    归还（发送失败路径同样归还）；每请求不再分配/释放约 2 MB/1.2 MB 响应 Vec；
  - 池只缓存已分配容量，不缓存响应内容（每次 `out.clear()` 重写，数据实时性不变）；
- 测试：`tests/stream_json_fast.rs` 增加复用脏 buffer（3 MB `b'x'`）后 full/brief 与旧 `json!` 序列化**逐字节相等**、
  容量保持检查（测试函数数不变）；新增 `examples/stream_json_reuse_bench.rs`（fresh vs reuse 微基准）；
- 版本号 1.38.0（跳过已拒绝的 1.37 候选；v1.37 无 tag/Release、代码已回退）。

## 2. Windows 实体机 A/B 结果（详见 AB_1_38_0_2026-12-30.md）

环境：Intel i5-4210M，2 核/4 逻辑线程，12 GB RAM，Windows 原生（**不使用 WSL/Kiri**），Rust 1.94.1 MSVC；
8,000 RTMP 流、无观众，A-B-B-A 各 2 次（`tools/api_ab_windows.ps1`）；基线 v1.36 release，候选 v1.38 增量 9m32s。

**同进程复用微基准**（`examples/stream_json_reuse_bench`，8K 流，5 轮 best）：
```text
full : fresh 5.31 ms -> reuse 4.97 ms (-6.4%)  bytes 2,048,031（相同）
brief: fresh 2.98 ms -> reuse 2.77 ms (-7.3%)  bytes 1,304,044（相同）
```

**真实 HTTP A/B 第一轮（`-Iters 12`，24 样本/组）**
```text
/api/streams          A 中位 16.6 ms -> B 13.0 ms (-21.7%)；A p95 27.3 -> B 36.8
/api/streams?brief=1  A 10.5 ms -> B 12.6 ms（+20%，疑噪声；40 样本复测改善）
/api/summary（未改）   A 2.3 -> B 2.8 ms（噪声）
运行 full 中位：A1 18.1 / A2 15.0；B1 13.7 / B2 12.5
streams=7984/7980/7983/7982，server_log_errors=0
```

**真实 HTTP A/B 第二轮确认（`-Iters 40`，80 样本/组）**
```text
/api/streams          A 中位 16.7 ms -> B 13.5 ms (-19.2%)；min 6.8->7.2；p95 34.2->27.5
/api/streams?brief=1  A 12.7 ms -> B 11.0 ms (-13.4%)；min 6.6->4.9；p95 28.9->27.9
/api/summary（未改）   A 2.7 -> B 2.7 ms (0%)
运行 full 中位：A1 17.9 / A2 16.3；B1 15.3 / B2 12.9
运行 brief 中位：A1 13.4 / A2 11.3；B1 11.3 / B2 10.0
streams=7978/7971/7989/7971，server_log_errors=0；RSS ~707–722 MB
```
- 两轮 full 均明显改善（-21.7%、-19.2%），两个候选运行均优于两个基线运行；较大样本的 brief 确认改善（-13.4%），
  首轮 brief 偏高属噪声；summary 未改且不变；响应字节由复用测试断言与旧实现相同；
- **判定：达到/超过上一版本性能，保留并发布 v1.38.0**；v1.37 候选维持回退/拒绝状态。

## 3. 验证与发布

- Rust 全量 **399 passed, 0 failed**（测试函数数不变，扩展了复用 buffer 断言）；Node 55 assertions；fmt/clippy；
  `release_check.ps1 -Version 1.38.0` READY；
- 文档：AB_1_38_0_2026-12-30.md、RELEASE_NOTES_1_38_0.md、DELIVERY_1_38_0.md；README/CHANGELOG/docs index 更新
  （保留 v1.37 拒绝记录）；
- 版本 v1.38.0；tag/release `v1.38.0`；main 推送；测试后停止所有 Windows 压测/服务进程；基线 v1.36 二进制保留
  `target/release/ab-baseline/`，原始结果保留 `target/release/ab-windows-results-v138b.tsv`、`ab-win-run-v138*.txt`。

## 4. 范围与边界

- 仅 `/api/streams`（full/brief）响应缓冲的分配/复用路径；`/api/summary` 和其他 API、数据面、WebRTC 未改；
- 缓冲池最多保留 4 个、每缓冲容量 ≤4 MB（约 8 MB 上限），内容不缓存；高并发同时请求会各自持有缓冲，池只减少重复分配；
- 测试全部在 Windows 实体机原生进程运行（未使用 WSL/Kiri）；Windows 8K RTMP 推流实际约 7,970–7,990 流/8,000
  （少量推流连接未建立，两侧一致），`server_log_errors=0`。
