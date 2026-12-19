# m7s-rs v1.25.0 Release Notes

日期：2026-12-19。本轮针对 v1.24.0 剩余的两项**非硬件依赖** WebRTC 问题做根因修复与完整复测：
**WHEP 每次连接约 15 s**、**浏览器 WHIP 默认 VP8 视频不入流 / 音视频 FLV 晚加入缺 AAC 配置**。

## 1. WHEP 15 s 根因修复（`whep.rs`）

- **根因**：`WHEP handle()` 写完并 flush `201` 后，仍在 HTTP handler 内等待 ICE `Connected`（最多 20 s）才
  spawn 音视频 feed；`/webrtc/whep` 代理对 `Connection: close` 响应需等 EOF 才转发，浏览器 ~15 s 后才收到
  answer，其 ICE 检查只能等 15 s 回退计时。
- **证据**：浏览器事件 `fetch-done 15153 ms`（修复前）/ `146 ms`（修复后）；STUN 抓包显示 WHEP server REQ →
  browser OK 后静默 15 s 才出现 browser 自己的 REQ（WHIP 对照 5 ms）；修复前 `gather-done 148 ms`。
- **修复**：`respond_created` 后立即返回；把等待连接 + `audio_feed` + 视频 feed（cache/实时）全部放入
  `tokio::spawn` 后台任务，HTTP 连接随即关闭。媒体订阅/缓存/清理逻辑不变。
- **实测**：
  - 全新浏览器 WHEP：**17,668 → 2,659 ms**（fetch-done 15,153 → **146 ms**）；
  - 全新浏览器 WHIP-first → WHEP：WHIP total 449/456 ms；WHEP **15,129 → 152 ms**（resp 145 ms）；
  - 适配层 Chromium E2E：prewarm **15,241 → 165 ms**、play **15,155 → 155 ms**、subscribe **15,157 → 142 ms**；
    `errors: []`；RAW_WHEP `ms 9`；Zego 320×240 解码/发布、Agora 320×240 播放保持通过。
- 顺带确认：`M7S_WEBRTC_IPV6`/`M7S_WEBRTC_PUBLIC_IP`/接口过滤等既有行为不变；NAT/ICE-lite/answer 方向等
  阴性实验未合入（见 OPTIMIZATION_1_25_0）。

## 2. 浏览器 WHIP 音视频端到端（H.264 + Opus→AAC）

- 修复适配层 `whipPublish` 与测试页对 `RTCRtpSender.getCapabilities("video")` 的使用（此前误用不存在的
  `RTCPeerConnection.getCapabilities` 被 catch 吞掉），通过 `setCodecPreferences` 仅保留 H.264，Chromium
  fake camera 不再协商 VP8；音频仍 Opus → 服务端 Ogg→ffmpeg→AAC。
- 修复 HTTP-FLV hub：`push_hub_start_tag` 收到视频 config 时不再只保留视频 config，而是从
  `Stream::config_snapshot()` 重建，保留 AAC AudioSpecificConfig；hub 启动时同样预填（覆盖晚加入观众）。
- **实测**（真实 Chromium headless，`browser_opus_whip_kiri.sh`）：
  `video=h264 audio=aac bytes=162674 idr=4`；FLV ffmpeg 解码：
  `Video: h264 (Constrained Baseline) 640x480 20 fps` + `Audio: aac (LC), 48000 Hz, stereo`。
- 兼容：ffmpeg WHIP H264+libopus → FLV `Audio: aac (LC), 48000 Hz, stereo` 回归通过；v1.24 tcpdump/IDR/
  Opus→AAC/错误码/WebAudio/jemalloc 功能保持。

## 3. 测试与门禁

- 新增 `tests/config_snapshot.rs`（2 tests）：音频+视频 sequence header 同时存在；视频 config 刷新保留 AAC ASC →
  全量 **389 passed, 0 failed**；Node 适配层 **55 assertions**；
- `cargo fmt --check`、clippy `-D warnings`、`release_check.ps1 -Version 1.25.0` → READY；
- 文档：新增 OPTIMIZATION_1_25_0_2026-12-19.md、本文件、DELIVERY_1_25_0.md；更新 README、CHANGELOG、
  docs/README、ADAPTERS.md、WEBRTC.md、FAQ（历史 v1.18–v1.23 报告保留并标注已被 v1.25 修复）。

## 4. 仍不在本轮范围

- 真实物理摄像头/麦克风与多浏览器（Firefox/Safari/真实桌面 Chrome）E2E（本环境仅 Chromium headless fake device）；
- 直接 POST SDP 且只协商 VP8 的 WHIP 视频 ingest（适配层已强制 H.264；服务端视频仍只解 H.264）；PCMU/PCMA→AAC；
- 多机 100K、更高扇出等硬件/多机容量评估（见 THRESHOLD_1_22_0）。
