# m7s-rs v1.0.0 Release Notes

发布日期：2026-12-14。

## 亮点

- Rust 实现的 RTMP / HTTP-FLV / HLS / WebRTC(WHEP/WHIP/BatchV2) / RTSP / SRT /
  WebTransport / GB28181 / ONVIF 服务；
- Apifox 125 个 API 路由覆盖；
- 100 路推流 + 1,000 路 HTTP-FLV 观众 **24 h 长稳通过**：
  - 1,000/1,000 连接，0 失败、0 读错误；
  - 读取约 38.6 GB；
  - RSS 峰值 38 MB，平台期稳定；
- 1K/5K/10K HTTP-FLV 并发验证全部通过；
- 浏览器 WHEP/WHIP/BatchV2/FLV/HLS 回归通过；
- 24 h soak 负载下浏览器 E2E 通过；
- 全量测试 **360 passed**，连续 3 次全量运行通过；
- release 构建与二进制冒烟通过、完整 release gate 通过；
- 长 GOP keyframe 启动门控 + 自动回归；
- `gop_cache` 默认 256（较 500 降低约 35% RSS）；
- `server.idle_timeout` 默认 30 s，清理断开 publisher 的空闲流。

## 行为变化

- `server.gop_cache` 默认 256 tag（约 10 s@25 fps）；
  - 长 GOP 或需要更长起播历史请显式调大；
- 无关键帧时 HTTP-FLV 等待下一个 keyframe，不再发送不可解码视频；
- 新增 `server.idle_timeout`（默认 30 s）：
  - 无观众且超过该时间无新帧的流被清理；
  - paused 流不会清理；
  - 删除流时同步删除 aliases；
- `/api/config/file/update` 校验 TOML 并热重载；
- `config/*.toml` 的 `gop_cache` 统一为 256。

## 已知限制

- 7 个 Apifox 接口返回 501：
  - `tcpdump`；
  - `stress` pull/push/stop；
  - RTP PS receive/send；
  - 详见 `API_UNSUPPORTED_2026-12-13.md`。
- GB28181 管理接口未做真实设备端到端验证，见 `GB28181_VALIDATION_2026-12-13.md`。
- Kiri 含 k3s，性能数据有波动；纯净 4 vCPU 环境复测未完成。
- HLS 已验证 m3u8、TS 分片结构（PAT/PMT/PES）与下载，未做浏览器播放器实际解码渲染。
- RTSP/SRT 协议测试通过，未使用 VLC/ffmpeg 等第三方客户端端到端。
- 真实现场硬件（ONVIF/GB28181/SRT/WebRTC 编解码器）未联调。
- 真实磁盘满、网络分区未做物理故障注入（已做非法目录/不可达上游等模拟）。

## 验证

- 全量测试：360 passed × 3 次；
- 24 h soak：`SOAK24_KIRI_2026-12-13.md`；
- 100 推 + 100 拉与 gop_cache 对比：`PERF_FULLCHAIN_KIRI_2026-12-13.md`；
- 1K/5K/10K：`CONCURRENCY_KIRI_2026-12-13.md`；
- 浏览器 E2E：`BROWSER_E2E_2026-12-13.md`；
- HLS/RTSP/SRT：`HLS_RTSP_SRT_2026-12-13.md`；
- 故障注入：`FAULT_INJECTION_2026-12-13.md`；
- 许可证审计：`LICENSE_AUDIT_2026-12-13.md`；
- release gate：`RELEASE_GATE_2026-12-14.md`。

## 升级说明

- 从 0.6.x / 0.7.x / 0.8.x 升级无需数据迁移；
- 若依赖长 GOP 起播窗口，请设置 `gop_cache`；
- 管理 API token/JWT 行为不变。

## 致谢

感谢所有参与测试、审查与运维验证的贡献者。
