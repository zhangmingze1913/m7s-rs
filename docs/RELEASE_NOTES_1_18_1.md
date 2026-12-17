# m7s-rs v1.18.1 Release Notes

发布日期：2026-12-17。文档/诊断补丁（无数据面行为变化）。

## 1. WHEP 15 s 冷启动进一步定位

v1.18.0 已过滤 ICE link-local（fe80 WARN 消除：WARN 42→16），但 WHEP 首答仍 ~15 s。本轮用
`RUST_LOG=info,webrtc_ice=debug,webrtc=debug` 复跑浏览器 E2E，时间线：

| 顺序 | 事件 | 时间 |
|---|---|---|
| 第 1 个 WHEP（Zego） | offer 18.984 → Checking 18.995 → **Connected 33.988** | **15.004 s** |
| 第 2 个 WHEP（Agora，紧接/重叠） | offer 35.020 → **Connected 35.027** | **7 ms** |
| 第 3 个 WHEP（raw，空闲约 10 s 后） | offer 50.670 → Failed 65.074 → **Connected 65.675** | **~15 s** |

- 结论：15 s 是**冷启动/首个连接（及空闲后首个）**的 ICE 连通/重试，不是所有连接都慢；
  重叠的第二个连接几乎瞬时；link-local 过滤只消除了相关 WARN；
- 下一步：服务端 WHEP 预热连接（warm-up）、Pion ICE 首个候选对/端口选择分析；当前适配层用
  30 s 信令超时容忍（E2E `errors:[]`，Zego/Agora 均正常解码 320×240、Zego WHIP 发布成功）。

## 2. 工具/文档

- `tools/adapter_browser_e2e_kiri.sh`：服务端 `M7S_WEBRTC_PUBLIC_IP` 自动取 WSL eth0 IPv4；
  可用 `M7S_E2E_RUST_LOG` 覆盖日志级别；保留 debug 复现入口；
- `tools/cdp_adapter_e2e.mjs`：raw WHEP 诊断输出 `answerCandidates`（服务器 host 候选与端口）；
- 更新 `docs/OPTIMIZATION_1_18_0_2026-12-17.md`、`docs/ADAPTERS.md`、`docs/WEBRTC.md`、
  `docs/RELEASE_NOTES_1_18_0.md` 记录冷启动时间线。

## 3. 验证

- Rust 全量测试 **376 passed, 0 failed**；适配层 Node 测试 **40 assertions**；
- `release_check.ps1 -Version 1.18.1` → READY；
- 无 Rust 代码变化（仅文档/JS E2E 脚本/诊断）；v1.18.0 的二进制行为与性能结果不变。

## 4. 已知限制（同 v1.18.0）

- WHEP 冷启动首个连接 ~15 s；100K 需 ≥2 台独立压测机；自动 Opus→AAC 未实现；IDR 列表不引入；
  jemalloc 未切换；适配层未覆盖真实物理摄像头/多浏览器 E2E；`tcpdump` 501 等。
