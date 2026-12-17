# m7s-rs v1.19.2 交付说明（WHEP 冷启动浏览器侧定位实验）

日期：2026-12-17  
版本：`1.19.2`  
Tag / Release：`v1.19.2`  
基线：[DELIVERY_1_19_1.md](DELIVERY_1_19_1.md)、[FINAL_BENCHMARK_1_19_0_2026-12-17.md](FINAL_BENCHMARK_1_19_0_2026-12-17.md)

- 本轮为诊断脚本/文档补丁（无 Rust 代码变化）：
  - 实验 A（`tools/warmup_probe_kiri.sh`）：服务端多次 WHEP 后，3 个全新 Chromium profile 的首次 raw WHEP
    仍 **15,005 / 15,006 / 15,005 ms** → 服务端预热无效；
  - 实验 B（`tools/warmup_concurrent_kiri.sh` + `warmup_concurrent.html`）：全新浏览器内并发两个首次 WHEP
    = **15,432 / 15,175 ms** → 并发预热无效；需顺序第一个建立完成后后续才 7 ms；
  - 结论：15 s 属 **Chromium headless 新浏览器进程首次 WHEP/ICE 冷启动**（浏览器侧），不是服务端 Pion
    ICE 候选问题；v1.18/v1.19 的 ICE 过滤无法降低；适配层 30 s 超时正确。
- 新增文档：`docs/OPTIMIZATION_1_19_2_2026-12-17.md`、`docs/RELEASE_NOTES_1_19_2.md`、本文件；
  更新 README/CHANGELOG/docs 索引。
- 验证：Rust **376 passed**；Node 适配层 **40 assertions**；`release_check.ps1 -Version 1.19.2` → READY；
  v1.19.0 全场景复测结果继续适用。
- 交付物：`main` @ `v1.19.2`、tag `v1.19.2`、GitHub Release、诊断脚本/页面。
