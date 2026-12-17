# m7s-rs v1.19.0 Release Notes

发布日期：2026-12-17。

本轮针对 WHEP 冷启动 15 s 做 UDP4-only 候选实验，记录阴性结果；适配层功能无回归。

## 1. 代码改动

- `crates/m7s-plugin-webrtc/lib.rs`：新增 `apply_network_types`，默认只收集 `NetworkType::Udp4`；
  `M7S_WEBRTC_IPV6=1` 时追加 `Udp6`（IPv6-only / 需 IPv6 的部署必须设置）；
- `whep.rs` / `whip.rs` 调用；与 v1.18 的 `apply_ip_filter` 共同生效。

## 2. 实验结论（诚实记录）

- 假设：默认 Udp4+Udp6 会多开一个 IPv6/双栈 UDP socket，经 NAT1To1 重写为 IPv4 公网 IP+不可达端口，
  浏览器先试该候选失败后 15 s 重试；
- 结果：E2E **功能通过**（`errors:[]`；Zego 解码 320×240 + WHIP 发布成功；Agora subscribe/play
  320×240；`streamEvents`/`published` 正常），但 **`RAW_WHEP ms` 仍 15,004 ms**，answer 仍有
  **2 个 UDP 端口（9064/9076）的 4 个 host 候选** → 假设**未证实**，15 s 未消除；
- 结论：冷启动首个连接 15 s 是 ICE `checking→connected` 问题；下一步做**预热连接（warm-up）实验**
  并分析两个 UDP 端口来源与首个候选对选择；
- `apply_network_types` 保留为确定性 IPv4-UDP 默认，但未证明对时延有收益；`M7S_WEBRTC_IPV6=1` 恢复 Udp6。

## 3. 验证

- 适配层 Node 测试 **40 assertions**；Rust 全量测试 **376 passed, 0 failed**；fmt/clippy 通过；
- `release_check.ps1 -Version 1.19.0` → READY；
- 数据面未改动；v1.16–v1.18 的性能/对标结果（30K 410 MB、独立 50K 789 MB、扇出 3.14 Gbps）继续适用。

## 4. 已知限制

- WHEP 冷启动首个连接仍 ~15 s（重叠第二个 ~7 ms）；适配层 30 s 信令超时容忍；
- 100K 需 ≥2 台独立压测机；Opus→AAC 未实现；IDR 列表不引入；jemalloc 未切换；
- 适配层未覆盖真实物理摄像头/多浏览器 E2E；`tcpdump` 501 等。
