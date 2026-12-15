# m7s-rs 文档索引

> 当前状态以本页「现行文档」为准；历史计划/早期报告已移至 [`archive/`](archive/)，仅作追溯，不再代表最新状态。

## 1. 入门与总览

| 文档 | 用途 |
|---|---|
| [../README.md](../README.md) | 项目总览、快速开始、协议/端口/配置/性能证据 |
| [ARCHITECTURE.md](ARCHITECTURE.md) | 运行时架构、RingBuffer、Dispatcher、分层 |
| [PROTOCOL_MATRIX.md](PROTOCOL_MATRIX.md) | 协议能力/限制矩阵 |
| [PLUGINS.md](PLUGINS.md) | 插件/workspace crate 说明 |
| [MONIBUCA_SITE_REVIEW_2026-12-15.md](MONIBUCA_SITE_REVIEW_2026-12-15.md) | 官网审阅、对照与优化决策 |
| [MONIBUCA_GAP_REVIEW_2026-12-15.md](MONIBUCA_GAP_REVIEW_2026-12-15.md) | v1.4.0 功能差异复盘与剩余差距 |
| [MONIBUCA_V6_HANDS_ON_2026-12-15.md](MONIBUCA_V6_HANDS_ON_2026-12-15.md) | v6 beta 实机上手、性能对照与 v1.5.0 v6 REST/config 兼容 |
| [ROADMAP_1_0.md](ROADMAP_1_0.md) | 1.0 路线图与完成状态 |

## 2. 部署与运维

| 文档 | 用途 |
|---|---|
| [OPERATIONS_1_0.md](OPERATIONS_1_0.md) | 部署、端口、配置、观测、故障、升级、安全 |
| [DEPLOY_CONTAINER.md](DEPLOY_CONTAINER.md) | Docker/K8s 部署 |
| [FAQ.md](FAQ.md) | 常见问题 |
| [TLS.md](TLS.md) | TLS/RTMPS/WSS 配置 |
| [CLIENTS.md](CLIENTS.md) | 客户端/推拉流示例 |

## 3. API 与鉴权

| 文档 | 用途 |
|---|---|
| [APIFOX_API_EVALUATION_2026-12-13.md](APIFOX_API_EVALUATION_2026-12-13.md) | Apifox 125 接口评测与覆盖 |
| [API_UNSUPPORTED_2026-12-13.md](API_UNSUPPORTED_2026-12-13.md) | 明确 501 的接口与替代方案 |
| [RBAC_AUDIT.md](RBAC_AUDIT.md) | 管理面鉴权/RBAC/审计 |
| [GRPC.md](GRPC.md) | gRPC 服务与 TLS/token |
| [APIFOX_APIS_2026-12-13.csv](APIFOX_APIS_2026-12-13.csv)、[APIFOX_PATHS_2026-12-13.txt](APIFOX_PATHS_2026-12-13.txt)、[APIFOX_PROBE_2026-12-13.tsv](APIFOX_PROBE_2026-12-13.tsv) | API 清单与探测原始数据 |

## 4. 协议与功能

| 文档 | 用途 |
|---|---|
| [RTMP.md](RTMP.md)、[RTSP.md](RTSP.md)、[SRT.md](SRT.md)、[WEBRTC.md](WEBRTC.md)、[WEBTRANSPORT.md](WEBTRANSPORT.md)、[GB28181.md](GB28181.md)、[ONVIF.md](ONVIF.md) | 各协议实现与测试 |
| [RTSP_ACCEPTANCE.md](RTSP_ACCEPTANCE.md)、[RTSP_PULL.md](RTSP_PULL.md) | RTSP 验收/拉流细节 |
| [QUIC_CLUSTER.md](QUIC_CLUSTER.md)、[CLUSTER_TEST.md](CLUSTER_TEST.md) | Origin/Edge 集群 |
| [ROOM_LIVE.md](ROOM_LIVE.md) | 房间/直播/会议/客服 |
| [NATIVE_MEDIA.md](NATIVE_MEDIA.md) | 原生 MP4/HLS/录制/截图/转码/SEI/混流 |
| [MYSQL.md](MYSQL.md)、[ONTO_DB.md](ONTO_DB.md) | 数据库/元数据持久化 |
| [DYNAMIC_PLUGINS.md](DYNAMIC_PLUGINS.md) | 动态插件与 WASM |

