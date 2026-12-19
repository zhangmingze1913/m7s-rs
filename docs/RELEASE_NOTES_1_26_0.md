# m7s-rs v1.26.0 Release Notes

日期：2026-12-19。本轮补齐 WHIP 音频互操作：**PCMU(μ-law)/PCMA(A-law) → AAC 自动转码**，并以默认分配器
v1.26.0 二进制重新执行核心容量场景回归（30K 观众、8K 流、24K 高码率扇出）与 WebRTC 端到端复测。

## 1. WHIP G.711 PCMU/PCMA → AAC

- 新增 `crates/m7s-plugin-webrtc/src/g711.rs`：ITU-T G.711 μ-law / A-law → 16-bit PCM 解码；
  `decode_ulaw`/`decode_alaw`/`decode_payload`；3 项单元测试（μ-law 已知值与符号对称、A-law 已知值与对称、
  160B RTP payload → 320B s16le PCM）。
- `whip.rs` 音频分流扩展：`audio/opus`→Ogg Opus→ffmpeg AAC；`audio/pcmu`→μ-law；`audio/pcma`→A-law；
  G.711 RTP payload 解码为 s16le 8 kHz mono → ffmpeg `-f s16le -ar 8000 -ac 1 -i pipe:0 ... AAC 48k stereo` →
  ADTS 解析 → FLV AAC 标签（沿用 ASC `0xAF 00 11 90` 与时间戳逻辑）。
- **webrtc-rs 静态 payload 兼容**：实测 PCMU(0) 的 `TrackRemote.codec().capability.mime_type` 为空；
  分流按 mime **或 payload_type 回退**（0=PCMU、8=PCMA、111=Opus），空 mime 时还可从首包 RTP header
  payload_type 判定；日志记录 `WHIP G.711->AAC start ... codec=pcmu|pcma mime=...`。
- 测试页 `tools/browser_opus_whip.html` 支持 `?audio=opus|pcmu|pcma`（`RTCRtpSender.getCapabilities('audio')` +
  `setCodecPreferences`）；`browser_opus_whip_kiri.sh` 支持 `AUDIO=` 环境变量。
- **实测**（Chromium headless fake mic/camera + v1.26.0 默认二进制）：
  - PCMU：`/api/streams` `video=h264 audio=aac bytes=177279 idr=5`；FLV ffmpeg 解码
    `Video: h264 640x480` + `Audio: aac (LC), 48000 Hz, stereo`；服务端 `codec=pcmu mime=`（payload 0 回退）；
  - PCMA：`video=h264 audio=aac bytes=164419 idr=4`；FLV 解码 `h264 640x480 + AAC-LC 48000 Hz stereo`；
    服务端 `codec=pcma mime=audio/PCMA`；
  - Opus 回归：`video=h264 audio=aac bytes=168419 idr=5`；FLV 解码同为 H264 640×480 + AAC-LC 48k。

## 2. v1.26.0 容量回归（Kiri 4 vCPU / 3.9 GB，default features，未启 jemalloc）

- **30K 观众**：`30000/30000`、failed 0、read_errors 0、bytes 346,073,136、max_connect_ms 12,680；
  峰值 RSS 444,084 KB（433.7 MB）、CPU 4,270 ticks、fds 120、API 2.786 ms、server_log_errors 0；
- **8K 流 + 8K 观众**（`EXTREME_GROUPS=80`）：80 组全部 100/100、failed 0、read_errors 0；
  峰值 RSS 688,208 KB（672 MB）、fds 8020、CPU 2,252 ticks、server_log_errors 0；
- **24K 高码率扇出**（100 路 × 4000 B/40 ms）：`24000/24000`、failed 0、read_errors 0、bytes 20,687,165,062、
  max_connect_ms 3,438；峰值 RSS 706,368 KB（689.8 MB）、fds 120、CPU 4,938 ticks、server_log_errors 0；
- 说明：v1.25/v1.26 未改观众热路径；30K/8K 峰值较高相对 v1.22（431.7/632 MB）为运行波动（+2.9%/+6.3%），
  全量连接与 0 错误结果保持一致；50K/60K/100K 等硬件容量边界沿用 THRESHOLD_1_22_0，本轮未重跑。

## 3. WebRTC/适配层回归

- 适配层 Chromium E2E：`prewarmMs 171 / playMs 162 / subscribeMs 168`、`errors: []`；Zego 320×240 解码+发布；
  Agora 320×240 播放；RAW_WHEP `201, ms 14, connected`；5 条已知 `webrtc_ice pingAllCandidates` WARN（0 ERROR/panic）；
- `whip_first_probe_kiri.sh`：WHIP `respMs 385 / totalMs 398`；WHEP `respMs 158 / totalMs 169`（v1.25 根因修复保持）；
- `feature_1_24_e2e_kiri.sh`：tcpdump json 8 包/1071 B、二进制 pcap 4 包/482 B；IDR `idr_count=5 last_idr_ms=3960`；
  ffmpeg WHIP H264+Opus → FLV 解码 `h264 320×240 + AAC-LC 48000 Hz`；仅 2 条已知 ICE WARN。

## 4. 测试与发布

- 全量 Rust 测试 **392 passed, 0 failed**（+3 G.711）；Node 适配层 **55 assertions**；
- `cargo fmt --check`、clippy `-D warnings`、`release_check.ps1 -Version 1.26.0` → READY；
- 文档：OPTIMIZATION_1_26_0_2026-12-19.md、本文件、DELIVERY_1_26_0.md；更新 README/CHANGELOG/docs index；
- 版本 v1.26.0；tag/release `v1.26.0`；main 同步推送。

## 5. 仍不在本轮范围

- 真实物理摄像头/麦克风、多浏览器（Firefox/Safari/真实桌面 Chrome）E2E：本环境仅 Chromium headless + fake device；
  本轮两次 `apk add firefox` 均因 Alpine 镜像 APKINDEX TLS/IO 失败而未安装；
- 直接 POST SDP 且仅协商 VP8 的 WHIP 视频 ingest（适配层已强制 H.264）；WHIP 视频只解 H.264；
- 50K/60K/100K 多机硬件阈值（沿用既有报告边界）。
