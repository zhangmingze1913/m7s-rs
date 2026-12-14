# m7s-rs v1.0.1 Release Notes

发布日期：2026-12-14。

本版本为 v1.0.0 之后的验证与文档补强版本，数据面未改变。

## 新增验证

- **GitHub Release**：v1.0.0 已创建 Release 页面；
- **无 k3s 干扰的 4 vCPU 复测**（`PURE_4VCPU_2026-12-14.md`）：
  - 100 推 + 100 拉：264–308 ticks，RSS 149–150 MB，100/100；
  - 1K：107 ms 最大建连、128 ticks；
  - 5K：505 ms、571 ticks；
  - 10K：1038 ms、1191 ticks、0 失败、0 读错误；
  - 对比带 k3s：10K CPU 下降约 61%。
- **真实 H.264/AAC 全链路**（`REAL_STREAM_E2E_2026-12-14.md`）：
  - ffmpeg 推 H.264 + AAC 到 RTMP；
  - HLS 经 ffmpeg 解码 60 帧；
  - RTSP 经 ffmpeg 解码 60 帧；
  - 浏览器 hls.js 实际播放：`videoWidth=320`、`videoHeight=240`、`readyState=4`；
  - WHEP 2 轨、WHIP、BatchV2、HTTP-FLV 全通过。

## 变更

- `tools/browser_e2e.html`：新增 hls.js HLS 实际播放验证（`testHlsPlayback`）；
- `tools/real_stream_e2e_kiri.sh`：真实编码流全链路脚本；
- 文档与 RC 清单更新；
- 版本号 1.0.1。

## 仍未覆盖/已知限制

- GB28181 真实设备/平台端到端（无设备）；
- 真实磁盘满/网络分区故障注入；
- 7 个 501 接口（tcpdump、stress、RTP PS）；
- 真实现场硬件（ONVIF/GB28181/SRT/WebRTC 编码器）联调。

## 验证

- 全量测试 360 passed；
- release gate 通过；
- 24 h soak 报告（v1.0.0 数据面）不变。
