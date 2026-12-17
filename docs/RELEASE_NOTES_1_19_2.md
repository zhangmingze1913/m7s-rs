# m7s-rs v1.19.2 Release Notes

发布日期：2026-12-17。WHEP 15 s 冷启动定位实验（诊断脚本/文档，无 Rust 行为变化）。

## 1. 实验结论：15 s 属**浏览器侧**冷启动，服务端预热无效

- **实验 A**（`tools/warmup_probe_kiri.sh`）：同一 m7s-rs 进程已被多次 WHEP“预热”后，依次启动 3 个全新
  Chromium profile（A→B→C），每个浏览器首次 raw WHEP 仍为 **15,005 / 15,006 / 15,005 ms**；
  → 服务端已经“热”了，新浏览器首次仍 15 s，**不是服务端冷启动**。
- **实验 B**（`tools/warmup_concurrent_kiri.sh` + `warmup_concurrent.html`）：全新 Chromium 内并发发起
  两个首次 WHEP（各自独立 PC）：A **15,432 ms**、B **15,175 ms**，两个都慢；
  → 并发预热无效；只有同一浏览器内**第一个连接建立完成后**，后续顺序连接才 7 ms（v1.17 E2E 中 Agora）。
- 结论：15 s 是 **Chromium headless 每个全新浏览器进程首次 WHEP/ICE 的冷启动**，不是 Pion ICE 候选问题；
  v1.18 的 link-local 过滤与 v1.19 的 UDP4-only 只能简化候选/消除 WARN，不能降低该 15 s；
  服务端 warm-up 不会改善首个用户连接；适配层 30 s 信令超时是正确容忍。
- 真实 Chrome/Edge/图形桌面是否同样 15 s 未在物理桌面验证；若真实浏览器也慢，可选客户端登录后**顺序预拉**
  一路流（保持连接）以避免用户首次播放等待，但这不减少首次连接本身的 15 s。

## 2. 新增诊断工具（保留）

- `tools/warmup_probe_kiri.sh`：服务端热身后 3 个全新浏览器 A/B/C 的 raw WHEP 对比；
- `tools/warmup_concurrent.html` + `tools/warmup_concurrent_kiri.sh`：并发首次 WHEP 实验；
- 原有 `adapter_browser_e2e_kiri.sh` / `cdp_adapter_e2e.mjs` / `adapter_e2e.html`。

## 3. 验证

- 无 Rust 代码变化、无二进制行为变化；Rust **376 passed, 0 failed**；适配层 Node **40 assertions**；
- `release_check.ps1 -Version 1.19.2` → READY；
- v1.19.0 全场景复测（30K 403.4 MB、独立 50K 787.5 MB、4K 3.099 Gbps、v6 CPU 3.41×/4.67×）继续适用。

## 4. 已知限制

- WHEP 冷启动 15 s 为浏览器侧现象（headless Chromium 新进程首次连接）；适配层 30 s 超时容忍；
- 100K 需 ≥2 台独立压测机；Opus→AAC 未实现；IDR 列表不引入；jemalloc 未切换；
- 适配层真实物理摄像头/多浏览器 E2E、细粒度错误码、Web Audio 增益未覆盖；`tcpdump` 501 等。
