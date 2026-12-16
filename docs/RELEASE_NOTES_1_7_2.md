# m7s-rs v1.7.2 Release Notes

发布日期：2026-12-16。

补丁版本：README 事实核对修正、v6 WebRTC 代理按配置转发、环境变量开关对齐。

## 修复与改进

### README 与实现/测试结果对齐

- 端口表修正：
  - gRPC `50051`：代码固定 `0.0.0.0:50051`（非 `global tcp`），TLS 由 `tls.grpc` 控制；
  - QUIC 集群 `9443/udp`：由 `M7S_QUIC_BIND` 控制（默认 `0.0.0.0:9443`）；
  - ONVIF `8083`：固定 `0.0.0.0:8083`，`M7S_ONVIF_ENABLED=0` 可关闭；
  - 补充 GB28181 SIP `5060/udp`（`gb28181.bind`）与媒体端口 `30000/udp`（`gb28181.media_port`）；
- 10K 并发数据按多轮实测修正为 CPU 960–1329 ticks、峰值 RSS 71–231 MB、max 834–1045 ms
  （宿主负载与峰值采样点波动），同步更新 `PERFORMANCE_1_7_0_2026-12-16.md`；
- 常用环境变量补充 `M7S_GB28181_ENABLED`、`M7S_ONVIF_ENABLED`、`M7S_QUIC_BIND`、
  `M7S_PLUGINS_DISABLED`。

### 环境变量开关

- `M7S_GB28181_ENABLED` 现在真正覆盖 `[gb28181] enabled`（此前 E2E 脚本已使用但未生效）；
- `M7S_ONVIF_ENABLED=0|false` 可关闭 ONVIF 监听（ONVIF 无 TOML 配置节）。

### v6 WHIP/WHEP 代理按配置转发

- `proxy_webrtc` 不再硬编码 8081/8082：从 `[webrtc] whep_bind/whip_bind` 解析上游主机与端口
  （`0.0.0.0` 通配地址改走回环；无配置时回退默认 8081/8082）；
- `tests/webrtc_compat.rs` 使用自定义端口 `18081/18082` 验证配置生效、转发路径、
  小写 `content-length` 分段写入与 SDP 候选完整性。

## 验证

- 全量测试 **373 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.7.2` → READY；
- 数据面未改动；性能基线沿用 v1.7.0/v1.7.1 对标与 E2E 结果。

## 已知限制

同 v1.7.1：`tcpdump` 唯一 501；无 JT1078、官方 Admin/三级上报大盘、ZEGO/Agora；
v6 代理元数据为运行时注册表；配置为 TOML+Env+reload；GB28181/ONVIF 未真机联调。
