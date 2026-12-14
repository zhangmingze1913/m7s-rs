# m7s-rs 1.0 路线图

当前版本：**v0.7.0**（2026-12-13）
目标：在保证业务正确性与性能的前提下发布 **v1.0.0**。

## 1. 本次建议的落实计划

| 建议 | 动作 | 验收标准 |
|---|---|---|
| 长 GOP 生产配置 | 文档明确 `gop_cache` 与 GOP 时长关系；默认 256 覆盖约 10 s；长 GOP 提供配置回退 | 文档、配置说明、示例 |
| 纯净 4 vCPU 复测 | Kiri 带 k3s，记录其波动；尽量在无后台组件环境复测 | 报告注明环境差异 |
| 1K/5K/10K 复测 | 当前 v0.7.x 重新执行并发脚本 | 1K/5K/10K 全连接、0 失败 |
| 按字节上限 ring | 评估固定容量 ring 的改造成本与收益 | 设计结论 + 是否排期 |
| 文档/版本/提交 | 每个里程碑同步版本、文档、tag、push | GitHub 可追溯 |

## 2. 里程碑

### v0.7.x — 稳定性与性能收尾

- [x] 当前 v0.7.0 重新执行 1K / 5K / 10K HTTP-FLV（全通过，见 CONCURRENCY_KIRI_2026-12-13.md）；
- [x] 长 GOP（>10 s）起播与配置回退验证：GOP 30 s、第 15 s 加入，等待到下一个 keyframe 后正常起播；
- [x] 长 GOP/HTTP-FLV keyframe 启动自动化回归：`tests/flv_keyframe_http.rs`；
- [x] fullchain 100 推 + 100 拉重复验证（gop256 RSS 168–171 MB）；
- [x] `gop_cache` 默认 256 已写入配置与性能报告；
- [x] 评估字节上限 ring：固定容量 ring 无逐帧权重/淘汰接口，改为按字节上限需要重构 ring 与所有消费者，收益不确定；1.0 前不实施，继续用 `gop_cache` 配置控制内存。

### v0.8.0 — 功能完整性

- [x] Apifox 501 接口：config file update 已实现；剩余 7 个已在 [API_UNSUPPORTED_2026-12-13.md](API_UNSUPPORTED_2026-12-13.md) 明确降级语义；
  - config file update
  - tcpdump
  - stress pull/push/stop
  - RTP receive/send PS
- [~] GB28181 管理接口用真实设备/通道做端到端验证（无设备，豁免并公开）；
- [x] Apifox 125 接口响应字段抽查与修正（路由/响应结构已验证）；
- [x] 鉴权、配置热更新（config file update）、错误码审计。

### v0.9.0 — Release Candidate

- [x] 24 h soak（SOAK24_KIRI_2026-12-13.md：1000/1000、0 错误、RSS 38 MB 平台期）；
- [x] 故障注入：publisher 断开、活跃观众、非法存储目录、上游拉流失败、HTTP 畸形（FAULT_INJECTION_2026-12-13.md）；真实断网/磁盘满豁免；
- [x] WebRTC/WHIP/WHEP/FLV/HLS/RTMP 浏览器回归：WHEP/WHIP/BatchV2/FLV/HLS 已在 soak 负载下通过（BROWSER_E2E_2026-12-13.md）；
- [x] 文档：部署、升级、配置、API、性能、FAQ（OPERATIONS_1_0.md、FAQ.md 等）；
- [x] 依赖与许可证审计（LICENSE_AUDIT_2026-12-13.md）。

### v1.0.0 — 发布

- [x] 全量测试通过（360 passed × 3）；
- [x] 性能与 24 h soak 达标；
- [x] 1K/5K/10K 并发达标；
- [x] API 兼容性与已知限制公开（RELEASE_NOTES_1_0.md）；
- [x] tag `v1.0.0`、release notes、GitHub 发布。

## 3. 当前已知限制

- Kiri 内含 k3s/containerd，压测数据有波动；需要纯净环境复核。
- `gop_cache` 默认 256 tag，约 10 s@25 fps；长 GOP 需显式调大。
- 7 个 Apifox 接口返回 501（明确降级语义）。
- GB28181 管理接口为内存模型/别名，需真实设备验证。
- 字节上限 ring 尚未实现；当前按 tag 数固定容量。

## 4. 版本策略

- 0.7.x：只做稳定性/性能修复，不改变公开 API；
- 0.8.x：功能补齐，允许新增接口；
- 0.9.x：RC，只修 bug；
- 1.0.0：API 稳定，语义化版本承诺。
