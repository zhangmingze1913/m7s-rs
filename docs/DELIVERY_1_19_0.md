# m7s-rs v1.19.0 交付说明（WHEP 冷启动 UDP4-only 候选实验）

日期：2026-12-17  
版本：`1.19.0`  
Tag / Release：`v1.19.0`  
基线：[DELIVERY_1_18_1.md](DELIVERY_1_18_1.md)、[DELIVERY_1_18_0.md](DELIVERY_1_18_0.md)

- 改动：`crates/m7s-plugin-webrtc/src/{lib,whep,whip}.rs` 新增 `apply_network_types`（默认 `[Udp4]`，
  `M7S_WEBRTC_IPV6=1` 追加 `Udp6`）。
- E2E（v1.19 构建）：`errors:[]`；Zego 解码 320×240 + WHIP 发布成功；Agora subscribe/play 320×240；
  事件正常；`RAW_WHEP ms=15004`，answer 仍 2 个 UDP 端口 4 个 host 候选 → **15 s 未消除，假设未证实**；
  详见 `docs/OPTIMIZATION_1_19_0_2026-12-17.md`。
- 验证：Rust **376 passed**；Node 适配层 **40 assertions**；`release_check.ps1 -Version 1.19.0` → READY。
- 提醒：`M7S_WEBRTC_IPV6=1` 可恢复 Udp6（IPv6-only 部署必须设置）；数据面未变，v1.16–v1.18 性能结果继续适用。
- 交付物：`main` @ `v1.19.0`、tag `v1.19.0`、GitHub Release、上述文档。
