# m7s-rs v1.26.0 交付说明（G.711 PCMU/PCMA→AAC + 容量回归对标）

日期：2026-12-19  
版本：`1.26.0` · tag / Release：`v1.26.0`  
上一版：[DELIVERY_1_25_0.md](DELIVERY_1_25_0.md)；详细报告：[OPTIMIZATION_1_26_0_2026-12-19.md](OPTIMIZATION_1_26_0_2026-12-19.md)、
[RELEASE_NOTES_1_26_0.md](RELEASE_NOTES_1_26_0.md)

## 1. 本轮实现

| 项 | 内容 | 验证 |
|---|---|---|
| WHIP PCMU→AAC | `g711.rs` μ-law 解码 → s16le 8k mono → ffmpeg AAC 48k stereo → ADTS→FLV AAC；`whip.rs` 音频按 mime/payload_type 分流（0=PCMU） | Chromium fake mic PCMU：`video=h264 audio=aac bytes=177279 idr=5`；FLV 解码 H264 640×480 + AAC-LC 48000 Hz stereo |
| WHIP PCMA→AAC | A-law 解码同一管线（payload 8 / `audio/PCMA`） | Chromium fake mic PCMA：`video=h264 audio=aac bytes=164419 idr=4`；FLV 解码 H264 640×480 + AAC-LC 48000 Hz stereo |
| 静态 payload 兼容 | PCMU 的 TrackRemote mime 为空 → 按 payload_type 回退；空 mime 可由首包 RTP payload_type 判定 μ/A | 服务端日志 `codec=pcmu mime=`、`codec=pcma mime=audio/PCMA` |
| 单元测试 | `g711.rs` 3 tests（已知值/对称/解码长度） | 全量 **392 passed**（389+3） |

## 2. v1.26.0 容量回归（默认分配器，Kiri 4 vCPU / 3.9 GB）

| 场景 | 结果 | 峰值 RSS | 错误 |
|---|---|---|---|
| 30K HTTP-FLV 观众 | `30000/30000`，bytes 346,073,136，max_connect 12,680 ms，CPU 4,270 ticks，API 2.786 ms | 444,084 KB（433.7 MB） | failed 0 / read_errors 0 / server_log_errors 0 |
| 8K 流 + 8K 观众（80 组） | 80 组 × 100/100 全部通过，fd 8020，CPU 2,252 ticks | 688,208 KB（672 MB） | failed 0 / read_errors 0 / server_log_errors 0 |
| 24K 高码率扇出 | `24000/24000`，bytes 20,687,165,062，max_connect 3,438 ms，CPU 4,938 ticks，API 3.507 ms | 706,368 KB（689.8 MB） | failed 0 / read_errors 0 / server_log_errors 0 |

- 与历史对比：30K 峰值 431,664 KB（421.5 MB，v1.22）→444,084 KB（433.7 MB），+2.9%；8K 632→672 MB（+6.3%），
  均为负载/系统缓存波动；v1.25/v1.26 未改观众热路径，全量 0 错误保持一致；
- 50K/60K/100K 等硬件容量边界沿用 [THRESHOLD_1_22_0](THRESHOLD_1_22_0_2026-12-18.md)，本轮未重跑；
- 测试后已恢复 sysctl（somaxconn=4096、tcp_max_syn_backlog=256、tcp_tw_reuse=2、ip_local_port_range=32768-60999）。

## 3. WebRTC/适配层回归（v1.26 默认二进制）

- 适配层 Chromium E2E：`prewarmMs 171 / playMs 162 / subscribeMs 168`、`errors: []`；Zego 320×240 + 发布；
  Agora 320×240；RAW_WHEP `201 / ms 14 / connected`；5 条已知 ICE `pingAllCandidates` WARN（0 ERROR）；
- `whip_first_probe_kiri.sh`：WHIP `respMs 385 / totalMs 398`；WHEP `respMs 158 / totalMs 169`；
- `browser_opus_whip_kiri.sh`（`AUDIO=opus`）：`video=h264 audio=aac bytes=168419 idr=5`；FLV 解码 H264 640×480 +
  AAC-LC 48000 Hz stereo；
- `feature_1_24_e2e_kiri.sh`：tcpdump 8 包/1071 B、二进制 pcap 4 包/482 B；IDR `idr_count=5 last_idr_ms=3960`；
  ffmpeg WHIP H264+Opus → FLV `h264 320×240 + AAC-LC 48000 Hz`；2 条已知 ICE WARN。

## 4. 代码与发布

- 代码：`crates/m7s-plugin-webrtc/src/{g711.rs,whip.rs,lib.rs}`、`tools/browser_opus_whip.html`、
  `tools/browser_opus_whip_kiri.sh`、`tests/config_snapshot.rs`（v1.25）、`Cargo.toml` 1.26.0；
- 测试/门禁：**392 passed, 0 failed**、Node 55 assertions、fmt/clippy `-D warnings`、
  `release_check.ps1 -Version 1.26.0` READY；
- 文档：OPTIMIZATION_1_26_0_2026-12-19.md、RELEASE_NOTES_1_26_0.md、本文件；README/CHANGELOG/docs index；
- 发布：commit/tag `v1.26.0`，main 推送，GitHub Release `v1.26.0`；测试后清理 Kiri 进程/临时日志与仓库 data/temp。

## 5. 仍不在范围/未覆盖

- 真实物理摄像头/麦克风、多浏览器（Firefox/Safari/真实桌面）E2E：仅 Chromium headless + fake device；
  本轮 `apk add firefox` 两次因 Alpine 镜像 APKINDEX TLS/IO 抖动失败（未安装，未做 Firefox 实测）；
- 直接 POST SDP 仅协商 VP8 的 WHIP 视频（适配层已强制 H.264）；WHIP 视频只解 H.264；
- 50K/60K/100K 多机极限（既有硬件边界）。
