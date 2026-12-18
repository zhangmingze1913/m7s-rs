# m7s-rs v1.22.0 交付说明（全业务压力/阈值测试 + README 重写）

日期：2026-12-18  
版本：`1.22.0`  
Tag / Release：`v1.22.0`  
基线：[DELIVERY_1_21_0.md](DELIVERY_1_21_0.md)、[THRESHOLD_1_22_0_2026-12-18.md](THRESHOLD_1_22_0_2026-12-18.md)

## 1. 本轮工作

1. **全业务场景压力测试 + 阈值**（Kiri 重建后 4 vCPU / 3.9 GB，同机共置；二进制由当前源码 release 构建）：
   - HTTP-FLV 观众：30K/40K/50K 全量 0 错误（峰值 421/445/350 MB，max 11.3/34.4/57.6 s）；60K 失败（26,222 连接）→ 共置饱和点 **50K**；
   - 高码率扇出：4K–24K 全量 0 错误，峰值 **24K @ 9.46 Gbps**；30K `read_errors=4,004`、交付跌至 6.62 Gbps、峰值 1.41 GB → 超载边界；
   - 流数×观众：1K–8K 全部成功 0 错误；**8K 流 + 8K 观众**、RSS 632 MB、CPU 1,858 ticks、API 246.6 ms、fd 8,020；
   - WaitQueue FLV/HLS、HLS 真实解码 55 帧、SRT→FLV 解码 38 帧、全链路 100 推+100 拉（142.6 MB/361 ticks）均 0 错误。
2. **工具**：`tools/extreme_streams_kiri.sh` 动态前缀支持任意 `EXTREME_GROUPS`（原仅 20 组）。
3. **README.md 全面重写**：能力总览/架构与数据面/设备阈值速查/快速开始/端口配置/API/WebRTC 与 Agora/Zego 适配层/
   验证与稳定性/已知限制/文档发布/开发测试。
4. **代码**：数据面未改（阈值测试无回归/泄漏/崩溃；未为超载场景过调参数）；新增 `THRESHOLD_1_22_0` 报告与发布文档。

## 2. 验证与门禁

- Rust 全量 **376 passed, 0 failed**；fmt/clippy `-D warnings`；适配层 Node **44 assertions**；
- `release_check.ps1 -Version 1.22.0` → READY；
- 测试后恢复 WSL sysctl/清理进程与日志；Windows 端口未改（49152/16384）；仓库工作区干净。

## 3. 交付物

- 源码：`main` @ `v1.22.0`、tag `v1.22.0`、GitHub Release；
- 文档：`README.md`（重写）、`docs/THRESHOLD_1_22_0_2026-12-18.md`、`docs/RELEASE_NOTES_1_22_0.md`、本文件、
  `CHANGELOG.md`、`docs/README.md`；
- 工具：`tools/extreme_streams_kiri.sh`（动态 groups）。
