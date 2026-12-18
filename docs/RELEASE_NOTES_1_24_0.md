# m7s-rs v1.24.0 Release Notes

发布日期：2026-12-18（跨至 12-19 完成验证）。本轮按用户要求逐项实现此前"已知限制"中的功能：
**tcpdump、独立 IDR 索引、自动 Opus→AAC、细粒度错误码、Web Audio 增益、jemalloc 可选分配器**。

## 1. tcpdump（`/debug/api/tcpdump`：501 → 可用有界抓包）

- 新增 `src/tcpdump.rs`：调用主机 `tcpdump`（`M7S_TCPDUMP` 可覆盖；无 shell），`spawn_blocking`；
  `iface/packets(1..5000)/duration(1..30s)/snaplen/filter/format=json|pcap`；
  admin 鉴权（`resolve_auth`）；缺失 tcpdump → 501 + 安装提示，权限不足 → 403；
  返回 pcap（`X-Pcap-Packets`、`Content-Disposition`）或 base64 JSON；超时 kill、临时文件清理；
- 实测（Kiri tcpdump 4.99.6）：json `packets=8 bytes=1071`，pcap 魔数 `d4c3b2a1`；二进制 200 / `X-Pcap-Packets: 4` / 482 B；
- 3 项单元测试（query 边界/argv/pcap 记录解析）。

## 2. 独立 IDR 索引（`src/stream.rs`）

- `Stream.idr_index: Mutex<VecDeque<(timestamp_ms, cumulative_bytes)>>`（≤64 条）+ `idr_count` + `last_idr_ts`；
  仅在关键帧 `push` 维护（非关键帧零额外成本）；
- `Stream::json()` 增加 `idr_count`/`last_idr_ms`，`brief_json()` 增加 `idr_count`；`cache_snapshot()` 优先按
  `latest_idr_ts()` 定位最新关键帧（回退 ring 扫描）；新增 `latest_idr_ts()/idr_count()/idr_list()`；
- 实测：RTMP H264 4 s → `idr_count=5 last_idr_ms=3960`，brief 含 `idr_count=5`；2 项单元测试（`tests/idr_list.rs`）。

## 3. 自动 Opus→AAC（`crates/m7s-plugin-webrtc/src/ogg_opus.rs` + `whip.rs`）

- WHIP `on_track` 按轨道 kind 分流；`audio/opus` → 最小 Ogg Opus muxer（OpusHead/OpusTags + 每包页、CRC32、
  TOC 时长）→ `ffmpeg -f ogg -i pipe:0 -vn -c:a aac -b:a 64k -ar 48000 -ac N -f adts pipe:1`
  （`M7S_FFMPEG`；stderr 并发排空；`-fflags nobuffer -probesize 32 -analyzeduration 0`）→ ADTS 解析
  （正确生成 FLV AudioSpecificConfig：objectType2/48kHz/stereo → `0x11 0x90`）→ FLV AAC 标签
  （首帧 `[0xAF,0x00,ASC]` + 后续 `[0xAF,0x01,payload]`，ts 按 1024/48k 递增）→ 共享 Stream；
- 修复 `ffmpeg_bin()`：`node_modules/ffmpeg-static/ffmpeg.exe` 仅在 `cfg!(windows)` 使用（WSL 下此前误调
  Windows exe 导致 stdin/stdout 管道无输出；whep/transcode 同步修正）；非 Windows 优先 PATH `ffmpeg`；
- 修复 HTTP-FLV hub 迟到观众缺少配置：`Stream::config_snapshot()` 在 `run_hub` 启动时预填 `config_batch`
  （音频 ASC 只发一次；晚加入 FLV 观众/仅音频流之前会缺 AAC 配置，ffmpeg 会误判 44.1kHz）；
- 实测：
  - 浏览器 Chromium headless（fake mic，audio-only WHIP，`live/browser-opus`）：`audio_codec="aac"`、
    bytes=39,697、cached_tags=218；
  - ffmpeg WHIP `H264 + libopus`（`live/opus-test`）：`video=h264 audio=aac idr_count=24`；FLV 拉流 ffmpeg 解码
    `Video: h264 320x240` + **`Audio: aac, 48000 Hz, stereo`**（见 §6 最终复测；修复 ASC 前曾显示 44100 Hz）；
  - 3 项单元测试（Ogg 页/CRC/lacing、TOC 时长、ADTS/ASC）。
- 说明：`ffmpeg` 为运行时依赖（容器/主机需安装或 `M7S_FFMPEG`）；WHIP 视频 ingest 仍仅 H.264
  （Chromium fake camera 默认 VP8 时视频不解析，建议 H264 或 ffmpeg/适配层推流）；PCMU/PCMA 音频暂不支持。

