# m7s-rs v1.28.0 交付说明（Firefox 多浏览器 E2E + audio-only WHEP 修复）

日期：2026-12-19  
版本：`1.28.0` · tag / Release：`v1.28.0`  
上一版：[DELIVERY_1_27_0.md](DELIVERY_1_27_0.md)；详细报告：[OPTIMIZATION_1_28_0_2026-12-19.md](OPTIMIZATION_1_28_0_2026-12-19.md)、
[RELEASE_NOTES_1_28_0.md](RELEASE_NOTES_1_28_0.md)

## 1. 本轮实现

| 项 | 内容 | 验证 |
|---|---|---|
| Firefox 160 多浏览器 E2E | Alpine firefox-160 musl 安装；root `XDG_RUNTIME_DIR`；fake media prefs + mDNS 关闭；result_sink + serve_tools 同源代理 | Firefox WHEP audio-only：201、connected、inbound 16,065 B/150 包、ms 2826；Firefox WHIP audio-only：201、connected |
| Firefox WHIP audio-only | Opus(PT109) → 服务端 Opus→AAC → FLV AAC | stream `video:"" audio:aac bytes:17720`；FLV 解码 `AAC-LC 48000 Hz stereo`；`WHIP Opus->AAC start ... mime=audio/opus channels=2` |
| **audio-only WHEP 修复** | `whep.rs`: `stream_has_video = cache.any(tag_type==9)`；仅视频流才 `add_track(video_track)`；video transceiver 无视频时 Inactive | Firefox WHEP 201/connected；Chrome 视频 WHEP/适配层 E2E 回归 `errors: []`、`prewarm 296/play 154/subscribe 155` |
| 工具 | `tools/firefox_e2e_kiri.sh`、`result_sink.mjs`；`serve_tools.mjs` 代理 /webrtc /api /flv /adapters /whip /whep；`whep_v6_probe.html`/`browser_opus_whip.html` report/offer/video/base 参数 | — |

## 2. Firefox 实测明细

- **WHEP（`live/ffaudio`，audio-only）**：`whep_status 201`；`events: gather-done172, fetch-done271,
  setRemote-start274, setRemote-done282, ice:checking295, ice:connected297`；`state connected`；
  `inbound_bytes 16065, inbound_packets 150, ms 2826`；
- **WHIP（audio-only）**：`status 201`、`answerMid m=audio 9 UDP/TLS/RTP/SAVPF 109 0 8`、
  `state connecting→connected`；stream `video:"" audio:aac bytes:17720`；FLV 解码 `Audio: aac (LC), 48000 Hz, stereo`；
- Firefox 160 的 offer：视频 120/124/121/125/99/100/123/122/119（VP8/VP9/AV1，无 H264）；音频 109 Opus、G722、PCMU、PCMA。

## 3. 回归与门禁

- Chrome 适配层 E2E：`prewarmMs 296 / playMs 154 / subscribeMs 155`、`errors: []`；RAW_WHEP `201 / ms 15 / connected`；
- 全量 Rust **392 passed, 0 failed**（无新增单测）；Node 55 assertions；fmt/clippy；`release_check -Version 1.28.0` READY；
- v1.26 容量回归（30K 433.7 MB / 8K 672 MB / 24K 689.8 MB，0 错误）与 v1.27 码本过滤结论适用（本轮仅 WHEP audio-only 分支）。

## 4. 仍不在范围

- Firefox Linux 无 H264 解码/编码：Firefox H264 视频 WHEP/WHIP 未通过（客户端限制）；仅验证 Firefox 音频 WHEP 与 audio-only WHIP；
- 真实物理摄像头/麦克风未覆盖（均 fake device）；
- 仅协商 VP8/VP9/AV1 的 WHIP 视频 ingest 仍不支持；50K/60K/100K 多机硬件阈值沿用既有边界。

## 5. 发布

- 代码：`crates/m7s-plugin-webrtc/src/whep.rs`（audio-only WHEP）、`tools/{firefox_e2e_kiri.sh,result_sink.mjs,serve_tools.mjs,whep_v6_probe.html,browser_opus_whip.html,browser_opus_whip_kiri.sh}`、
  `Cargo.toml` 1.28.0；
- 文档：OPTIMIZATION_1_28_0_2026-12-19.md、RELEASE_NOTES_1_28_0.md、本文件；README/CHANGELOG/docs index 更新；
- commit/tag `v1.28.0`、main 推送、GitHub Release `v1.28.0`；测试后清理 Kiri 进程/日志/Firefox profile 与仓库 data/temp。
