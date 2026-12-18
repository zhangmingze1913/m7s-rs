# m7s-rs v1.24.0 交付说明（差异功能实现）

日期：2026-12-18（验证跨至 12-19）  
版本：`1.24.0`  
Tag / Release：`v1.24.0`  
基线：[DELIVERY_1_23_0.md](DELIVERY_1_23_0.md)、[OPTIMIZATION_1_24_0_2026-12-18.md](OPTIMIZATION_1_24_0_2026-12-18.md)

## 1. 本轮实现（对应此前"已知限制"）

| 项 | 实现 | 实测 |
|---|---|---|
| tcpdump 501 | `src/tcpdump.rs` + `/debug/api/tcpdump`（admin、有界、pcap/json、缺二进制 501/权限 403） | json 8 包/1071B（魔数 d4c3b2a1）；二进制 200/4 包/482B |
| 独立 IDR 列表 | `Stream.idr_index`（≤64 条）+ `idr_count/last_idr_ms/idr_list/latest_idr_ts`；`cache_snapshot` 优先使用 | RTMP H264：`idr_count=5 last_idr_ms=3960`；brief 字段 |
| 自动 Opus→AAC | WHIP 音频分流 → Ogg Opus muxer → ffmpeg AAC → ADTS→FLV AAC（ASC 修正）；`config_snapshot` 修复 FLV hub 迟到观众缺 ASC | H264+Opus WHIP → FLV 解码 `Audio: aac (LC), 48000 Hz, stereo`；浏览器 audio-only `audio_codec=aac` |
| 细粒度错误码 | `ERROR_CODES`(1001..1012)/`classifyHttp`/`adapterError`；Zego `error`、Agora `exception` | Node 55 assertions（含 403/404 映射与事件） |
| Web Audio 增益 | `AgoraTrack.setVolume` 经 AudioContext→GainNode（gain=vol/100）、静音元素、close 释放、回退 | Node mock：0.4 增益、钳制 100、muted、close |
| jemalloc | `[features] jemalloc`（无新 crate、Linux 链接系统 libjemalloc、非 Linux no-op） | `--features jemalloc` 构建成功；30K 全量 0 错误，峰值 450.6 MB（vs 421.5 MB 无收益，默认关闭） |
| 物理摄像头/多浏览器 E2E | 未覆盖（无物理设备/仅 Chromium headless）；已实现错误码/WebAudio 并由 Node+Chromium E2E 验证 | 见限制 |

## 2. 关键修复（调试发现）

- `ffmpeg_bin()` 在 WSL 误选 `node_modules/ffmpeg-static/ffmpeg.exe` → Windows exe 经 interop 启动导致管道无输出；
  改为仅 `cfg!(windows)` 使用该 exe，非 Windows 用 PATH `ffmpeg`（whep/whip/transcode 同步）；
- ADTS→ASC：按 ISO 14496-3 正确生成 `objectType=profile+1`、48k stereo → `0x11 0x90`（此前偶发误判 44.1kHz）；
- HTTP-FLV hub 迟到观众缺 AAC ASC：`run_hub` 启动时用 `Stream::config_snapshot()` 预填 `config_batch`。

## 3. 验证与门禁

- 新增 `tests/idr_list.rs`(2)、`src/tcpdump.rs`(3)、`ogg_opus.rs`(3)、`tests/stream_brief.rs`(3 既有)；
  全量 Rust **387 passed, 0 failed**；fmt/clippy `-D warnings`；Node **55 assertions**；
- `release_check.ps1 -Version 1.24.0` → READY；
- 测试后恢复 Kiri sysctl/清理进程与临时文件；仓库 data/temp 清理。

## 4. 交付物

- 源码：`main` @ `v1.24.0`、tag `v1.24.0`、GitHub Release；
- 文档：`OPTIMIZATION_1_24_0_2026-12-18.md`、`RELEASE_NOTES_1_24_0.md`、本文件；
  更新 README（v1.24、功能/限制/测试数）、CHANGELOG、docs 索引、ADAPTERS、COMPATIBILITY、FAQ、OPERATIONS；
- 工具/测试：`tools/feature_1_24_e2e_kiri.sh`、`tools/browser_opus_whip.html`、`tools/browser_opus_whip_kiri.sh`、
  `tools/bopus_debug_kiri.sh`、`tools/ogg_*`、`tools/flv_audio_probe.mjs` 等。
