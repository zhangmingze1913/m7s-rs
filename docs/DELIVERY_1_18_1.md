# m7s-rs v1.18.1 交付说明（WHEP 冷启动 15 s 定位补丁）

日期：2026-12-17  
版本：`1.18.1`  
Tag / Release：`v1.18.1`  
基线：[DELIVERY_1_18_0.md](DELIVERY_1_18_0.md)

- 本轮为文档/E2E 诊断补丁，无 Rust 数据面变化；二进制行为与 v1.18.0 等价。
- 新增诊断结论：WHEP 15 s 为**冷启动/首个连接（及空闲后首个）**的 ICE 连通/重试；
  同一 E2E 第 1 个 15.004 s、重叠第 2 个 **7 ms**、空闲后第 3 个 ~15 s。
- 工具：`adapter_browser_e2e_kiri.sh` 自动注入 `M7S_WEBRTC_PUBLIC_IP=<WSL eth0 IPv4>`、
  支持 `M7S_E2E_RUST_LOG`；`cdp_adapter_e2e.mjs` raw 诊断输出 `answerCandidates`。
- 文档：`docs/RELEASE_NOTES_1_18_1.md`、`OPTIMIZATION_1_18_0`/`ADAPTERS.md`/`WEBRTC.md` 补充时间线。
- 验证：Rust **376 passed**；Node 适配层 **40 assertions**；`release_check.ps1 -Version 1.18.1` → READY。
- 交付物：`main` @ `v1.18.1`、tag `v1.18.1`、GitHub Release。
