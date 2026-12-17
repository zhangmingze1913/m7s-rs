# m7s-rs v1.20.1 交付说明（WHIP-first vs WHEP 方向定位）

日期：2026-12-17  
版本：`1.20.1`  
Tag / Release：`v1.20.1`  
基线：[DELIVERY_1_20_0.md](DELIVERY_1_20_0.md)

- 新实验（`tools/whip_first_probe_kiri.sh`）：全新 Chromium 先 WHIP 发布 → `respMs=2,260/2,505`（含 2.5 s gather）connected；
  紧接着 WHEP 拉流 → `respMs=15,132/15,129`；→ **15 s 是 WHEP 方向特定问题，不是浏览器冷启动**；
- answer SDP 对比（`tools/diff_probe_sdp.cjs`）：BUNDLE/setup/rtcp-mux/mid/ice/candidate 一致，差异为
  `a=recvonly`（WHIP）vs `a=sendonly`（WHEP）；
- 修正 v1.19.2 归因；文档 `OPTIMIZATION_1_20_1_2026-12-17.md`、`RELEASE_NOTES_1_20_1.md`、本文件；
- 验证：Rust **376 passed**；Node **44 assertions**；`release_check.ps1 -Version 1.20.1` → READY；
- 交付物：`main` @ `v1.20.1`、tag `v1.20.1`、GitHub Release、探针脚本。
