# m7s-rs v1.33.0 Release Notes

日期：2026-12-19。本轮为 v1.32 `/api/streams` 直写序列化的**收尾优化**：消除 8K 次 `rfc3339` String 分配、
精确预分配响应缓冲避免 realloc+memcpy、缩短流表读锁持有时间（锁内仅克隆 Arc 引用，释放锁后再排序/序列化）。
响应 JSON **逐字节不变**，业务逻辑不变；隔离微基准再降 **32%/15%**（full/brief）。

## 1. 改动

1. `time::write_rfc3339(ms, &mut Vec<u8>)`：直接把带引号的 RFC3339 JSON 字符串写入响应缓冲；`write_json_to`
   的 `started` 改用该函数（原 `rfc3339(ms) -> String` 保留）。新增 1 项单测覆盖 0/1/正负时间戳/远未来/负 1 秒等。
2. `StreamManager::streams_json`：
   - 容量按实测 full **260 B/流**、brief **165 B/流** 预分配；8K 时 full 2.08 MB、brief 1.32 MB，不再触发
     2 倍扩容 realloc+memcpy；
   - 读锁内仅 `values().cloned()` 收集 `Vec<Arc<Stream>>` 后释放读锁，再排序/写字节；避免 v1.32 在 ~20 ms
     序列化期间持有读锁阻塞 `try_get_or_create/remove` 写锁。
3. `list()`/`brief_list()` 同样改为锁内克隆 Arc 引用、释放锁后构建 `Value`；排序/内容不变（MCP/旧调用者）。

**未改变**：HTTP 状态/响应头/JSON 字段集合/顺序/类型/值/排序/`code/data/brief/streams` 结构；其他 API/数据面未动。

## 2. 正确性

- `tests/stream_json_fast.rs` 2 项：空表/多流（特殊字符、config、keyframe、latency）full/brief 与旧 `json!`
  输出**逐字节相等**（包括新的 `started` writer）；
- 新增 `time::tests::write_rfc3339_matches_string_formatter`（6 个时间戳）→ 全量 **397 passed**（v1.32 396 + 1）；
- Node 55 assertions；fmt/clippy `-D warnings`；`release_check.ps1 -Version 1.33.0` → READY。

## 3. 性能实测（Kiri 4 vCPU / 10.9 GB，release 默认特性）

### 同进程 8,000 流微基准（`examples/stream_json_bench`，5 轮 best）
```text
old full  117.50 ms -> new full  13.64 ms (-88.4%, 8.6×)  bytes 2048031（相同）
old brief  51.83 ms -> new brief  7.54 ms (-85.4%, 6.9×)  bytes 1304044（相同）
# 对比 v1.32 的 new：full 20.10 → 13.64 ms (-32.1%)，brief 8.91 → 7.54 ms (-15.4%)
```

### 真实 8K 流 + 8K 观众 HTTP（`EXTREME_GROUPS=80 EXTREME_API_BENCH=1`，两次运行）
```text
v1.33 运行1：全部 80 组 100/100、0 失败/读错误、server_log_errors=0；peak_rss 689,776 KB；CPU 2,206 ticks；
            api_s 0.150 s；load 9.93
  /api/streams          58.73 / 100.73 / 206.10 ms
  /api/streams?brief=1  35.79 /  58.59 /  62.96 ms
  /api/summary           9.35 /   9.52 /   1.88 ms
v1.33 运行2（清理后重跑，load 15.34）：80 组全 100/100、0 错误；peak_rss 668,940 KB；CPU 2,087 ticks；api_s 0.133 s
  /api/streams          48.71 /  46.41 /  53.12 ms（中位 48.7）
  /api/streams?brief=1  52.17 /  49.90 /  36.00 ms（中位 49.9）
  /api/summary          11.64 /  12.86 /   3.91 ms
```
- **真实端点受机器负载影响大**（v1.32 当次 load 8.16；v1.33 两次 load 9.93/15.34；同轮 summary 也从
  2.6–11 ms 变为 3.9–12.9 ms）。v1.33 full 中位 48.7–100.7 ms、brief 49.9–58.6 ms，相对 v1.32 的 82.6/34.8 ms
  **未观察到稳定端到端提升或回归**；所有运行 80 组全量、0 失败/读错误/服务端错误；
- 隔离微基准确认序列化本身进一步提速（见上）；端到端剩余耗时主要为请求调度/socket 发送/动态状态读取，
  受系统负载影响；本版本不宣称端到端提速，v1.32 的 82.6/34.8 ms 作为 v1.32 历史实测保留。

## 4. 发布与文档

- 新增 OPTIMIZATION_1_33_0_2026-12-19.md、RELEASE_NOTES_1_33_0.md、DELIVERY_1_33_0.md；
  更新 README（v1.33、397 测试、当前版本/链接）、CHANGELOG、docs index；
- 版本 v1.33.0；tag/release `v1.33.0`；main 推送；测试后 sysctl 恢复（4096/256/2/32768-60999）并清理 Kiri 日志/进程与仓库 data/temp。

## 5. 后续

- 端到端 API 优化下一步若要做：流式/分块写响应（需改协议/客户端兼容，暂不做）或短期快照缓存（实时字段一致性风险，暂不做）；
- 本轮仅序列化相关 CPU/内存分配/锁持有优化，数据面与 WebRTC 功能不变（v1.29–v1.31 结论沿用）。
