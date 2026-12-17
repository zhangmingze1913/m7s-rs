# m7s-rs v1.20.0 Release Notes

发布日期：2026-12-17。

本轮执行上轮建议：客户端顺序预热 prewarm 实验 + WHEP 候选路径排查（NAT 1:1、接口过滤）；
**15 s 未解决**，但修正 WHEP 默认候选（真实接口 IP、默认路由接口）并新增可选 prewarm API。

## 1. 代码改动

### 1.1 适配层 `prewarm()`（`web/adapters/`）

- `M7SAdapters.prewarm(server, streamID, options)`：建立并保持一个隐藏 WHEP 会话（`whepPlay`）；
- Zego `engine.prewarm(streamID)`：按流去重缓存，`logoutRoom`/`destroyEngine` 关闭；
- Agora `client.prewarm(streamID)`：按流去重，`leave()` 关闭；
- Node 测试新增 common/zego/agora prewarm 断言 → **44 assertions passed**；
- E2E 页面先 `prewarm` 再 `play`/`subscribe` 并记录耗时。

### 1.2 WHEP NAT 1:1 默认关闭（`crates/m7s-plugin-webrtc/src/whep.rs`）

- 仅当 `M7S_WEBRTC_PUBLIC_IP` 非空时调用 `set_nat_1to1_ips`；默认公布本机真实接口 IP
  （此前未配置时强制映射到 127.0.0.1，真实远端浏览器不可达）；
- `M7S_WEBRTC_PUBLIC_IP` 保留用于真实 1:1 NAT 部署。

### 1.3 默认路由接口过滤（`crates/m7s-plugin-webrtc/src/lib.rs`）

- 新增 `apply_interface_filter`：默认仅收集 Linux 默认路由接口（`/proc/net/route` 的 `00000000`，Kiri 为 eth0）；
  `M7S_WEBRTC_INTERFACE=eth0,eth1` 可覆盖；非 Linux 无默认路由时不设过滤；`whep.rs`/`whip.rs` 调用；
- 效果：WHEP answer 候选从 4 条（2 接口/端口）降到 2 条（eth0 单端口 component1/2）；
- 与 v1.18 link-local 过滤、v1.19 UDP4-only 一起：候选更少、不广告虚拟桥。

## 2. 实验结论（诚实记录）

| 实验 | 结果 |
|---|---|
| 客户端顺序 prewarm | 预热 **15,257 ms**；随后 `startPlayingStream` 仍 **15,155 ms**；Agora `subscribe` 仍 **15,147 ms** → **prewarm 未降低 WHEP 延迟** |
| WHEP 关闭 NAT 1:1 默认 | 候选变真实 IP；`RAW_WHEP ms` 仍 **15,005** → NAT 不是根因 |
| 默认路由接口过滤 | 候选只剩 eth0 单端口；`RAW_WHEP ms` 仍 **15,005** → 多接口/虚拟桥不是根因 |
| 重新核对旧日志 | v1.18 中“第二个 WHEP 7 ms”实为 **WHIP 发布连接**；本环境 **每个 WHEP 约 15 s**，WHIP 5–7 ms |
| E2E 功能 | `errors:[]`；Zego/Agora 解码 320×240、Zego WHIP 发布成功、事件正常 |

- 结论：15 s 仍为 WHEP 方向（recvonly）ICE `checking→connected` 延迟；服务端 NAT/候选数量/接口均不改变；
  下一步对比 WHEP vs WHIP answer/转发表、抓包看浏览器首个 STUN Binding Request 时机，或浏览器侧 recvonly PC
  ICE 预热/`iceTransportPolicy` 调整；适配层保持 30 s 信令超时；
- 保留的正确性改进：WHEP 默认广告真实接口 IP（不再 127.0.0.1）；默认路由接口过滤（避免虚拟桥候选）；
  可选 `prewarm()` API（本环境未证明收益）。

## 3. 验证与文档

- 适配层 Node **44 assertions**；Rust 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings`；
- `release_check.ps1 -Version 1.20.0` → READY；
- 新增 `docs/OPTIMIZATION_1_20_0_2026-12-17.md`、`docs/RELEASE_NOTES_1_20_0.md`、`docs/DELIVERY_1_20_0.md`；
  更新 `docs/ADAPTERS.md`、`docs/WEBRTC.md`、`README.md`、`CHANGELOG.md`、`docs/README.md`；
- 数据面未改动：v1.19.0 的 30K 403 MB、独立 50K 788 MB、4K 3.10 Gbps、v6 3.4–4.7× CPU 结果继续适用。

## 4. 已知限制

- WHEP 每次连接约 15 s（本环境；headless Chromium）；适配层 30 s 超时；
- 100K 需 ≥2 台独立压测机；Opus→AAC 未实现；IDR 列表不引入；jemalloc 未切换；
- 适配层真实物理摄像头/多浏览器 E2E、细粒度错误码、Web Audio 增益未覆盖；`tcpdump` 501 等。
