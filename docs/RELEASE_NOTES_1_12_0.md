# m7s-rs v1.12.0 Release Notes

发布日期：2026-12-17。

本轮重读 Monibuca **Web SDK 适配层**页面，修正“Agora/Zego 兼容”实现边界；进一步将
`http_flv::serve` future 从 9,336 B 压到 **592 B**（普通 FLV 在途状态约 **5.5 KB**，较原始 79.3 KB -93%），
并把 WaitQueue 扩展到 **HLS 播放列表**；新增 8 目标×12.5K 的 100K 尝试与全场景复测。

## 1. Web SDK 适配层辨析（文档修正）

- 官网 `@monibuca/adapter-agora` / `@monibuca/adapter-zego` 是**浏览器端 npm 适配层**，
  基于 `@monibuca/sdk` 的 WHIP/WHEP/RoomService，参数 `appid/server` 映射到服务器 WS 地址；
  并非服务端 `/zego/api` HTTP 路由；
- 本仓库服务端已提供 WHIP/WHEP/BatchV2、房间/信令与大屏基础接口；**未发布**这两个客户端 npm 包；
  此项属于客户端 SDK 生态差异，不再表述为“服务端缺少 /zego/api”；详见
  `docs/OPTIMIZATION_1_12_0_2026-12-17.md`。

## 2. 代码优化与差异实现

### 2.1 serve future 9,336 → 592 B

- `http_flv::serve` 内对 `ensure_relay`、`wait_for_stream`、`respond_redirect`、`respond_json`、
  `tx.send` 等 .await 子 future 装箱；新增非 async 的 `boxed_fallback` 构造 fallback future；
- 实测 `serve` future **9,336 → 592 B（-93.7%）**；普通 HTTP-FLV 在途状态
  `handle` 4,872 B + boxed serve 592 B ≈ **5.5 KB**（原始 ~79.3 KB → **-93.1%**）；
  `serve_ws` 保持 680 B；`handle` 保持 4,872 B。

### 2.2 HLS WaitQueue

- `serve_hls`：流不存在且 `[server] wait_timeout > 0` 时，`.m3u8`（master/index）请求等待发布者
  （复用 `http_flv::wait_for_stream`，50 ms 步长、上限 600 s）；存在 `redirect_hls` 时立即重定向；
  `.ts` 分片不等待；
- 默认 `wait_timeout=0` 行为与旧版一致；E2E 脚本扩展 HLS 先订阅后推流与缺失流超时验证。

### 2.3 100K 多目标扩展

- 支持 `EXTREME_DESTS=8` × 12,500；客户端超时/缓冲可配置。

## 3. 复测结果

- 观众：30,000/30,000（峰值 RSS **513 MB**、max 15.70 s、CPU 4319、0 错误）；
  100K（8 目标×12.5K，30 s 超时、8 KB 缓冲）64,270 连接、峰值 RSS 2.29 GB、loadavg 15.4、
  0 读/服务端错误；与 4 目标×25K 的 64,374/65,434 一致 → 本机共置 ~65K 天花板；
- 100K 尝试中成功连接 max_connect 2.3–2.7 s；50K 全量成功（v1.9）；
- 扇出（100 路 4 KB/40 ms）：1K/2K/4K = 811 Mbps / 1.60 Gbps / **3.12 Gbps**，0 错误、RSS 148 MB；
- 高流数：500（CPU 169、RSS 53 MB）/ 1,000（CPU 330、RSS 91 MB、fd 1,020），0 错误；
- 100 推 + 100 拉 2 轮：CPU 295/298 ticks、RSS 146.1 MB、max 18/18 ms、0 失败；
- 1K/5K/10K：全成功、0 失败/0 读错误；max 111/435/761 ms、CPU 120/531/1078；
  10K 峰值 RSS **43.4 MB**；
- 10 分钟 soak：612 s、20 次采样全部 ok；RSS 峰值 **147.0 MB**、结束 144.5 MB；fd 1120/1020；
  CPU 27,936 ticks；API 1.4–4.9 ms；0 错误；
- 与 v6.0.0 beta 同机 3 轮中位：
  - 100 推+100 拉：CPU **291 vs 984** ticks、RSS **142 vs 444 MB**（3.38× / 3.12×）；
  - 1,000 观众：CPU **802 vs 3724** ticks、RSS **143 vs 544 MB**（4.64× / 3.81×）；
- WaitQueue E2E：FLV 200/699,697 B、缺失流 404@15.03 s；HLS `.m3u8` 先订阅后推流
  200 `#EXTM3U` @4.76 s；HLS 缺失流 15.03 s 后既有 200 空播放列表。

## 4. 验证与文档

- 全量测试 **374 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.12.0` → READY；
- 新增 `docs/OPTIMIZATION_1_12_0_2026-12-17.md`、`docs/DELIVERY_1_12_0.md`；
- 测试后 sysctl 恢复默认、Kiri 清理进程/日志/临时文件。

## 5. 已知限制

- 100K 全量仍未达成（本机共置 ~65K 上限；50K 全量验证）；需独立压测机/多机；
- 带凭据/WebSocket/其它路由仍走 77 KB 的 `handle_inner`（非 HTTP-FLV 观众主路径）；
- HLS WaitQueue 仅对 `.m3u8` 生效；RTMP WaitQueue 未做；HLS 缺失流等待超时后沿用既有行为
  返回 200 空播放列表（FLV 缺失流返回 404）；
- Agora/Zego 客户端 npm 适配包未发布；自动 Opus→AAC、独立 IDR 列表、对象池未实现；
- 其余同前：`tcpdump` 501、无 JT1078/官方 Admin/三级上报、GB28181/ONVIF 未真机联调。
