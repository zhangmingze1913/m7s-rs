# m7s-rs v1.28.0 Release Notes

日期：2026-12-19。本轮补齐**多浏览器 E2E**：在 Alpine 上以 Firefox 160 headless（fake media）验证 WHEP 拉流与
WHIP 发布，并修复由此暴露的 **audio-only 流 WHEP 附加 H264 视频轨失败** 问题。

## 1. Firefox 多浏览器 E2E

- 环境：Alpine `firefox-160.0-r0`（musl）；`XDG_RUNTIME_DIR=/tmp/xdg-root`；headless profile prefs：
  fake media、autoplay、`media.peerconnection.ice.loopback=true`、
  `media.peerconnection.ice.obfuscate_host_addresses=false`（关闭 mDNS `.local` 混淆，Pion 才能收到真实候选）、
  `network.dns.disableIPv6=true`、软件渲染；
- 工具：`tools/firefox_e2e_kiri.sh`、`tools/result_sink.mjs`（18082 POST 结果）、`serve_tools.mjs` 增加同源
  反向代理（避免 Firefox CORS）；`whep_v6_probe.html`/`browser_opus_whip.html` 支持 `?report=`；WHIP 页面支持
  `?video=0`（audio-only）与 `?base=`。
- **Firefox WHEP（audio-only 流 `live/ffaudio`）**：
  `whep_status 201`；`events: gather-done 172ms, fetch-done 271ms, setRemote-start 274, setRemote-done 282,
  ice:checking 295, ice:connected 297`；`state connected`；`inbound_bytes 16065, inbound_packets 150, ms 2826`。
- **Firefox WHIP（audio-only 发布）**：
  `status 201`、`answerMid m=audio 9 UDP/TLS/RTP/SAVPF 109 0 8`、`state connected`；
  `/api/streams` `browser-opus {"video":"","audio":"aac","bytes":17720}`；
  FLV ffmpeg 解码 `Audio: aac (LC), 48000 Hz, stereo`；服务端 `WHIP Opus->AAC start ... mime=audio/opus channels=2`。

## 2. 修复：audio-only WHEP 附加视频轨失败（`whep.rs`）

- 根因：`has_video = offer.contains("m=video")`；Firefox 即使只收音频也带 `m=video`（VP8/VP9/AV1，无 H264）。
  服务端对 audio-only 流仍 `pc.add_track(video_track)`（H264）→ Pion `TrackLocalStaticRTP::bind` 找不到远端
  H264 → `ErrUnsupportedCodec`（`WHEP ... unable to start track, codec is not supported by remote`）→ WHEP 失败；
- 修复：`stream_has_video = cache.iter().any(|t| t.tag_type == 9)`；仅 `has_video && stream_has_video` 时
  `add_track(video_track)`；transceiver 循环里 video 无流视频时 `set_direction(Inactive)`；音频/视频流正常路径不变；
- 验证：Firefox WHEP audio-only 201+connected+inbound RTP；Chrome 视频 WHEP/适配层 E2E 回归：
  `prewarmMs 296 / playMs 154 / subscribeMs 155`、`errors: []`、`RAW_WHEP ms 15`；Zego/Agora 320×240 正常。

## 3. 限制（继续如实标注）

- Firefox Linux 构建无 H264 解码/编码（无 OpenH264）：Firefox 的 **H264 视频 WHEP/WHIP** 未通过（客户端能力限制）；
  本轮 Firefox 仅验证音频 WHEP 与 audio-only WHIP（Opus→AAC）；视频全链路由 Chromium 覆盖；
- 仅协商 VP8/VP9/AV1 的 WHIP 视频 ingest 仍不支持（服务端只解 H.264；含 H264 的客户端由 v1.27 码本过滤自动用 H264）；
- 真实物理摄像头/麦克风未覆盖（Chromium/Firefox 均 fake device）；
- 全量测试 392 passed（无新增单测）、Node 55 assertions、fmt/clippy、release gate READY；
  50K/60K/100K 多机硬件阈值沿用既有边界；v1.26 容量回归结论适用。
