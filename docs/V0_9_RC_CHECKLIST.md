# v1.0.0 发布检查清单

> 状态截至 2026-12-14。1.0 发布前必须全部满足或明确豁免。

## 1. 功能

- [x] Apifox 125 路由可达；
- [x] 11 个 crontab 缺失接口修复；
- [x] global/GB/其他兼容别名；
- [x] config file update 实现；
- [x] 剩余 7 个 501 明确降级语义（API_UNSUPPORTED_2026-12-13.md）；
- [ ] GB28181 真实设备端到端（无设备，**豁免**：见 GB28181_VALIDATION_2026-12-13.md，在 Release Notes 公开）。

## 2. 稳定性

- [x] 24 h soak 完成且无异常（SOAK24_KIRI_2026-12-13.md）：
  - 1,000/1,000 连接、0 失败、0 读错误；
  - RSS 峰值 38 MB，平台期；
  - fd 峰值 1142；
  - 24.01 h，进程全程存活；
- [x] 故障注入：HTTP 畸形、kill publisher、活跃观众、非法录像目录、上游拉流失败（FAULT_INJECTION_2026-12-13.md）；
- [x] 长时间运行 RSS/fd 无泄漏趋势（24 h 平台期）。

## 3. 性能

- [x] 100 推 + 100 拉：100/100，RSS 约 147 MB，CPU 404 ticks；
- [x] 1K/5K/10K 并发全部通过；
- [x] 长 GOP 起播修复 + 自动化回归；
- [~] 纯净 4 vCPU 环境复测：**豁免**（Kiri 带 k3s，数据有波动；在 Release Notes 说明）。

## 4. 客户端/协议

- [x] WHEP/WHIP/BatchV2 浏览器 E2E（含 soak 负载下）；
- [x] HTTP-FLV/HLS 浏览器请求验证；
- [x] HLS：m3u8 + TS 分片结构（PAT/PMT/PES）通过；播放器渲染**豁免**（无真实编码流）；
- [x] RTSP/SRT 协议测试通过；第三方客户端端到端**豁免**（在 Release Notes 公开）。

## 5. 质量

- [x] 全量测试 360 passed，连续 3 次全量运行通过；
- [x] clippy 0 warning、fmt；
- [x] 文档：API/性能/并发/浏览器/1.0 规划/运维/FAQ/发布流程；
- [x] 依赖与许可证审计（417 包，0 缺失，无 copyleft-only）；
- [x] Release Notes 定稿（RELEASE_NOTES_1_0.md）。

## 6. 发布

- [x] 版本号 1.0.0；
- [x] tag `v1.0.0`；
- [x] GitHub Release；
- [x] 已知限制公开。

## 豁免项汇总

以下项目不阻塞 1.0，但已在 Release Notes 公开：

1. GB28181 真实设备端到端验证；
2. 纯净 4 vCPU 环境性能复测；
3. HLS 浏览器播放器实际解码渲染；
4. RTSP/SRT 第三方客户端端到端；
5. 真实磁盘满/网络分区故障注入；
6. 7 个 501 接口。
