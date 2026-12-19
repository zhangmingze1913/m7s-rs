# m7s-rs v1.32.0 Release Notes

日期：2026-12-19。本轮聚焦 **CPU/内存分配优化**：`/api/streams`（默认完整流表与 `?brief=1`）改为**直接字节序列化**，
8K 流下默认接口约 **4.8×**、brief 约 **9.7×** 加速，响应 JSON **逐字节不变**（2 项新测试校验），业务逻辑不变。

## 1. 优化内容

- `Stream::codec_names()`：一次 `configs` 读锁得到视频/音频 codec（`&'static str`，无 String 分配），
  `video_codec()/audio_codec()` 保持原签名；`json()/brief_json()` 复用，并借用 `self.key.as_str()`；
- `Stream::write_json_to(out, brief)`：直接写 JSON 字节；字段顺序与旧 `json!`（serde_json BTreeMap 字母序）一致；
  字符串用 `serde_json::to_writer` 转义、数字 `write!`；避免每流 `Value` 树/BTreeMap/多次原子加载；
- `StreamManager::streams_json(brief)`：一次读锁收集 `&Arc<Stream>`，按 `Stream.key` 稳定排序（`sort_unstable_by`），
  预分配并拼接 `{"code":0,"data":{"streams":[...]}}` / `{"code":0,"data":{"brief":true,"streams":[...]}}`；
- `src/http.rs` `/api/streams`：改为 `respond_bytes(&mut socket, 200, "application/json", &bytes)`（状态/响应头/
  Connection close 与旧 `respond_json` 相同）；
- `StreamManager::list()/brief_list()`：也改为先按 `Stream.key` 排序引用再构建 `Value`（供 MCP 等旧调用者），
  排序结果不变。
- 新增 `examples/stream_json_bench.rs`（同进程旧/新序列化微基准）。

**未改变**：HTTP 200、`Content-Type: application/json`、CORS/Connection 头、JSON 字段集合/顺序/类型/值、
`code/data/brief/streams` 结构、按 key 字典序排序；其他 API/数据面热路径未改。

## 2. 验证

- 新增 `tests/stream_json_fast.rs`（2 tests）：
  - 空表 full/brief 与旧 `json!` 序列化字节相等；
  - 多流（中文/引号/`<&>` 特殊字符、视频/音频 config、关键帧/非关键帧、latency 样本）full/brief 与旧
    `mgr.list()/brief_list()` + `json!` 输出**逐字节相等**；
- 全量 Rust 测试 **396 passed, 0 failed**（v1.31 394 + 2）；Node 55 assertions；fmt/clippy；gate READY。

## 3. 性能实测（Kiri 4 vCPU / 10.9 GB，release 默认特性）

### 同进程 8,000 流微基准（5 轮 best）
```text
old full  121.20 ms -> new full  20.10 ms (-83.4%, ~6.0×)  bytes 2048031（相同）
old brief  56.09 ms -> new brief  8.91 ms (-84.1%, ~6.3×)  bytes 1304044（相同）
```

### 真实 8K 流 + 8K 观众 HTTP（`EXTREME_GROUPS=80 EXTREME_API_BENCH=1`）
```text
80 组全部 viewers=100 connected=100 failed=0 read_errors=0
server_rss_kb=288048->650548 cpu_ticks_delta=2021 fds=8020 api_s=0.130279 load=8.16
peak_rss_kb=664668 push_alive=80/80 server_log_errors=0
/api/streams         run1/2/3 = 82.59 / 61.58 / 122.39 ms  (size 1,894,431)
/api/streams?brief=1 run1/2/3 = 33.23 / 34.82 / 35.21 ms  (size 1,158,444)
/api/summary         run1/2/3 =  2.62 / 11.00 /  4.49 ms  (size 125)
```
- 默认 `/api/streams` 中位 **82.6 ms**（v1.23 398.5 ms → **4.8×**；v1.29 单次 `api_s=0.638 s` → 现 `0.130 s`，-79.6%）；
- `?brief=1` 中位 **34.8 ms**（v1.23 336.6 ms → **9.7×**）；`/api/summary` 保持 ~3–11 ms/125 B；
- 8K 场景峰值 RSS 664,668 KB（v1.26 688,208 KB，-3.4%）、CPU 2,021 ticks（2,252，-10.3%）、fd 8,020、0 错误；
- 响应大小差异（full 1.89 MB、brief 1.16 MB）来自 v1.24 新增 IDR 字段（字段/语义与此前一致）。

## 4. 发布

- 文档：新增 OPTIMIZATION_1_32_0_2026-12-19.md、本文件、DELIVERY_1_32_0.md；更新 README（v1.32、396 测试、
  8K API 数据/当前版本）、CHANGELOG、docs index；
- 版本 v1.32.0；tag/release `v1.32.0`；main 推送；测试后 sysctl 恢复（4096/256/2/32768-60999）并清理 Kiri 日志/仓库 data/temp。

## 5. 范围

- 本轮仅优化 `/api/streams` 序列化（CPU/分配）；30K/50K/60K/24K 容量与 WebRTC 功能未改（沿用 v1.29–v1.31 结论）；
- `started` 仍每流 1 次 rfc3339 String 分配（后续可选小优化）；流表快照缓存暂不做（实时字段一致性风险）。