## 4. 细粒度错误码 + Web Audio 真实增益（`web/adapters/`）

- `ERROR_CODES`：`OK=0, NETWORK=1001, TIMEOUT=1002, UNAUTHORIZED=1003, FORBIDDEN=1004, NOT_FOUND=1005,
  CONFLICT=1006, BAD_REQUEST=1007, SERVER=1008, MEDIA=1009, ROOM=1010, WEBRTC=1011, INVALID_ARGUMENT=1012`；
  `classifyHttp` / `adapterError`；`request()` HTTP/超时/网络错误带 `code/status/url`；
  `waitConnected`→1011；房间 WS→1010/1002；
- Zego `error` 事件 `{errorCode,code,message,action,streamID}`；Agora `exception` 事件
  `{code,msg,message,context,streamID}`（join/publish/subscribe/prewarm）；
- `AgoraTrack.setVolume(0..100)`：真实 `AudioContext→MediaStreamAudioSourceNode→GainNode→destination`
  （gain=volume/100）；播放音频时自动静音 `<audio>` 避免双声；无 AudioContext 回退 `el.volume`；close 释放；
- Node 测试 **55 assertions**（新增错误码/HTTP 映射、Zego error、Agora exception、Web Audio 增益 0.4/钳制/静音/清理）。

## 5. jemalloc 可选分配器（`Cargo.toml [features] jemalloc` + `src/main.rs`）

- 无新增 crate/依赖、不改 Cargo.lock；Linux `--features jemalloc` 链接系统 `libjemalloc`
  （`apk add jemalloc jemalloc-dev`），`GlobalAlloc` 封装 malloc/calloc/realloc/free/posix_memalign；
  非 Linux/默认构建为 no-op（保持 system/musl）；
- 实测（Kiri jemalloc 5.3.0，`--features jemalloc` 构建成功，30K 观众）：**30,000/30,000、0 错误**；
  峰值 RSS **461,412 KB（450.6 MB）**、CPU 3,750 ticks、max 11.12 s、API 2.51 ms；
  对比 system/musl 分配器（同 30K：421.5 MB / 3,409 ticks）→ **未降低 RSS（+6.9%）/CPU**，
  本工作负载下无收益；默认保持关闭，保留可选 feature；建议其他分配器/arena 调优另行评估。

## 6. 最终复测（同轮）

- `tools/feature_1_24_e2e_kiri.sh`（最终构建）：
  - tcpdump：`packets=8 bytes=1071`（json，pcap 魔数 `d4c3b2a1`）；二进制 `200 / X-Pcap-Packets: 4 / 482 B`；
  - IDR：`idr_count=5 last_idr_ms=3960`；brief `idr_count=5`；
  - WHIP H264+Opus：`video=h264 audio=aac idr_count=24`；FLV 解码 **`Audio: aac (LC), 48000 Hz, stereo`** + H264 320×240；
  - 服务端日志 2 条已知 `webrtc_ice::...pingAllCandidates` WARN（0 ERROR/panic）；
  - 浏览器 audio-only WHIP（fake mic）：`audio_codec="aac"`、bytes=39,697、cached_tags=218；
- 适配层 Chromium E2E：`errors: []`（Zego 320×240 + WHIP 发布；Agora subscribe/play 320×240）；
- Node 适配层：**55 assertions**；
- jemalloc 30K：30,000/30,000、0 错误、峰值 461,412 KB（450.6 MB）、CPU 3,750 ticks（system/musl 421.5 MB / 3,409 → 无收益，默认关闭）；
- 全量 Rust 测试 **387 passed, 0 failed**；fmt/clippy；release gate READY。

## 7. 已知限制（更新后）

- WHEP 每次连接 ~15 s（WHIP ~1–2.5 s 含 gather；已排除 prewarm/NAT/接口/候选/track 顺序；WHEP 方向特定）；
- 真实物理摄像头/多浏览器（Firefox/Safari/真实桌面）E2E 未覆盖（仅 Chromium headless fake device）；
- 浏览器 WHIP 视频默认 VP8（需 H264 或 ffmpeg/适配层推流）；PCMU/PCMA→AAC 未支持；Opus→AAC 依赖 ffmpeg；
- 100K 全量需 ≥2 台独立压测机；高码率扇出本机 ~9.5 Gbps；8K 流完整 `/api/streams` ~0.4 s（用 `/api/summary`/`?brief=1`）；
- jemalloc 在 30K 低码率观众场景无 RSS 收益（默认关闭）；GB28181/ONVIF 未真机；未实现 JT1078/官方 Admin。
