# m7s-rs v1.18.0 交付说明（ICE link-local 过滤、适配层事件/质量补齐）

日期：2026-12-17  
版本：`1.18.0`  
Tag / Release：`v1.18.0`  
基线：[DELIVERY_1_17_0.md](DELIVERY_1_17_0.md)、[DELIVERY_1_16_0.md](DELIVERY_1_16_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 本轮工作（建议 1、2）

| 项 | 内容 |
|---|---|
| ICE 过滤 | `crates/m7s-plugin-webrtc/lib.rs` 新增 `apply_ip_filter`（跳过 IPv4/IPv6 link-local；`M7S_WEBRTC_IPV6=1` 可关）；`whep.rs`/`whip.rs` 调用；fe80 WARN 消除，WARN 42→16 |
| WHEP 延迟 | **未达 <1 s**：`RAW_WHEP ms` 仍 15,005 ms；日志显示 `checking→connected` 本身 15 s（ICE 连通/重试），不是 gather；适配层 30 s 超时容忍 |
| 流事件修复 | `adapter_common.listStreams` 支持真实 `{code:0,data:{streams}}`；E2E Zego `roomStreamUpdate ADD e2e`、Agora `user-published` (`e2e video/audio`, `zego-browser-pub video`) 恢复 |
| 质量上报 | Zego `publishQualityUpdate`/`playQualityUpdate` 每 2 s（`getStats`，`qualityMs` 可配）；stop/destroy 清理；Node 测试 40 assertions |
| E2E | `errors:[]`；Zego 解码320×240 + WHIP 发布成功；Agora subscribe/play 320×240、本地采集/设备枚举成功 |
| 文档 | 新增 `OPTIMIZATION_1_18_0_2026-12-17.md`、`RELEASE_NOTES_1_18_0.md`、本文件；更新 `ADAPTERS.md`、README、CHANGELOG、docs 索引 |

## 2. 关键结果

| 指标 | 结果 |
|---|---|
| 适配层 Node 测试 | **40 assertions passed**（新增 publish/play quality 断言、真实 `/api/streams` 响应结构） |
| 浏览器 E2E | `errors:[]`；Zego streamEvents ADD e2e；Agora published e2e video/audio + zego-browser-pub video；双方解码 320×240；Zego WHIP 发布成功 |
| ICE WARN | fe80 link-local 绑定 WARN 消除；总 WARN 42 → 16 |
| WHEP 首答 | 仍 15,005 ms（checking→connected 15 s）；未达成 <1 s，已诚实记录根因与下一步 |
| 全量 Rust 测试 | **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过 |

## 3. 验证与门禁

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；适配层 Node 40 assertions；
- `release_check.ps1 -Version 1.18.0` → READY；
- Kiri release 构建 19m37s；E2E 脚本清理 server/ffmpeg/chromium/profile；
- 测试后清理 Kiri 临时日志/profile，sysctl 恢复默认。

## 4. 升级/回滚

- 从 1.17.x 直接替换二进制；WebRTC ICE 默认过滤 link-local；`M7S_WEBRTC_IPV6=1` 恢复全部地址；
- 适配层：`listStreams` 修复、Zego 质量事件新增（`qualityMs` 默认 2000）；
- 回滚到 `v1.17.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_18_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.18.0`；
- 文档：`docs/OPTIMIZATION_1_18_0_2026-12-17.md`、`docs/ADAPTERS.md`、`docs/RELEASE_NOTES_1_18_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 代码/脚本：`crates/m7s-plugin-webrtc/src/{lib,whep,whip}.rs`、`web/adapters/{adapter_common.js,zego/index.js,test/adapters.test.cjs}`、`tools/adapter_browser_e2e_kiri.sh`、`tools/cdp_adapter_e2e.mjs`；
- 测试/基线：`tests/`（376 项）、`tools/independent_viewers_*`、`Dockerfile`、`deploy/`、`config/`、`docs/`。
