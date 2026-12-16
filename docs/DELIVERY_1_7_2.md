# m7s-rs v1.7.2 交付说明（补丁版）

日期：2026-12-16  
版本：`1.7.2`  
Tag / Release：`v1.7.2`  
基线：[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)（完整功能/部署/升级/限制）、[DELIVERY_1_7_1.md](DELIVERY_1_7_1.md)（Content-Length 修复与 WHIP/WHEP E2E）

## 增量

| 类别 | 内容 |
|---|---|
| 文档准确性 | README 端口表（gRPC/QUIC/ONVIF/GB28181）、10K 并发区间、环境变量列表按代码与多轮实测修正 |
| 配置一致性 | `M7S_GB28181_ENABLED` 生效；`M7S_ONVIF_ENABLED=0` 关闭 ONVIF |
| 代理健壮性 | v6 `/webrtc/whip|whep` 代理按 `[webrtc] whip_bind/whep_bind` 解析上游，不再硬编码 8081/8082 |
| 测试 | `tests/webrtc_compat.rs` 改用自定义端口 18081/18082 验证配置驱动转发 |

## 验证证据

- 全量测试 **373 passed, 0 failed**；fmt / clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.7.2` → READY；
- 性能与 E2E 沿用：v1.7.0 同机对标（100 推+100 拉 CPU 309 vs 1001 ticks；1K CPU 861 vs 3797 ticks）；
  v1.7.1 WHIP/WHEP 8180 实机（WHEP connected，142,893 B / 256 包）。

## 升级/回滚

- 从 1.7.x 直接替换二进制；无配置/数据变更；
- 回滚到 `v1.7.1` 或 `v1.7.0` 均可；
- 已知限制同 `DELIVERY_1_7_0.md` 第 5 节。
