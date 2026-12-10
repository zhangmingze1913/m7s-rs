# 文档索引

> 当前权威状态以本页「现行文档」为准；带日期的早期快照保留作历史记录，不再代表最新状态。

## 现行文档

| 文档 | 用途 |
|---|---|
| [FINAL_DELIVERY_2026-12-09.md](FINAL_DELIVERY_2026-12-09.md) | 最终交付摘要（能力/质量门/未完成项） |\n| [PERF_OPTIMIZATION_2026-12-09.md](PERF_OPTIMIZATION_2026-12-09.md) | 干净环境性能基准与优化记录 |\n| [MONIBUCA_PLUGIN_GAP_PLAN_2026-12-10.md](MONIBUCA_PLUGIN_GAP_PLAN_2026-12-10.md) | Monibuca 协议插件差异与分阶段实施规划 |\n| [STRESS_MONIBUCA_OFFICIAL_2026-12-10.md](STRESS_MONIBUCA_OFFICIAL_2026-12-10.md) | 官方 stress + Go v5 SDK 兼容/性能测试 |\n| [FINAL_PARITY_REPORT_2026-12-09.md](FINAL_PARITY_REPORT_2026-12-09.md) | 与 Monibuca v5/v6 的最终能力矩阵、差距与验证证据 |
| [PARITY_STATUS_2026-12-09.md](PARITY_STATUS_2026-12-09.md) | 分项对齐状态与性能数据 |
| [ACCEPTANCE_MATRIX.md](ACCEPTANCE_MATRIX.md) | 验收矩阵与明确未完成项 |
| [DELIVERY.md](DELIVERY.md) | 交付说明、检查清单、发布流程 |
| [REMAINING_GAPS.md](REMAINING_GAPS.md) | 仍待完成/待实机验证项 |
| [MONIBUCA_V5_PARITY_PLAN.md](MONIBUCA_V5_PARITY_PLAN.md) | 实施计划与逐轮实现日志（追加式） |
| [ARCHITECTURE.md](ARCHITECTURE.md) | 运行时架构与数据面设计 |
| [CLUSTER_TEST.md](CLUSTER_TEST.md) | 集群/QUIC 测试 |
| [LOAD_TEST.md](LOAD_TEST.md) | 压测方法与历史结果 |
| [10K_REAL_STREAMS.md](10K_REAL_STREAMS.md) | 10K 真实 RTMP 流验证 |
| [GB28181.md](GB28181.md) | GB28181 信令/媒体说明 |
| [HLS_INTEROP.md](HLS_INTEROP.md) | HLS 互操作与编解码验证 |
| [DEPLOY_CONTAINER.md](DEPLOY_CONTAINER.md) | 容器与部署 |

部署清单在仓库 [`deploy/k8s/m7s-rs.yaml`](../deploy/k8s/m7s-rs.yaml)；
发布标签见 [v0.3.0](https://github.com/zhangmingze1913/m7s-rs/releases/tag/v0.3.0)（含 RTSP H265 推流/播放、传统 MP4 AAC、查询 token）。

## 历史快照（保留，不代表最新状态）

- `V6_DIFF_2026-11-18.md`、`V5_V6_COMPARISON.md`：早期 v5/v6 差异分析；
- `AUDIT.md`、`REVIEW.md`、`GAP_ANALYSIS.md`、`IMPLEMENTATION_PLAN_V6_GAP.md`、`MONIBUCA_V5_GAP_ANALYSIS.md`：阶段性审计与计划；
- `BASELINE.md`、`DETAILED_DESIGN.md`、`ARCHITECTURE_LEGACY.md`：早期基线与设计。

## 快速验证

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
node web/sdk_test.cjs
node web/admin/test.cjs
powershell -File scripts/perf_gate.ps1 -Viewers 5000
```

| [MONIBUCA_SOURCE_DIFF_2026-12-11.md](MONIBUCA_SOURCE_DIFF_2026-12-11.md) | Monibuca v5 源码复核与当前差异 |

| [STRESS_MONIBUCA_WSL_2026-12-11.md](STRESS_MONIBUCA_WSL_2026-12-11.md) | WSL2 Linux release + 官方 stress 100/100 推拉结果 |