## 5. 验证与性能

| 文档 | 用途 |
|---|---|
| [SOAK24_KIRI_2026-12-13.md](SOAK24_KIRI_2026-12-13.md) | 24 h soak 最终报告 |
| [CHAIN_STRESS_2026-12-15.md](CHAIN_STRESS_2026-12-15.md) | v1.2.0 全面链路压测（SRT/HLS/RTSP/浏览器 + 并发 + 60 min soak） |
| [FULLCHAIN_1_3_0_2026-12-15.md](FULLCHAIN_1_3_0_2026-12-15.md) | v1.3.0 全链路回归（RTP/PS 环回 + 协议 + 并发 + 30 min soak） |
| [FULLCHAIN_1_4_0_2026-12-15.md](FULLCHAIN_1_4_0_2026-12-15.md) | v1.4.0 stress API + 全链路回归 |
| [PERF_FULLCHAIN_KIRI_2026-12-13.md](PERF_FULLCHAIN_KIRI_2026-12-13.md) | 100 推 + 100 拉与 gop_cache 对比 |
| [CONCURRENCY_KIRI_2026-12-13.md](CONCURRENCY_KIRI_2026-12-13.md) | 1K/5K/10K 并发 |
| [PURE_4VCPU_2026-12-14.md](PURE_4VCPU_2026-12-14.md) | 冻结 k3s 后 4 vCPU 复测 |
| [REAL_STREAM_E2E_2026-12-14.md](REAL_STREAM_E2E_2026-12-14.md) | 真实 H.264/AAC HLS/RTSP/浏览器 E2E |
| [BROWSER_E2E_2026-12-13.md](BROWSER_E2E_2026-12-13.md) | WHEP/WHIP/BatchV2/FLV/HLS 浏览器回归 |
| [HLS_RTSP_SRT_2026-12-13.md](HLS_RTSP_SRT_2026-12-13.md) | HLS TS 结构 + RTSP/SRT 协议测试 |
| [FAULT_INJECTION_2026-12-13.md](FAULT_INJECTION_2026-12-13.md) | 故障注入与恢复 |
| [GB28181_VALIDATION_2026-12-13.md](GB28181_VALIDATION_2026-12-13.md) | GB28181 真机验证边界 |
| [TESTING.md](TESTING.md) | 测试方法与测试集 |
| [LICENSE_AUDIT_2026-12-13.md](LICENSE_AUDIT_2026-12-13.md) | 依赖许可证审计 |

## 6. 发布

| 文档 | 用途 |
|---|---|
| [RELEASE_PROCESS.md](RELEASE_PROCESS.md) | 发布流程与门禁 |
| [V0_9_RC_CHECKLIST.md](V0_9_RC_CHECKLIST.md) | RC 检查清单 |
| [RELEASE_BUILD_2026-12-14.md](RELEASE_BUILD_2026-12-14.md) | release 构建与冒烟 |
| [RELEASE_GATE_2026-12-14.md](RELEASE_GATE_2026-12-14.md) | release gate 实测 |
| [RELEASE_NOTES_1_6_0.md](RELEASE_NOTES_1_6_0.md)、[RELEASE_NOTES_1_5_0.md](RELEASE_NOTES_1_5_0.md)、[RELEASE_NOTES_1_4_0.md](RELEASE_NOTES_1_4_0.md)、[RELEASE_NOTES_1_3_0.md](RELEASE_NOTES_1_3_0.md)、[RELEASE_NOTES_1_2_0.md](RELEASE_NOTES_1_2_0.md)、[RELEASE_NOTES_1_1_0.md](RELEASE_NOTES_1_1_0.md)、[RELEASE_NOTES_1_0_1.md](RELEASE_NOTES_1_0_1.md)、[RELEASE_NOTES_1_0.md](RELEASE_NOTES_1_0.md) | 各版本说明 |

## 7. 历史归档

[`archive/`](archive/) 保存早期 V5/V6 差异分析、阶段计划、旧压测/验收报告与旧架构文档。
这些文档日期较早、部分内容已过时或链接指向旧路径；仅用于追溯，不应作为当前行为依据。
