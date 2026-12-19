# m7s-rs v1.32.0 交付说明（`/api/streams` 直写序列化优化）

日期：2026-12-19  
版本：`1.32.0` · tag / Release：`v1.32.0`  
上一版：[DELIVERY_1_31_0.md](DELIVERY_1_31_0.md)；详细报告：[OPTIMIZATION_1_32_0_2026-12-19.md](OPTIMIZATION_1_32_0_2026-12-19.md)、
[RELEASE_NOTES_1_32_0.md](RELEASE_NOTES_1_32_0.md)

## 1. 改动（业务逻辑/响应字节不变）

| 项 | 内容 | 验证 |
|---|---|---|
| 直写流对象 | `Stream::write_json_to(out, brief)`：按旧 `json!` 字母序直接写 JSON 字节；字符串 `serde_json::to_writer` 转义、数字 `write!`；避免每流 Value/BTreeMap/多次原子读 | 逐字节等于旧序列化（`tests/stream_json_fast.rs` 2 tests） |
| 流表直写 | `StreamManager::streams_json(brief)`：一次读锁、`Vec<&Arc<Stream>>` 按 `key` 排序、预分配拼接完整响应 body | 空表/多流（特殊字符/config/keyframe/latency）full+brief 字节相等 |
| codec 读取 | `codec_names()` 一次 configs 锁 + `&'static str`；`video_codec/audio_codec` 保持签名；`json()/brief_json()` 复用并借用 key | 全量测试 396 passed |
| HTTP 响应 | `/api/streams` 改用 `respond_bytes(... "application/json", &bytes)`（状态/头部/Connection 同旧） | 真实 8K API 基准 |
| 排序 | `list()/brief_list()` 也改为先按 `Stream.key` 排序引用再构建 Value（供 MCP 等） | 排序与原实现一致 |
| 工具 | `examples/stream_json_bench.rs` 同进程旧/新微基准 | -83.4%/-84.1% |

## 2. 性能

### 同进程 8,000 流（5 轮 best）
```text
old full  121.20 ms -> new full  20.10 ms (-83.4%, ~6.0×)  bytes 2048031（相同）
old brief  56.09 ms -> new brief  8.91 ms (-84.1%, ~6.3×)  bytes 1304044（相同）
```

### 真实 8K 流 + 8K 观众 HTTP（`EXTREME_GROUPS=80 EXTREME_API_BENCH=1`）
```text
80 组全部 100/100、failed 0、read_errors 0、server_log_errors 0
server_rss_kb 288048->650548、cpu_ticks_delta=2021、fds=8020、api_s=0.130279、load=8.16、peak_rss_kb=664668
/api/streams         82.59 / 61.58 / 122.39 ms（中位 82.6 ms；v1.23 398.5 ms → 4.8×）
/api/streams?brief=1 33.23 / 34.82 / 35.21 ms（中位 34.8 ms；v1.23 336.6 ms → 9.7×）
/api/summary         2.62 / 11.00 / 4.49 ms（125 B）
```
- 8K 峰值 RSS 664,668 KB（v1.26 688,208，-3.4%）、CPU 2,021 ticks（2,252，-10.3%）、fd 8,020；
- 响应大小 full 1,894,431 B / brief 1,158,444 B（较 v1.23 多出 v1.24 新增 IDR 字段）；字段集合/语义不变；
- 与旧实现输出**逐字节相同**已由单测保证；HTTP 状态/头部一致。

## 3. 测试与发布

- 新增 `tests/stream_json_fast.rs`（2）→ 全量 **396 passed, 0 failed**；Node 55 assertions；fmt/clippy；`release_check -Version 1.32.0` READY；
- 文档：OPTIMIZATION_1_32_0_2026-12-19.md、RELEASE_NOTES_1_32_0.md、本文件；README/CHANGELOG/docs index 更新；
- 版本 v1.32.0；commit/tag `v1.32.0`；main 推送；GitHub Release；
- 测试后恢复 Kiri sysctl（4096/256/2/32768-60999）并清理日志/进程与仓库 data/temp。

## 4. 评估

- 仅序列化 CPU/内存分配优化，未改数据面/其他 API/业务逻辑；30K/50K/60K/24K 容量与 WebRTC 功能沿用 v1.29–v1.31；
- 后续可选：`started` 直接写入缓冲（当前每流 1 次 rfc3339 String）；流表快照缓存暂不做（实时字段一致性风险）。
