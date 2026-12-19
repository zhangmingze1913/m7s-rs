# m7s-rs v1.25.0 交付说明（WebRTC 根因修复）

日期：2026-12-19  
版本：`1.25.0` · tag / Release：`v1.25.0`  
上一版：[DELIVERY_1_24_0.md](DELIVERY_1_24_0.md)、详细报告：[OPTIMIZATION_1_25_0_2026-12-19.md](OPTIMIZATION_1_25_0_2026-12-19.md)、
[RELEASE_NOTES_1_25_0.md](RELEASE_NOTES_1_25_0.md)

## 1. 本轮改动

| 问题 | 根因 | 修复 | 实测 |
|---|---|---|---|
| WHEP 每次 ~15 s | WHEP HTTP handler 写完 201 后等 ICE Connected（≤20 s）才返回；代理等待 `Connection: close` EOF 才转发 answer；浏览器 15 s 后才开始 ICE | `respond_created` 后立即返回，连接等待+audio/video feed 全部移入 `tokio::spawn` | 全新 WHEP 17,668→**2,659 ms**（fetch-done 15,153→**146 ms**）；WHIP-first 后 WHEP **15,129→152 ms**；适配层 prewarm/play/subscribe **165/155/142 ms**；RAW_WHEP ms 9；`errors: []` |
| 浏览器 WHIP 默认 VP8 视频不入流 | 适配层误用不存在的 `RTCPeerConnection.getCapabilities`，H264 偏好未生效 | 改用 `RTCRtpSender.getCapabilities("video")` + `setCodecPreferences(H264)`（`adapter_common.js`、测试页） | 浏览器 fake camera H264 + Opus → `video=h264 audio=aac`；FLV 解码 `h264 640×480 20fps + AAC-LC 48000 Hz stereo` |
| FLV 晚加入/视频 config 刷新丢 AAC ASC | `push_hub_start_tag` 视频 config 到达时 `config_batch.clear()` 只写视频 config | 从 `Stream::config_snapshot()` 重建 `config_batch`（含音频 ASC）；hub 启动预填 | 修复后 FLV 解码 AAC 48000 Hz；`tests/config_snapshot.rs` 2 项回归测试 |
| 浏览器 A/V 播放缺音频 48k | 同上（AAC ASC 缺失时 ffmpeg 按 FLV header 误判 44.1k） | 同上 | 修复后 `Audio: aac (LC), 48000 Hz, stereo` |

## 2. 代码/测试

- 修改：`crates/m7s-plugin-webrtc/src/whep.rs`（后台任务化）、`src/http_flv.rs`（config_batch 重建）、
  `web/adapters/adapter_common.js`（H264 codec preference）、`tools/browser_opus_whip.html`（音视频+H264）、
  `tools/whep_v6_probe.html`（事件时间线/调试参数）；`Cargo.toml` 1.25.0；
- 新增：`tests/config_snapshot.rs`（2 tests）、`tools/whep_dir_probe_kiri.sh`、`tools/flv_probe.mjs`；
- 测试：**389 passed, 0 failed**；Node **55 assertions**；fmt/clippy `-D warnings`；gate READY；
- 诊断用 STUN 抓包/解码脚本已清理（结论记录在 OPTIMIZATION_1_25_0）。

## 3. 端到端证据（Kiri Alpine，Chromium headless 158 + ffmpeg 8.1.4）

- `tools/whep_dir_probe_kiri.sh`：`ms 2659`, `events: gather-done137, fetch-done146, setRemote-start147, setRemote-done153`；
- `tools/whip_first_probe_kiri.sh`：WHIP `respMs449/totalMs456`；WHEP `respMs145/totalMs152`；
- `tools/adapter_browser_e2e_kiri.sh`：`prewarmMs 165, playMs 155, subscribeMs 142, errors: []`；Zego/Agora 320×240；RAW_WHEP `ms 9`；
- `tools/browser_opus_whip_kiri.sh`：`video:h264 audio:aac bytes162674 idr4`；FLV 解码 `Video: h264 640x480 20fps` + `Audio: aac (LC), 48000 Hz, stereo`；
- `tools/feature_1_24_e2e_kiri.sh`（v1.24 功能回归）：tcpdump 8 包/1071 B；IDR `idr_count=5 last_idr_ms=3960`；ffmpeg WHIP A/V FLV `Audio: aac (LC), 48000 Hz, stereo`。

## 4. 文档

- 新增 `OPTIMIZATION_1_25_0_2026-12-19.md`、`RELEASE_NOTES_1_25_0.md`、本文件；
- 更新 README（v1.25、389 测试、WHEP 15 s 已修复、浏览器 WHIP H264+AAC、已知限制）、CHANGELOG、docs/README、
  ADAPTERS.md、WEBRTC.md、FAQ.md（历史分析标注 v1.25 根因/修复）。

## 5. 仍不在本轮范围（排除硬件环境外仍受环境/范围限制）

- 真实物理摄像头/麦克风、多浏览器（Firefox/Safari/真实桌面 Chrome）E2E：本环境仅 Chromium headless + fake device；
- 直接 POST SDP 且只协商 VP8 的 WHIP 视频 ingest；PCMU/PCMA→AAC；
- 多机 100K、更高扇出等硬件容量阈值（沿用 THRESHOLD_1_22_0 边界）。
