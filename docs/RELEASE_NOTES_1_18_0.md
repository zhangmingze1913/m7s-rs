# m7s-rs v1.18.0 Release Notes

发布日期：2026-12-17。

本轮执行上轮建议 1、2：WebRTC ICE 过滤 link-local 地址（消除 fe80 绑定重试告警）；
修复适配层 `/api/streams` 解析，恢复 Zego `roomStreamUpdate` / Agora `user-published` 事件；
补齐 Zego `publishQualityUpdate` / `playQualityUpdate` 质量上报；真实 Chromium E2E 复测。

## 1. 代码改动

### 1.1 WebRTC ICE link-local 过滤（`crates/m7s-plugin-webrtc`）

- `lib.rs` 新增 `apply_ip_filter(&mut SettingEngine)`：跳过 IPv4/IPv6 link-local 地址
  （`fe80::`/`169.254.x.x`）；`M7S_WEBRTC_IPV6=1` 可关闭过滤；
- `whep.rs` / `whip.rs` 均调用；消除 webrtc-rs 对 `fe80::` 的
  `could not listen udp ... invalid port number` 告警（WARN 42→16）；
- **未达成**：WHEP 首答仍 ~15 s——日志显示 `checking→connected` 本身耗时 15 s（Pion ICE 连通/重试），
  不是 gather 阻塞；适配层继续用 30 s 信令超时；后续需分析 ICE 候选对/接口策略。
  进一步时间线：同一 E2E 中第一个 WHEP（Zego）15.004 s、紧随其后的第二个（Agora）仅 **7 ms**、
  空闲后第三个（raw）~15 s → 属**冷启动/首个连接**问题；下一步做 WHEP 预热与首个候选对/端口分析。

### 1.2 适配层流事件修复（`web/adapters/adapter_common.js`）

- `listStreams` 兼容真实响应 `{code:0,data:{streams:[...]}}`（旧实现仅读 `data.streams`，
  导致轮询事件从未触发）；
- E2E：Zego `streamEvents=[{"room":"adapter-e2e-z","type":"ADD","ids":["e2e"]}]`；
  Agora `published=[["e2e","video"],["e2e","audio"],["zego-browser-pub","video"]]`。

### 1.3 Zego 质量上报事件（`web/adapters/zego/index.js`）

- 推流/拉流启动后每 2 s（`options.qualityMs`）通过 `getStats()` 上报：
  - `publishQualityUpdate(streamID, {bytes,packets,kbps,timestamp})`（outbound-rtp）；
  - `playQualityUpdate(streamID, {bytes,packets,kbps,timestamp})`（inbound-rtp）；
- stop/destroy 清理定时器；Node mock 测试新增 2 项断言 → **40 assertions passed**。

## 2. 浏览器 E2E 结果（v1.18 构建，`tools/adapter_browser_e2e_kiri.sh`）

- `errors:[]`；Zego：login errorCode=0、WHEP 解码 **320×240**（audio+video）、
  `streamEvents` ADD `e2e`、fake-camera WHIP 发布 `zego-browser-pub` 成功；
- Agora：join 成功（CONNECTING→CONNECTED→DISCONNECTED）、`subscribe/play` 解码 **320×240**、
  `published` 包含 `e2e video/audio` 与 `zego-browser-pub video`、本地 audio+video、cameras=1；
- `RAW_WHEP {"status":201,"bytes":3251,"ms":15005,"state":"connected"}`：ICE 15 s 仍存在（见 §1.1）；
- 服务端应用 0 ERROR/panic；WARN 16 条为 ICE `pingAllCandidates`/IPv6 关闭相关。

## 3. 验证与文档

- 全量 Rust 测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- 适配层 Node 测试 **40 assertions passed**；`release_check.ps1 -Version 1.18.0` → READY；
- 新增 `docs/OPTIMIZATION_1_18_0_2026-12-17.md`、`docs/DELIVERY_1_18_0.md`；更新 `docs/ADAPTERS.md`、
  `README.md`、`CHANGELOG.md`、`docs/README.md`；
- 测试后清理进程/日志/profile，sysctl 恢复默认。

## 4. 已知限制

- WHEP 首答在本机多接口环境仍 ~15 s（Pion ICE checking→connected 重试），适配层以 30 s 超时容忍；
- 100K 全量需 ≥2 台独立压测机；自动 Opus→AAC 未实现；独立 IDR 列表不引入；jemalloc 未切换；
- 适配层未覆盖真实物理摄像头/多浏览器 E2E、细粒度错误码、Web Audio 增益；
- 其余同前：`tcpdump` 501、无 JT1078/官方 Admin/三级上报、GB28181/ONVIF 未真机联调。
