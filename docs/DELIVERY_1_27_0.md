# m7s-rs v1.27.0 交付说明（WHIP 服务端码本收敛：H.264 + Opus/PCMU/PCMA）

日期：2026-12-19  
版本：`1.27.0` · tag / Release：`v1.27.0`  
上一版：[DELIVERY_1_26_0.md](DELIVERY_1_26_0.md)；详细报告：[OPTIMIZATION_1_27_0_2026-12-19.md](OPTIMIZATION_1_27_0_2026-12-19.md)、
[RELEASE_NOTES_1_27_0.md](RELEASE_NOTES_1_27_0.md)

## 1. 改动

| 项 | 内容 | 验证 |
|---|---|---|
| WHIP 服务端码本收敛 | `whip.rs::register_whip_codecs`：视频仅 H.264（42001f/42e01f/640032；其他 H264 profile mime 模糊匹配）；音频仅 Opus(111)/PCMU(0)/PCMA(8)；不再注册 VP8/VP9/AV1/G.722 | 直接 SDP（`H264=0`）answer `m=video ... 102 108`、`m=audio ... 111 0 8`；无 VP8/VP9/AV1 |
| 直接 SDP 浏览器 A/V | 不再依赖客户端 `setCodecPreferences`；标准 `createOffer()` 的 VP8-first offer 自动被 answer 成 H.264 | `browser-opus {"video":"h264","audio":"aac","bytes":172853,"idr":5}`；FLV 解码 `H264 640×480 + AAC-LC 48000 Hz stereo` |
| PCMU + 过滤 | `AUDIO=pcmu H264=1`：answer 音频仅 0、视频 102/108 | `bytes=186462 idr=5`；FLV 解码 `H264 640×480 + AAC-LC 48000 Hz stereo` |
| 回退 | `M7S_WHIP_ALL_CODECS=1` 恢复 Pion 默认全部码本（legacy/debug；VP8 仍无 ingest） | 代码路径保留 |
| 兼容 | ffmpeg WHIP（不同 H264 PT/fmtp）+ Opus | `opus_stream video=h264 audio=aac idr_count=24`；FLV `H264 320×240 + AAC-LC 48k` |

## 2. 回归结果（v1.27.0 默认二进制）

- 直接 SDP（`H264=0`）：`video=h264 audio=aac`，FLV 解码 H264 640×480 + AAC-LC 48k；
- PCMU（`H264=1`）：`video=h264 audio=aac`，FLV 同上；
- `feature_1_24_e2e_kiri.sh`：tcpdump 8 包/1071 B、二进制 pcap 4 包/482 B；IDR `idr_count=5 last_idr_ms=3960`；
  ffmpeg WHIP A/V FLV `H264 320×240 + AAC-LC 48000 Hz`（2 条已知 ICE WARN）；
- 适配层 Chromium E2E：`prewarmMs 221 / playMs 183 / subscribeMs 165`、`errors: []`；RAW_WHEP `201 / ms 19 / connected`；
- `whip_first_probe_kiri.sh`：WHIP-first `respMs 1146 / totalMs 1156`（server 日志 WHIP RTP 正常）；
  WHEP-after `respMs 146 / totalMs 155`；
- 测试：**392 passed, 0 failed**（无新增单测）、Node 55 assertions、fmt/clippy、`release_check -Version 1.27.0` READY；
- 容量：v1.26 已用默认二进制实测 30K/8K/24K 全量 0 错误（30K 433.7 MB、8K 672 MB、24K 689.8 MB；24K 20.69 GB），
  v1.27 仅改 WHIP 码本注册，未改热路径，结论沿用。

## 3. 仍未覆盖

- 仅协商 VP8/VP9/AV1 的 WHIP 客户端（offer 不含 H.264）无法视频 ingest；服务端不做 VP8→H.264 转码；
- 多浏览器/真实物理摄像头：本轮下载 Firefox 162 Linux + 安装 gcompat，但官方 glibc 构建在 Alpine musl+gcompat 下
  仍因 `__fprintf_chk` 重定位失败无法启动；`apk add firefox` 因 APKINDEX TLS/IO 失败。仅 Chromium headless +
  fake device 实测；
- 50K/60K/100K 多机硬件阈值沿用既有边界。

## 4. 发布

- 代码：`crates/m7s-plugin-webrtc/src/whip.rs`、`tools/browser_opus_whip.html`、`tools/browser_opus_whip_kiri.sh`、
  `tools/cdp_text.mjs`（DEBUG）、`Cargo.toml` 1.27.0；
- 文档：新增 OPTIMIZATION_1_27_0_2026-12-19.md、RELEASE_NOTES_1_27_0.md、本文件；更新 README/CHANGELOG/docs index/WEBRTC；
- commit/tag `v1.27.0`、main 推送、GitHub Release `v1.27.0`；测试后清理 Kiri 进程/日志/临时文件与 Firefox 下载物。
