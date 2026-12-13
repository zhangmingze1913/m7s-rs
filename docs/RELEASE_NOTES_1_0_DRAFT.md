# m7s-rs v1.0.0 Release Notes（草稿）

> 发布日期待定。本文件在 RC 阶段持续更新。

## 亮点

- Rust 实现的 RTMP/HTTP-FLV/HLS/WebRTC/WHIP/WHEP/GB28181/SRT/RTSP 服务；
- Apifox 125 个 API 路由覆盖；
- 100 路推流 + 1,000 路 FLV 观众 24 h 长稳；
- 1K/5K/10K HTTP-FLV 并发验证；
- 浏览器 WHEP/WHIP/BatchV2/FLV/HLS 回归；
- musl/Kiri 性能调优：媒体兼容层快路径、GOP cache 默认 256；
- 长 GOP keyframe 启动门控与自动回归。

## 行为变化

- `server.gop_cache` 默认 256（原 500）；
  - 约 10 s@25 fps；
  - 长 GOP 或需要更长起播历史的部署请显式调大；
- `/api/config/file/update` 会校验 TOML 并热重载；
- 无关键帧时 HTTP-FLV 等待下一个 keyframe，不再发送不可解码视频；
- 新增 `server.idle_timeout`（默认 30 s）：无观众且长时间无新帧的流会被清理。

## 已知限制

- 7 个 Apifox 接口返回 501：
  - tcpdump；
  - stress pull/push/stop；
  - RTP PS receive/send；
  - 详见 `API_UNSUPPORTED_2026-12-13.md`。
- GB28181 管理接口未做真实设备端到端验证；
- Kiri 含 k3s，性能数据有波动，纯净环境复测待完成；
- HLS 实际播放器回归、RTSP/SRT 客户端回归待完成。

## 验证

- 全量测试 356 passed；
- 100 推 + 100 拉、1K/5K/10K、24 h soak；
- 浏览器 E2E。

## 升级说明

- 从 0.6.x 升级无需迁移；
- 若依赖长 GOP 起播窗口，请设置 `gop_cache`；
- 管理 API token/JWT 行为不变。
