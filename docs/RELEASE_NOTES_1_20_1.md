# m7s-rs v1.20.1 Release Notes

发布日期：2026-12-17。WHEP vs WHIP 方向对比诊断（文档/探针脚本，无 Rust 变化）。

## 1. 关键结论：15 s 是 **WHEP 方向特定**问题，不是浏览器冷启动

- 全新 Chromium 先做 **WHIP 发布**：`status=201, respMs=2,260（含 2.5 s gather）, state=connected`；
  同浏览器紧接着做 **WHEP 拉流**：`respMs=15,132`；复测 WHIP 2,505 ms / WHEP 15,129 ms；
- 说明浏览器并非整体冷启动；WHIP（浏览器 sendonly/服务端 recvonly）快速，WHEP（浏览器 recvonly/
  服务端 sendonly）15 s；
- answer SDP 对比：`BUNDLE 0`、`setup:active`、`rtcp-mux`、`mid`、`ice-ufrag/pwd`、eth0 单端口候选均一致；
  唯一本质差异是 `a=recvonly`（WHIP）vs `a=sendonly`（WHEP）；
- 结合 v1.20 排除项：与 prewarm、WHEP NAT 1:1、多接口候选、候选数量均无关；
- 修正 v1.19.2 的归因：不是“浏览器每进程首次 WHEP/ICE 冷启动”，而是 WHEP 方向的 ICE 连接延迟；
- 下一步：WHEP 先 add track/transceiver 再 set_remote_description（避免后改 sender/direction）、
  全量 `RUST_LOG=debug`/抓包比较 Pion 与浏览器 STUN 时序、尝试提前 RTP/RTCP 或 ICE 角色设置。

## 2. 诊断工具

- `tools/whip_first_probe.html` + `tools/whip_first_probe_kiri.sh`：全新浏览器 WHIP-first → WHEP；
- `tools/diff_probe_sdp.cjs`：解析并对比 WHIP/WHEP answer SDP 关键属性；
- 原有 `warmup_probe_kiri.sh`、`warmup_concurrent_kiri.sh`、`adapter_browser_e2e_kiri.sh`。

## 3. 验证

- 无 Rust 代码变化；Rust **376 passed, 0 failed**；适配层 Node **44 assertions**；
- `release_check.ps1 -Version 1.20.1` → READY；
- v1.19.0 全场景复测（30K 403.4 MB、独立 50K 787.5 MB、4K 3.099 Gbps、v6 CPU 3.41×/4.67×）继续适用。

## 4. 已知限制

- WHEP 连接 ~15 s（WHIP ~2.3–2.5 s 含 gather）；适配层 30 s 超时容忍；
- 100K 需 ≥2 台独立压测机；Opus→AAC 未实现；IDR 列表不引入；jemalloc 未切换；
- 适配层真实物理摄像头/多浏览器 E2E、细粒度错误码、Web Audio 增益未覆盖；`tcpdump` 501 等。
