# m7s-rs v1.14.0 Release Notes

发布日期：2026-12-17。

本轮把 HTTP-FLV 快速路径扩展到**带凭据（token/JWT/租户）与 WebSocket 观众**，共享同一认证解析；
新增认证/租户配额测试（374 → 376）；核对 RTMP 订阅先于发布能力（已天然支持，无需改动）。

## 1. 代码改动

### 1.1 共享认证解析 `resolve_auth`

- 从 `handle_inner` 提取 `resolve_auth(state, request)`：`token=`、`Authorization: Bearer`、
  `X-API-Token`、JWT（`M7S_JWT_SECRET`）、租户 token 的统一解析；两处共用，避免逻辑漂移。

### 1.2 认证 / WS-FLV 快速路径（`src/http.rs`）

- 连接快速路径不再排除凭据与 WebSocket：所有 GET HTTP-FLV / WS-FLV 直接走
  `http_flv::serve` / `serve_ws`（`Box::pin`），不再构造 77 KB 的 `handle_inner`；
- 保持：订阅签名校验、租户 `app == caller` 隔离（403）、`max_viewers` 配额（429）、
  租户/API token/JWT 解析规则；WS-FLV 仍走既有 `serve_ws`；
- 其它所有路由仍经 `ReplayStream` 回放给 `handle_inner` 原实现。

### 1.3 测试（374 → 376）

- 新增 `tests/flv_auth_fast_path.rs`：
  - `?token=` 认证的 FLV 请求 → 200 + `video/x-flv`；
  - 租户 `max_viewers=1`：首个观众保持连接时第二个请求 → 429 `tenant viewer quota`；
  - 租户访问其它 app → 403 `tenant stream isolation`；
- 既有 `tenant_http`、`ws_flv`、`flv_wait_queue`、`flv_keyframe_http`、`shard_redirect`、
  `rtmp_publish` 全部通过。

### 1.4 RTMP WaitQueue 核对

- RTMP 播放使用 `StreamApi::stream` → `StreamManager::try_get_or_create`，播放时会创建/取得流并
  进入 `play_loop` 等待实时 tag；发布者后到达同一 `app/name` 即可收流，**订阅先于发布天然支持**，
  无需 `wait_timeout`/404 改造（文档记录）。

## 2. 复测结果

- 全量测试 **376 passed, 0 failed**（新增 `flv_auth_fast_path` 2 项：token 流 200、租户 429/403）；
- WaitQueue E2E：FLV 200 / 545,001 B / 20 s，缺失流 404 @15.01 s；HLS 200 `#EXTM3U` @4.77 s，
  缺失流 404 @15.05 s；服务端 0 错误；
- 30K 观众（v1.14）：30,000/30,000、0 错误；峰值 RSS **517 MB**；max 15.34 s；CPU 4,307 ticks；API 1.53 ms；
- 独立 Windows 50K（v1.14）：**50,000/50,000 connected/headers、0 failed/0 read_errors**；
  max 7.48–9.18 s；60 s 交付 332.8 MB；峰值 RSS **1.06 GB**；0 服务端错误；
  （首次紧跟 30K 后运行 19,349/50K，等待 25 s 后全量；环境恢复时间记录在报告）；
- v1.12/v1.13 数据面对标结果继续适用：4,000 观众扇出 3.12 Gbps、1,000 流、100 推+100 拉、
  1K/5K/10K、v6 3 轮中位 3.38×/4.64× CPU 优势、10 min soak 147.0 MB。

## 3. 验证与文档

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.14.0` → READY；
- 新增 `docs/OPTIMIZATION_1_14_0_2026-12-17.md`、`docs/DELIVERY_1_14_0.md`；
- 测试后清理进程/日志/临时文件与 sysctl。

## 4. 已知限制

- 100K 全量需 ≥2 台独立压测机（本环境：独立 Windows 主机 50K 全量；共置 ~65K 连接）；
- RTMP 订阅先于发布无超时/404（保持连接等待）；HLS `.ts` 不等待；WaitQueue 仅 HLS `.m3u8`/FLV/WS；
- Agora/Zego 客户端 npm 适配包未发布；自动 Opus→AAC、独立 IDR 列表、对象池未实现；
- 其余同前：`tcpdump` 501、无 JT1078/官方 Admin/三级上报、GB28181/ONVIF 未真机联调。
