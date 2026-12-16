# m7s-rs v1.3.0 Release Notes

发布日期：2026-12-15。

本版本实现未完成的 RTP/PS API、补充代码模块与文档，并进行全链路回归。

## 新增功能

### RTP/PS 发送与接收 API

此前返回 501 的 RTP PS 接口现已实现：

| 接口 | 说明 |
|---|---|
| `GET /rtp/send/ps?stream=live/src&target=udp://127.0.0.1:5000[&ssrc=..]` | 订阅本地流，AVC/AAC → Annex B → MPEG-PS → RTP/UDP 发送 |
| `GET /rtp/receive/ps?stream=live/dst&port=5000[&listen=..][&ssrc=..]` | 绑定 UDP，RTP 序号重排 → PS 解复用 → 发布 H.264/AAC 流 |
| `GET /rtp/ps/list` | 任务列表与包/字节统计 |
| `GET /rtp/ps/stop?id=N` | 停止任务 |

- 新增模块 `src/rtp_ps.rs`，复用 GB28181 的 PS muxer/demuxer 与 AVC 转换逻辑；
- GB28181 crate 新增公开 `PsReceiver` 与 AVC 辅助函数，避免重复实现；
- 测试：`tests/rtp_ps.rs`（send/receive 环回、HTTP API、参数校验）。

### 同时修复的 PS 链路缺陷

- `PsDemuxer` 现在解析 PES PTS/DTS（90 kHz）并转换为毫秒；此前恒返回 `None`，音视频时间戳全为 0；
- `PsDemuxer` 支持无 pack 头的连续 PES（此前一个 pack 内只能解出第一条 PES，音频丢失）；
- 音频 PES 不再错误插入 `00 00 01` 前缀，长度字段同步修正；ADTS 打包/解包 ASC 还原修正；
- Annex B 拆分修正 4 字节起始码产生的伪零 NALU（导致 RTP/PS 接收端 P 帧解码错误）；
- PS → FLV 接收按访问单元合并多 slice NALU，不再把一帧拆成多个 FLV tag（修复 P 帧解码错误）；
- 新增测试：`ps::tests::audio_pes_roundtrip`、`annexb_tests::splits_three_and_four_byte_start_codes_without_stray_zeros`。

仍保留 5 个 501：`tcpdump` 与 4 个 stress 接口（见 `API_UNSUPPORTED_2026-12-13.md`）。

## 文档

- 重写 `docs/PROTOCOL_MATRIX.md`（原内容严重过期）；
- 重写 `docs/API_UNSUPPORTED_2026-12-13.md`（RTP/PS 已实现，剩余 5 个 501）；
- 更新 `README.md`、`docs/FAQ.md`、`docs/README.md`。

## 全链路验证

- RTP/PS API 真实流环回（RTMP 推流 → PS/RTP → 接收流 → FLV 解码 42 帧、无错误）；
- SRT 38 帧、HLS 59 帧、RTSP 60 帧、浏览器 hls.js 正常播放；
- 100 推 + 100 拉 ×2：CPU 296/294 ticks、RSS 148/149 MB、100/100、0 错误；
- 1K/5K/10K：全部连接成功、0 失败、0 读错误；10K 最大建连 1040 ms、CPU 1196 ticks；
- 30 min soak：100 流、fd 1122 稳定、RSS 峰值 31 MB、无退出/ERROR；
- 全量测试 368 passed；
- release gate READY。

## 已知限制

- GB28181、ONVIF 真机未联调；
- `tcpdump`/stress API 仍为 501；
- 真实磁盘满/网络分区故障注入未做；
- 未覆盖 VLC/Safari 等全部客户端。
