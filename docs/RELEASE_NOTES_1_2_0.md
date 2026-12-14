# m7s-rs v1.2.0 Release Notes

发布日期：2026-12-15。

本版本聚焦代码/文档清理、HLS 正确性修复与全面链路压测。

## 修复

### HLS 分片缺少 SPS/PPS / 非关键帧起始（重要）

**现象**：推流开始约 8–10 s 后首次请求 HLS，或 ring 已淘汰 config tag 时，
TS 分片缺少 SPS/PPS，ffmpeg 报 `non-existing PPS 0 referenced`，解码失败（0 帧）；
音频还可能切分非关键帧段。

**修复**：

- `Stream::tag_reader_all()` 前置最新 AVC/HEVC/AAC config tag，并剔除 ring 中重复/旧 config；
- `Segmenter` 仅从视频关键帧开始新分片；A/V 流中音频不再切分分片，音频流仍按音频切分；
- 新增回归测试：
  - `tag_reader_all_prepends_config_after_ring_eviction`
  - `segmenter_waits_for_keyframe_and_keeps_config`

**验证**（Kiri，真实 H.264/AAC）：

- 延迟 10 s 后请求 HLS：本地分片 28 帧、直播 HLS 55 帧，无 PPS 错误；
- 真实流 HLS：55–59 帧；RTSP：60 帧；
- 浏览器 hls.js：`videoWidth=320`、`videoHeight=240`、`readyState=4`、`currentTime>0`；
- WHEP/WHIP/BatchV2/FLV 全部通过。

## 清理

- 文档：58 个历史计划/差异/旧压测报告移至 `docs/archive/`；
  `docs/README.md` 重写为现行文档索引；清除活动文档中的失效链接；
- 重写内容过期/乱码的 `docs/SRT.md`、`docs/WEBTRANSPORT.md`、`docs/ONVIF.md`、
  `docs/GB28181.md`、`docs/LICENSE.md`、`docs/HLS_RTSP_SRT_2026-12-13.md`；
- 仓库：移除误提交的 `plugins/hello/target/` 构建产物并加入 `.gitignore`；
- 工具：
  - `tools/soak24_kiri.sh` 支持 `SOAK_MINUTES`（默认 1440）；
  - 新增 `tools/srt_e2e_kiri.sh`、`tools/hls_check_kiri.sh`。

## 全面链路压测

- SRT 6000 推流 → FLV：38 帧解码通过；
- 真实 H.264/AAC：HLS/RTSP/hls.js 通过；
- 100 推 + 100 拉 ×2（无 k3s 4 vCPU）：CPU 280/291 ticks、RSS 峰值 149 MB、100/100、0 错误；
- 1K/5K/10K HTTP-FLV：全部连接成功、0 失败、0 读错误；
  - 10K：最大建连 744 ms、CPU 1086 ticks、峰值 RSS 72 MB；
- 60 min soak（100 推 + 1,000 拉）：
  - `ok:true`、`died:false`、`plateau:true`、60 采样；
  - streams 稳定 100；fd 1122 全程不变；RSS 26→31 MB；CPU 16559 ticks；
  - 详见 `docs/CHAIN_STRESS_2026-12-15.md`。

## 验证

- 全量测试 362 passed；
- release gate 通过（fmt/clippy/测试/工作区干净）；
- 版本 1.2.0。

## 已知限制

- GB28181 真实设备/上级平台端到端未验证；
- 7 个 501 接口（tcpdump、stress、RTP PS）；
- 无 ZEGO 兼容层、无 V6 级三级上报/运营大盘；
- 真实磁盘满/网络分区物理故障注入未做；
- 未覆盖 VLC/Safari 等全部客户端。
