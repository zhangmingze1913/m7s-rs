# m7s-rs v1.11.0 Release Notes

发布日期：2026-12-17。

本轮基于 future 大小实测，定位并解决 30K 观众峰值 RSS 主因（连接期 HTTP handler future 约 77 KB），
实现 HTTP-FLV 连接快速路径与 fallback 装箱；30K 峰值 RSS **1,061 → 535 MB（-48.4%，首次 <700 MB 目标）**；
并增强压测客户端、复测全部场景与 v6 对标。

## 诊断（实测 future 大小）

```text
http_flv::serve::<TcpStream>  =  9,488 B
serve_ws                      =    680 B
http::handle::<TcpStream>     = 79,264 B   ← 约 77 KB，连接风暴主因
```

30K 建连期间大量 handler 同时在途：13K 个 ×77 KB ≈ 1 GB，与实测 1.06 GB 峰值吻合；
20K 建连快（在途少）仅 351 MB，解释了 20K→30K 的非线性增长。

## 代码优化

### 1. 连接入口快速路径（`src/http.rs`）

- 新增 `ReplayStream<S>`：未消费的请求字节回放给原路由器，保证非快路径行为完全不变；
- 新 `handle` 只读取请求头（≤16 KB）并解析首行：
  - 普通 `GET /flv/{app}/{name}.flv`（非 WebSocket、无 `Authorization`/`X-API-Token`/`token=` 凭据）
    → `Box::pin(http_flv::serve(...)).await`，不构造 77 KB 的 `handle_inner`；
  - 带凭据/租户/API token、WebSocket 升级、其它全部路由 → `ReplayStream` 回放后
    `Box::pin(handle_inner(...))`，认证/租户/签名逻辑沿用原实现；
  - 快路径仍执行 `signed_auth::subscribe_key()` 订阅签名校验；
- 旧 `handle` 正文重命名为 `handle_inner`，行为不变。

### 2. fallback 路径装箱（`src/http_flv.rs`）

- 将 `start=`/`speed=`/非 hub 的逐观众 fallback 拆为 `serve_fallback` 并 `Box::pin`，
  hub 公共路径保持轻量。

### 3. 实测 future 大小

| 项 | 优化前 | 优化后 |
|---|---:|---:|
| `http::handle` future | 79,264 B | **4,872 B（-93.9%）** |
| 普通 FLV 连接在途（handle + boxed serve） | ~79.3 KB | **~14.2 KB（-82%）** |

### 4. 压测客户端（`examples/flv_pull_load.rs`）

- `M7S_CONNECT_TIMEOUT_MS`（默认 5000）与 `M7S_FLV_LOAD_BUF_KB`（默认 32）可配置；
- 读缓冲由 32 KB 栈数组改为 Vec，减少任务 future 体积；
- `tools/extreme_viewers_multi_kiri.sh` 导出默认值以支持 80K–100K 共置压测。

## 复测结果（Kiri 4 vCPU，共置；临时 TCP 调优后恢复默认）

### 观众规模

| 场景 | v1.9.0 | **v1.11.0** | 变化 |
|---|---:|---:|---|
| 20K 峰值 RSS / max_connect | 351 MB / 1.45 s | **155 MB** / 1.77 s | RSS **-55.8%** |
| 30K 峰值 RSS / max_connect | 1,061 MB / 17.30 s | **535 MB / 13.36 s** | RSS **-48.4%**、建连 **-22.8%** |
| 30K CPU ticks | 4,684（62 s） | **3,987（61 s）** | -14.9% |
| 100K（4×25K，30 s 超时、8 KB 缓冲） | 65,434 连接（v1.10） | 64,374/100,000 连接、0 读/服务端错误；峰值 RSS 2.36 GB；loadavg 11.5 | 本机共置天花板约 65K；50K 全量（v1.9） |

- **30K 峰值 535 MB 首次低于 700 MB 目标**；20K 155 MB；30K/20K 均 0 失败/0 读错误；
- 100K 尝试中成功连接 max_connect 仅 2.5 s；失败为共置 4 vCPU 主机约 65K 连接天花板所致
  （v1.10 5 s 超时为 65,434；本轮 30 s 超时 64,374），服务端始终存活、0 `ERROR`/`WARN`/`panic`；
- >65K 并发需独立压测机/多机验证。

### 高码率扇出（100 路 4 KB/40 ms）

| 观众 | 吞吐 | CPU ticks | max_connect | RSS 峰值 | 结果 |
|---:|---:|---:|---:|---:|---|
| 1,000 | 795 Mbps | 1009 | 96 ms | 147 MB | 0 错误 |
| 2,000 | 1.60 Gbps | 1631 | 173 ms | 148 MB | 0 错误 |
| 4,000 | **3.14 Gbps** | 3034 | 294 ms | 150 MB | 0 错误 |

### 高流数

- 500 流 + 500 观众：CPU 136 ticks、RSS 54 MB、API 4.08 ms、0 错误；
- 1,000 流 + 1,000 观众：CPU 288 ticks、RSS 92 MB、fd 1,020、API 10.08 ms、0 错误。

### 全链路与并发

- 100 推 + 100 拉 2 轮：CPU 274/265 ticks、RSS 146.8/145.6 MB、max 21/19 ms、0 失败；
- 1K/5K/10K：全部成功、0 失败/0 读错误；max 106/369/733 ms；CPU 111/477/1002；
  **10K 峰值 RSS 123.5 → 40.1 MB（-67.5%）**；
- 真实 H.264/AAC late-joiner 解码与 WaitQueue E2E 在 v1.10 构建验证；本轮数据面未变，全量测试覆盖。

### 与 Monibuca v6.0.0 beta 同机对标（交替 3 轮中位）

| 场景 | v6 默认 | m7s-rs v1.11.0 | 对比 |
|---|---|---|---|
| 100 推 + 100 拉 | CPU 909 ticks、RSS 443 MB | CPU **274** ticks、RSS **143 MB** | CPU **3.32× 低**、RSS **3.09× 低** |
| 1,000 观众 | CPU 3539 ticks、RSS 549 MB | CPU **743** ticks、RSS **145 MB** | CPU **4.76× 低**、RSS **3.79× 低** |

### 10 分钟全链路 soak

- 100 路 RTMP（4 KB/40 ms）+ 1,000 路 HTTP-FLV，612 s；20 次采样全部 ok；
- RSS 峰值 **148.1 MB**、结束 145.3 MB（v1.10 147.7 MB；较 v1.7.3 186.7 MB -20.7%）；
- fd 峰值 1120、结束 1020；CPU 25,988 ticks；API 1.4–4.9 ms；0 ERROR/WARN/panic。

## 验证与文档

- 全量测试 **374 passed, 0 failed**；fmt/clippy `-D warnings` 通过（修复新增 4 个非必要 `mut` 警告）；
- `release_check.ps1 -Version 1.11.0` → READY；
- 新增 `docs/OPTIMIZATION_1_11_0_2026-12-17.md`、`docs/DELIVERY_1_11_0.md`；
- 测试后 sysctl 恢复默认、Kiri 清理进程/日志/临时文件。

## 已知限制

- 100K 全量未达成（本机共置 ~65K 上限；50K 全量验证）；需独立压测机/多机；
- 带凭据/WebSocket/API 请求仍走 77 KB 的 `handle_inner`（非观众主路径）；
- Zego `/zego/api`、自动 Opus→AAC、独立 IDR 列表、全局对象池、HLS/RTMP WaitQueue 未实现；
- 其余同前：`tcpdump` 唯一 501；无 JT1078/官方 Admin/三级上报；GB28181/ONVIF 未真机联调。
