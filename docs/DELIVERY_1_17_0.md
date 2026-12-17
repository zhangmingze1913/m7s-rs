# m7s-rs v1.17.0 交付说明（Agora/Zego 适配层真实浏览器 E2E、内嵌同源资源、余项评估）

日期：2026-12-17  
版本：`1.17.0`  
Tag / Release：`v1.17.0`  
基线：[DELIVERY_1_16_0.md](DELIVERY_1_16_0.md)、[DELIVERY_1_15_0.md](DELIVERY_1_15_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 本轮工作

| 项 | 内容 |
|---|---|
| 同源内嵌资源 | `src/http.rs` 新增 `/adapters/adapter_common.js`、`/adapters/zego.js`、`/adapters/agora.js`、`/adapters/e2e.html`（`include_str!`） |
| 浏览器 E2E | `tools/adapter_e2e.html` + `cdp_adapter_e2e.mjs` + `adapter_browser_e2e_kiri.sh`：ffmpeg 真实 H264/AAC 推流 `live/e2e`；Chromium headless fake camera/mic，禁用 mDNS local-IP hiding |
| 关键修正 | WHEP 首答本机约 **15 s** → 适配层 WHEP/WHIP 信令超时 **10→30 s**、`waitConnected` **8→15 s**；Chromium 需 `--disable-features=WebRtcHideLocalIpsWithMdns` |
| 浏览器结果 | Zego：登录成功、WHEP 解码 320×240（audio+video）、WHIP 发布 `zego-browser-pub` 成功；Agora：join/state 事件、subscribe/play 解码 320×240、本地采集 audio+video、cameras=1；`errors:[]` |
| allocator | Kiri 为 musl，无 libjemalloc/离线 jemalloc crate；30K 410 MB、50K 789 MB 已达标；切换收益未证明，记录不切换 |
| 余项 | 100K 需第二台独立压测机；自动 Opus→AAC 未实现；IDR 列表不引入；质量事件/错误码/Web Audio 增益未覆盖 |
| 文档 | 新增 `OPTIMIZATION_1_17_0_2026-12-17.md`、`RELEASE_NOTES_1_17_0.md`、本文件；更新 `ADAPTERS.md`、README、CHANGELOG、docs 索引 |

## 2. 关键结果

| 指标 | 结果 |
|---|---|
| Zego 适配器 E2E | `loginRoom` errorCode=0；`startPlayingStream("e2e")` WHEP 解码 **320×240**（decodedFrames=true，tracks audio+video）；`createZegoStream` + `startPublishingStream` 发布成功（tracks audio+video） |
| Agora 适配器 E2E | join uid=agora-browser，states CONNECTING→CONNECTED→DISCONNECTED；`subscribe` video + `track.play` 解码 **320×240**；本地 audio+video、cameras=1 |
| E2E errors | `[]`（页面结果）；服务端应用 0 ERROR/panic，WARN 为 webrtc-rs IPv6 link-local 重试 |
| RAW WHEP 诊断 | `{"status":201,"bytes":3239,"ms":15006,"state":"connected"}` → 信令超时调整依据 |
| Node 适配层测试 | 38 assertions passed（common/zego/agora） |
| 全量 Rust 测试 | **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过 |

## 3. 验证与门禁

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；适配层 Node 38 assertions；
- `release_check.ps1 -Version 1.17.0` → READY；
- Kiri release 构建 20m33s；E2E 脚本清理 server/ffmpeg/chromium/profile；
- 测试后清理 Kiri 临时日志/profile，环境恢复默认。

## 4. 升级/回滚

- 从 1.16.x 直接替换二进制；新增 `/adapters/*` 静态路由与 `tools/` 测试脚本；无配置/协议变化；
- 适配层 WHEP/WHIP 信令超时默认 30 s、连接等待 15 s（原 10 s/8 s）；可按需传 `signalingTimeoutMs`；
- 回滚到 `v1.16.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_17_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.17.0`；
- 文档：`docs/OPTIMIZATION_1_17_0_2026-12-17.md`、`docs/ADAPTERS.md`、`docs/RELEASE_NOTES_1_17_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 适配层/E2E：`web/adapters/*`、`tools/adapter_e2e.html`、`tools/cdp_adapter_e2e.mjs`、`tools/adapter_browser_e2e_kiri.sh`；
- 测试/脚本/基线：`tests/`（376 项）、`tools/independent_viewers_*`、`Dockerfile`、`deploy/`、`config/`、`docs/`。
