# v0.9.0 RC 检查清单

> 状态截至 2026-12-13，soak 进行中。1.0 发布前必须全部满足或明确豁免。

## 1. 功能

- [x] Apifox 125 路由可达；
- [x] 11 个 crontab 缺失接口修复；
- [x] global/GB/其他兼容别名；
- [x] config file update 实现；
- [x] 剩余 7 个 501 明确降级语义（API_UNSUPPORTED_2026-12-13.md）；
- [ ] GB28181 真实设备端到端（当前无设备，见 GB28181_VALIDATION_2026-12-13.md）。

## 2. 稳定性

- [~] 24 h soak：进行中，12.08 h 平台期稳定，fd 1142、RSS 38 MB（SOAK24_KIRI_2026-12-13.md）；
- [x] 故障注入：HTTP 畸形、kill publisher、活跃观众、非法录像目录、上游拉流失败已验证（FAULT_INJECTION_2026-12-13.md）；真实磁盘满/网络分区列为已知未覆盖；
- [ ] 进程长时间运行 RSS/fd 无泄漏趋势。

## 3. 性能

- [x] 100 推 + 100 拉：100/100，RSS 约 147 MB，CPU 404 ticks；
- [x] 1K/5K/10K 并发全部通过；
- [x] 长 GOP 起播修复 + 自动化回归；
- [ ] 纯净 4 vCPU 环境复测（Kiri 带 k3s，数据有波动）。

## 4. 客户端/协议

- [x] WHEP/WHIP/BatchV2 浏览器 E2E；
- [x] HTTP-FLV/HLS 浏览器请求验证；
- [x] HLS：m3u8 + TS 分片结构（PAT/PMT/PES）通过（HLS_RTSP_SRT_2026-12-13.md）；播放器渲染列为已知限制；
- [x] RTSP/SRT 协议测试通过（rtsp_play/pull/multicast、srt_publish/egress/encrypted）；真实第三方客户端端到端列为已知限制；

## 5. 质量

- [x] 全量测试 360 passed，连续 3 次全量运行通过；
- [x] clippy 0 warning、fmt；
- [x] 文档：API/性能/并发/浏览器/1.0 规划；
- [x] 依赖与许可证审计（LICENSE_AUDIT_2026-12-13.md：417 包，0 缺失，无 copyleft-only）；
- [ ] Release Notes 定稿。

## 6. 发布

- [ ] 版本号 1.0.0（发布流程见 RELEASE_PROCESS.md）；
- [ ] tag `v1.0.0`；
- [ ] GitHub Release；
- [ ] 已知限制公开。
