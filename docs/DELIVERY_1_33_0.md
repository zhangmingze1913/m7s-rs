# m7s-rs v1.33.0 交付说明（`/api/streams` 序列化收尾：去 rfc3339 分配/精确预分配/缩短读锁）

日期：2026-12-19  
版本：`1.33.0` · tag / Release：`v1.33.0`  
上一版：[DELIVERY_1_32_0.md](DELIVERY_1_32_0.md)；详细报告：[OPTIMIZATION_1_33_0_2026-12-19.md](OPTIMIZATION_1_33_0_2026-12-19.md)、
[RELEASE_NOTES_1_33_0.md](RELEASE_NOTES_1_33_0.md)

## 1. 改动

| 项 | 内容 | 验证 |
|---|---|---|
| rfc3339 直写 | `time::write_rfc3339(ms,&mut Vec<u8>)` 直接写带引号字符串，替代每流 `rfc3339()->String`；`write_json_to` 使用 | 新增 1 项时间格式单测；full/brief 逐字节测试通过 |
| 精确预分配 | `streams_json` 容量 full 260 B/流、brief 165 B/流（8K：2.08 MB/1.32 MB），避免 2 倍扩容 realloc+memcpy | 响应 bytes 仍 1,894,431 / 1,158,444（完全一致） |
| 缩短读锁 | `streams_json` 读锁内仅克隆 `Vec<Arc<Stream>>`，释放锁后排序/序列化；`list()/brief_list()` 同理 | 锁持有从 ~20 ms 序列化期降至 Arc 快照期（微秒级） |
| 不变性 | 状态/响应头/JSON 字段集合/顺序/类型/值/排序/结构全部不变；其他 API/数据面未动 | `stream_json_fast` 2 tests 逐字节相等；全量 397 passed |

## 2. 正确性

- `tests/stream_json_fast.rs` 2 tests（空表/多流 full+brief 对比旧 `json!` 序列化）通过；
- 新增 `time::tests::write_rfc3339_matches_string_formatter`（0、1、1700000000123、-1、-86400000、253402300799000）；
- 全量 Rust **397 passed, 0 failed**；Node 55 assertions；fmt/clippy `-D warnings`；`release_check -Version 1.33.0` READY。

## 3. 性能（Kiri 4 vCPU / 10.9 GB，默认特性）

### 同进程 8,000 流微基准（5 轮 best）
```text
v1.33: old full 117.50 ms -> new full 13.64 ms (-88.4%, 8.6×)  bytes 2048031（相同）
       old brief 51.83 ms -> new brief 7.54 ms (-85.4%, 6.9×)  bytes 1304044（相同）
对比 v1.32 new：full 20.10 -> 13.64 ms (-32.1%)；brief 8.91 -> 7.54 ms (-15.4%)
```

### 真实 8K 流 + 8K 观众 HTTP（`EXTREME_GROUPS=80 EXTREME_API_BENCH=1`）
```text
v1.33 运行1（load 9.93）：80 组全 100/100，0 失败/读错误，0 服务端错误；peak_rss 689,776 KB；CPU 2,206 ticks；api_s 0.150 s
  /api/streams          58.73 / 100.73 / 206.10 ms（中位 100.7）
  /api/streams?brief=1  35.79 /  58.59 /  62.96 ms（中位 58.6）
  /api/summary           9.35 /   9.52 /   1.88 ms
v1.33 运行2（load 15.34）：80 组全 100/100，0 错误；peak_rss 668,940 KB；CPU 2,087 ticks；api_s 0.133 s
  /api/streams          48.71 /  46.41 /  53.12 ms（中位 48.7）
  /api/streams?brief=1  52.17 /  49.90 /  36.00 ms（中位 49.9）
  /api/summary          11.64 /  12.86 /   3.91 ms
```
- 真实 HTTP 端到端受机器负载影响大（v1.32 当次 load 8.16；v1.33 load 9.93/15.34；同轮 summary 也波动）；
  v1.33 full 中位 48.7–100.7 ms、brief 49.9–58.6 ms，相对 v1.32 的 82.6/34.8 ms **未观察到稳定端到端提升或回归**；
  所有运行 80 组全量、0 失败/读错误/服务端错误。**本版本不宣称端到端提速**；隔离微基准确认序列化本身进一步提速。
- 与 v1.32 相同的响应大小：full 1,894,431 B、brief 1,158,444 B（字节不变）。

## 4. 发布

- 文档：OPTIMIZATION_1_33_0_2026-12-19.md、RELEASE_NOTES_1_33_0.md、本文件；README（v1.33、397 测试、当前版本/链接）、
  CHANGELOG、docs index 更新；
- 版本 v1.33.0；commit/tag `v1.33.0`；main 推送；GitHub Release；
- 测试后 sysctl 恢复（4096/256/2/32768-60999）并清理 Kiri 日志/进程与仓库 data/temp。

## 5. 边界

- 仅序列化 CPU/内存分配/锁持有优化；其他 API/数据面/WebRTC 功能不变（v1.29–v1.31 结论沿用）；
- 端到端进一步优化（流式响应/快照缓存）有协议兼容或实时一致性风险，本轮不做。
