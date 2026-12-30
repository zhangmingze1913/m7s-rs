# m7s-rs 文档索引

> 现行文档以本页为准；历史计划/旧报告已归档到 [`archive/`](archive/)，仅供追溯。

## 1. 总览与定位

| 文档 | 用途 |
|---|---|
| [../README.md](../README.md) | 项目总览、快速开始、性能对标、限制 |
| [ARCHITECTURE.md](ARCHITECTURE.md) | 运行时架构、RingBuffer、Dispatcher、分层 |
| [PROTOCOL_MATRIX.md](PROTOCOL_MATRIX.md) | 协议/能力矩阵 |
| [PLUGINS.md](PLUGINS.md) | 插件与 workspace crate |
| [COMPATIBILITY.md](COMPATIBILITY.md) | Monibuca v5/Apifox 与 v6 REST/config 兼容矩阵 |
| [MONIBUCA_V6_HANDS_ON_2026-12-15.md](MONIBUCA_V6_HANDS_ON_2026-12-15.md) | 官方 v6 beta 实机上手、同机性能对照 |
| [MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md](MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md) | 按 v6 官网文档逐项核对实现能力与差异 |
| [MONIBUCA_SITE_REVIEW_2026-12-15.md](MONIBUCA_SITE_REVIEW_2026-12-15.md) | 官网审阅与优化决策 |

## 2. 性能与验证

| 文档 | 用途 |
|---|---|
| [PERFORMANCE_1_7_0_2026-12-16.md](PERFORMANCE_1_7_0_2026-12-16.md) | v1.7.0 与 v6 同机对标、dispatcher 自动分片 A/B |
| [FULLCHAIN_1_7_3_2026-12-16.md](FULLCHAIN_1_7_3_2026-12-16.md) | v1.7.3 全链路压测（100 推+100 拉、1K/5K/10K、15 min soak）与 v6 复测对标 |
| [EXTREME_1_7_4_2026-12-16.md](EXTREME_1_7_4_2026-12-16.md) | v1.7.4 极限压测（30K 观众、3.12 Gbps 扇出、1000 流）与 late-joiner 内存优化 |
| [OPTIMIZATION_1_8_0_2026-12-16.md](OPTIMIZATION_1_8_0_2026-12-16.md) | Monibuca RingBuffer/Dispatcher 设计借鉴、v1.8.0 共享 backlog/无分配扫描优化与全场景复测 |
| [OPTIMIZATION_1_9_0_2026-12-16.md](OPTIMIZATION_1_9_0_2026-12-16.md) | 执行 v1.8 建议：无读任务 hub、256 KB 背压、TCP 调优与双目标 50K 观众验证 |
| [OPTIMIZATION_1_10_0_2026-12-16.md](OPTIMIZATION_1_10_0_2026-12-16.md) | 架构/流管理对标、WaitQueue 差异实现、80K/100K 多目标验证与全场景复测 |
| [OPTIMIZATION_1_11_0_2026-12-17.md](OPTIMIZATION_1_11_0_2026-12-17.md) | 连接期 future 实测与瘦身（handle 79 KB→4.9 KB）、30K RSS 535 MB、10K RSS 40 MB 与全场景复测 |
| [OPTIMIZATION_1_12_0_2026-12-17.md](OPTIMIZATION_1_12_0_2026-12-17.md) | Web SDK 适配层辨析、serve future 592 B、HLS WaitQueue、8 目标×12.5K 100K 验证与全场景复测 |
| [OPTIMIZATION_1_13_0_2026-12-17.md](OPTIMIZATION_1_13_0_2026-12-17.md) | 独立 Windows 压测机 50K 全量、混合 100K 尝试、HLS WaitQueue 超时 404 收口 |
| [OPTIMIZATION_1_14_0_2026-12-17.md](OPTIMIZATION_1_14_0_2026-12-17.md) | 认证/WS-FLV 快速路径、RTMP WaitQueue 核对、376 项测试与复测 |
| [OPTIMIZATION_1_15_0_2026-12-17.md](OPTIMIZATION_1_15_0_2026-12-17.md) | 连接 future 再瘦身（handle 4,872→1,728 B、FLV 在途 ~2.3 KB）、30K 514 MB、独立 50K 1.01 GB |
| [OPTIMIZATION_1_16_0_2026-12-17.md](OPTIMIZATION_1_16_0_2026-12-17.md) | 30K 峰值根因（live out 队列）、自适应慢观众上限 16–256 KB、out 对象池、Agora/Zego 客户端适配层 |
| [OPTIMIZATION_1_17_0_2026-12-17.md](OPTIMIZATION_1_17_0_2026-12-17.md) | Agora/Zego 适配层真实浏览器 E2E、服务端内嵌同源资源、WHEP 信令超时修正、allocator 评估 |
| [OPTIMIZATION_1_24_0_2026-12-18.md](OPTIMIZATION_1_24_0_2026-12-18.md) | **差异功能实现**：tcpdump 抓包、独立 IDR 索引、WHIP Opus→AAC、细粒度错误码/Web Audio 增益、jemalloc 可选 feature |
| [OPTIMIZATION_1_25_0_2026-12-19.md](OPTIMIZATION_1_25_0_2026-12-19.md) | **WHEP 15 s 根因修复**（HTTP 响应连接等待 ICE→代理 EOF）、浏览器 WHIP H264+Opus→AAC 端到端、FLV hub 保留 AAC ASC |
| [OPTIMIZATION_1_26_0_2026-12-19.md](OPTIMIZATION_1_26_0_2026-12-19.md) | **G.711 PCMU/PCMA→AAC**、默认分配器容量回归（30K 观众/8K 流/24K 扇出）、WebRTC/适配层复测 |
| [OPTIMIZATION_1_27_0_2026-12-19.md](OPTIMIZATION_1_27_0_2026-12-19.md) | **WHIP 服务端码本收敛**（H.264-only 注册 + Opus/PCMU/PCMA）：直接 SDP 自动协商 H.264、PCMU/ffmpeg/适配层回归、Firefox 尝试记录 |
| [OPTIMIZATION_1_28_0_2026-12-19.md](OPTIMIZATION_1_28_0_2026-12-19.md) | **Firefox 160 多浏览器 E2E**（WHEP audio-only + WHIP audio-only）、audio-only WHEP 视频 transceiver 修复、Chrome 回归 |
| [THRESHOLD_1_29_0_2026-12-19.md](THRESHOLD_1_29_0_2026-12-19.md) | **全场景复测与阈值更新**：30K/50K/60K 观众、8K 流、24K 扇出（4 vCPU/10.9 GB 默认分配器）；60K 客户端端口上限分析 |
| [OPTIMIZATION_1_30_0_2026-12-19.md](OPTIMIZATION_1_30_0_2026-12-19.md) | **Firefox 160 全音视频 E2E**：Cisco OpenH264 GMP 2.6.0、WHEP 解码 64 帧 H264、WHIP H264+Opus→AAC、audio-only 回退 |
| [OPTIMIZATION_1_31_0_2026-12-19.md](OPTIMIZATION_1_31_0_2026-12-19.md) | **WHIP VP8→H264 opt-in**（`M7S_WHIP_VP8=1`）：VP8 RTP→IVF→libx264→FLV；Chrome VP8 / Firefox 无插件 VP8 实测 |
| [OPTIMIZATION_1_32_0_2026-12-19.md](OPTIMIZATION_1_32_0_2026-12-19.md) | **`/api/streams` 直写字节序列化**：8K 流默认 4.8× / brief 9.7× 加速、逐字节不变测试、微基准/HTTP 实测 |
| [OPTIMIZATION_1_33_0_2026-12-19.md](OPTIMIZATION_1_33_0_2026-12-19.md) | **`/api/streams` 序列化收尾**：rfc3339 直写、260/165 B/流精确预分配、读锁内仅 Arc 快照；微基准 full 13.64 ms / brief 7.54 ms，真实 HTTP 波动如实记录 |
| [AB_1_34_0_2026-12-21.md](AB_1_34_0_2026-12-21.md) | **A/B 测试 v1.33 vs v1.34**：快速 JSON 字符串/整数追加；微基准 full -22.6%/brief -18.7%，真实 HTTP 8K 流 full -1.6%/brief -9.2%，保留发布判定 |
| [AB_1_35_0_2026-12-21.md](AB_1_35_0_2026-12-21.md) | **A/B 测试 v1.34 vs v1.35**：BTreeMap 有序流表去排序 + p99 复用缓冲/select_nth；p99 算法 -65.8~-84.0%、微基准 full -35.8%/brief -47.1%、真实 HTTP full -16.6%/brief -46.0%，保留发布 |
| [AB_1_36_0_2026-12-30.md](AB_1_36_0_2026-12-30.md) | **A/B 测试 v1.35 vs v1.36**：快速 RFC3339 字节直写；微基准 full -21.7%、真实 HTTP full -25.3%，brief 未改无退化，保留发布（Kiri 重置后重建基线） |
| [AB_1_37_0_2026-12-30_REJECTED.md](AB_1_37_0_2026-12-30_REJECTED.md) | **A/B 拒绝记录（v1.37 候选，已回退不发布）**：原子 codec 缓存微基准更快，但 Kiri 两轮真实 HTTP full +2.3%/+5.6%，Windows 实体机原生复测 full +13.5%/brief +8.0% → 回退（后续发布 v1.38.0 的不同候选） |
| [AB_1_38_0_2026-12-30.md](AB_1_38_0_2026-12-30.md) | **A/B 测试 v1.36 vs v1.38（Windows 实体机原生）**：`/api/streams` 响应缓冲复用池；微基准 full -6.4%/brief -7.3%，真实 HTTP full -21.7%/-19.2%、40 样本 brief -13.4%，保留发布 |
| [OPTIMIZATION_1_23_0_2026-12-18.md](OPTIMIZATION_1_23_0_2026-12-18.md) | **8K 流监控 API 优化**：`/api/summary` 原子聚合（~20 ms）、`/api/streams?brief=1`（-36% 载荷）、实测 |
| [THRESHOLD_1_22_0_2026-12-18.md](THRESHOLD_1_22_0_2026-12-18.md) | **全业务压力测试与设备阈值**（30K/40K/50K/60K 观众、扇出 24K/9.46 Gbps、8K 流、WaitQueue/HLS/SRT/全链路；失败边界与调优建议） |
| [FINAL_BENCHMARK_1_19_0_2026-12-17.md](FINAL_BENCHMARK_1_19_0_2026-12-17.md) | 全场景复测与 v6 对标（30K 403 MB、独立 50K 788 MB、4K 扇出 3.10 Gbps、1K 流、并发、v6 3.4–4.7× CPU） |
| [OPTIMIZATION_1_21_0_2026-12-17.md](OPTIMIZATION_1_21_0_2026-12-17.md) | **WHEP 先 add track 再 set_remote_description 实验**（仍 15.1 s；E2E 功能无回归；排除顺序假设） |
| [OPTIMIZATION_1_20_1_2026-12-17.md](OPTIMIZATION_1_20_1_2026-12-17.md) | WHIP-first vs WHEP：15 s 属 WHEP 方向特定问题（全新浏览器 WHIP 2.3 s、WHEP 15 s） |
| [OPTIMIZATION_1_20_0_2026-12-17.md](OPTIMIZATION_1_20_0_2026-12-17.md) | prewarm 实验、WHEP 默认候选修正（NAT/接口过滤）、15 s 仍未解决 |
| [OPTIMIZATION_1_19_2_2026-12-17.md](OPTIMIZATION_1_19_2_2026-12-17.md) | WHEP 15 s 冷启动浏览器侧实验（服务端/并发预热无效；后由 v1.20 修正“第二个 WHEP 7 ms”为 WHIP） |
| [OPTIMIZATION_1_19_0_2026-12-17.md](OPTIMIZATION_1_19_0_2026-12-17.md) | WHEP 冷启动 UDP4-only 候选实验（阴性结果、未消除 15 s） |
| [OPTIMIZATION_1_18_0_2026-12-17.md](OPTIMIZATION_1_18_0_2026-12-17.md) | WebRTC ICE link-local 过滤、适配层流事件修复、Zego 质量上报事件、E2E 复测 |
| [ADAPTERS.md](ADAPTERS.md) | Agora/Zego 浏览器适配包（`web/adapters/`）API、协议映射、测试与边界 |
| [SOAK24_KIRI_2026-12-13.md](SOAK24_KIRI_2026-12-13.md) | 24 h soak 最终报告 |
| [REAL_STREAM_E2E_2026-12-14.md](REAL_STREAM_E2E_2026-12-14.md) | 真实 H.264/AAC HLS/RTSP/浏览器 E2E |
| [BROWSER_E2E_2026-12-13.md](BROWSER_E2E_2026-12-13.md) | WHEP/WHIP/BatchV2/FLV/HLS 浏览器回归 |
| [HLS_RTSP_SRT_2026-12-13.md](HLS_RTSP_SRT_2026-12-13.md) | HLS 分片/RTSP/SRT 协议验证 |
| [FAULT_INJECTION_2026-12-13.md](FAULT_INJECTION_2026-12-13.md) | 故障注入与恢复 |
| [GB28181_VALIDATION_2026-12-13.md](GB28181_VALIDATION_2026-12-13.md) | GB28181 真机验证边界 |
| [LICENSE_AUDIT_2026-12-13.md](LICENSE_AUDIT_2026-12-13.md) | 依赖许可证审计 |
| [TESTING.md](TESTING.md) | 测试方法与测试集 |

## 3. 部署与运维

| 文档 | 用途 |
|---|---|
| [OPERATIONS_1_0.md](OPERATIONS_1_0.md) | 部署、端口、配置、观测、故障、升级、安全 |
| [DEPLOY_CONTAINER.md](DEPLOY_CONTAINER.md) | Docker/K8s 部署 |
| [FAQ.md](FAQ.md) | 常见问题 |
| [TLS.md](TLS.md) | TLS/RTMPS/WSS |
| [CLIENTS.md](CLIENTS.md) | 客户端/推拉流示例 |
| [RELEASE_PROCESS.md](RELEASE_PROCESS.md) | 发布流程与门禁 |
| [DELIVERY_1_19_0.md](DELIVERY_1_19_0.md)、[DELIVERY_1_18_1.md](DELIVERY_1_18_1.md)、[DELIVERY_1_18_0.md](DELIVERY_1_18_0.md)、[DELIVERY_1_17_0.md](DELIVERY_1_17_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md) | v1.19.0 UDP4 实验、v1.18.1 冷启动定位、v1.18.0 ICE 过滤/事件质量、v1.17.0 浏览器 E2E 与完整基线 |

## 4. API 与鉴权

| 文档 | 用途 |
|---|---|
| [COMPATIBILITY.md](COMPATIBILITY.md) | v5/v6/config/RTP-PS/stress API 对照 |
| [APIFOX_API_EVALUATION_2026-12-13.md](APIFOX_API_EVALUATION_2026-12-13.md) | Apifox 125 接口评测 |
| [API_UNSUPPORTED_2026-12-13.md](API_UNSUPPORTED_2026-12-13.md) | 唯一 501（tcpdump）与替代方案 |
| [RBAC_AUDIT.md](RBAC_AUDIT.md) | 管理面鉴权/RBAC/审计 |
| [GRPC.md](GRPC.md) | gRPC 服务与 TLS/token |
| [LICENSE.md](LICENSE.md) | 授权/版本/激活 |
| [APIFOX_*.csv/txt/tsv](.) | API 清单与探测原始数据 |

## 5. 协议与功能

| 文档 | 用途 |
|---|---|
| [RTMP.md](RTMP.md)、[RTSP_ACCEPTANCE.md](RTSP_ACCEPTANCE.md)、[RTSP_PULL.md](RTSP_PULL.md)、[SRT.md](SRT.md)、[WEBRTC.md](WEBRTC.md)、[WEBTRANSPORT.md](WEBTRANSPORT.md)、[GB28181.md](GB28181.md)、[ONVIF.md](ONVIF.md) | 各协议实现与测试 |
| [QUIC_CLUSTER.md](QUIC_CLUSTER.md) | Origin/Edge QUIC 集群 |
| [ROOM_LIVE.md](ROOM_LIVE.md) | 房间/直播/会议/客服 |
| [NATIVE_MEDIA.md](NATIVE_MEDIA.md) | 原生 MP4/HLS/录制/截图/转码/SEI/混流 |
| [MYSQL.md](MYSQL.md) | MySQL 用户存储 |
| [DYNAMIC_PLUGINS.md](DYNAMIC_PLUGINS.md) | 动态插件与 WASM |

## 6. 发行说明

| 文档 | 用途 |
|---|---|
| [RELEASE_NOTES_1_23_0.md](RELEASE_NOTES_1_23_0.md) | v1.23.0（8K 流监控 API 优化） |
| [RELEASE_NOTES_1_38_0.md](RELEASE_NOTES_1_38_0.md) | **当前版本**（A/B 驱动响应缓冲复用池：Windows 实体机 full -21.7%/-19.2%、brief -13.4%，保留发布） |
| [RELEASE_NOTES_1_36_0.md](RELEASE_NOTES_1_36_0.md) | v1.36.0（A/B 驱动快速 RFC3339 时间直写：微基准 full -21.7%、真实 HTTP full -25.3%，brief 未改无退化） |
| [RELEASE_NOTES_1_35_0.md](RELEASE_NOTES_1_35_0.md) | v1.35.0（A/B 驱动 BTreeMap 有序流表 + p99 O(n) 选择：p99 算法 -65.8~-84.0%、微基准 -35.8%/-47.1%、HTTP -16.6%/-46.0%） |
| [RELEASE_NOTES_1_34_0.md](RELEASE_NOTES_1_34_0.md) | v1.34.0（A/B 驱动快速 JSON 追加：字符串快速路径 + `push_u64`，微基准 -22.6%/-18.7%、HTTP -1.6%/-9.2%） |
| [RELEASE_NOTES_1_33_0.md](RELEASE_NOTES_1_33_0.md) | v1.33.0（`/api/streams` 序列化收尾：rfc3339 直写/精确预分配/缩短读锁、字节不变） |
| [RELEASE_NOTES_1_32_0.md](RELEASE_NOTES_1_32_0.md) | v1.32.0（`/api/streams` 直写序列化：8K 4.8×/9.7× 加速、字节不变） |
| [RELEASE_NOTES_1_31_0.md](RELEASE_NOTES_1_31_0.md) | v1.31.0（WHIP VP8→H264 opt-in：`M7S_WHIP_VP8=1`、Chrome/Firefox 无插件 VP8 实测） |
| [RELEASE_NOTES_1_30_0.md](RELEASE_NOTES_1_30_0.md) | v1.30.0（Firefox 160 全音视频 E2E：OpenH264 GMP 2.6.0、H264 WHEP/WHIP） |
| [RELEASE_NOTES_1_29_0.md](RELEASE_NOTES_1_29_0.md) | v1.29.0（全场景复测与阈值更新：50K/60K 全量、8K 流、24K 扇出） |
| [RELEASE_NOTES_1_28_0.md](RELEASE_NOTES_1_28_0.md) | v1.28.0（Firefox 多浏览器 E2E、audio-only WHEP 修复、Chrome 回归） |
| [RELEASE_NOTES_1_27_0.md](RELEASE_NOTES_1_27_0.md) | v1.27.0（WHIP 服务端码本收敛、直接 SDP H.264、回归） |
| [RELEASE_NOTES_1_26_0.md](RELEASE_NOTES_1_26_0.md) | v1.26.0（G.711 PCMU/PCMA→AAC、30K/8K/24K 容量回归、WebRTC 复测） |
| [RELEASE_NOTES_1_25_0.md](RELEASE_NOTES_1_25_0.md) | v1.25.0（WHEP 15 s 根因修复、浏览器 WHIP H264+AAC、FLV 配置保留） |
| [RELEASE_NOTES_1_24_0.md](RELEASE_NOTES_1_24_0.md) | v1.24.0（差异功能实现：tcpdump/IDR/Opus→AAC/错误码/Web Audio/jemalloc） |
| [RELEASE_NOTES_1_22_0.md](RELEASE_NOTES_1_22_0.md) | v1.22.0（全业务压力/阈值 + README 重写） |
| [RELEASE_NOTES_1_21_0.md](RELEASE_NOTES_1_21_0.md) | v1.21.0（WHEP track 顺序实验；15 s 仍在） |
| [RELEASE_NOTES_1_20_1.md](RELEASE_NOTES_1_20_1.md) | v1.20.1（WHIP-first vs WHEP 方向定位） |
| [RELEASE_NOTES_1_20_0.md](RELEASE_NOTES_1_20_0.md) | v1.20.0（prewarm 实验、WHEP 默认候选修正、接口过滤） |
| [RELEASE_NOTES_1_19_2.md](RELEASE_NOTES_1_19_2.md) | v1.19.2（WHEP 冷启动浏览器侧定位实验） |
| [RELEASE_NOTES_1_19_1.md](RELEASE_NOTES_1_19_1.md) | v1.19.1（最终全场景复测与对标报告） |
| [RELEASE_NOTES_1_19_0.md](RELEASE_NOTES_1_19_0.md) | v1.19.0（WHEP 冷启动 UDP4-only 候选实验、阴性结果） |
| [RELEASE_NOTES_1_18_1.md](RELEASE_NOTES_1_18_1.md) | v1.18.1（WHEP 冷启动 15 s 定位补丁、诊断脚本） |
| [RELEASE_NOTES_1_18_0.md](RELEASE_NOTES_1_18_0.md) | v1.18.0（ICE link-local 过滤、适配层流事件修复、Zego 质量事件） |
| [RELEASE_NOTES_1_17_0.md](RELEASE_NOTES_1_17_0.md) | v1.17.0（Agora/Zego 适配层真实浏览器 E2E、内嵌同源资源、WHEP 超时修正） |
| [RELEASE_NOTES_1_16_0.md](RELEASE_NOTES_1_16_0.md) | v1.16.0（自适应 out 上限、对象池、30K 410 MB、独立 50K 789 MB、Agora/Zego 适配层） |
| [RELEASE_NOTES_1_15_0.md](RELEASE_NOTES_1_15_0.md) | v1.15.0（handle 1,728 B、FLV 在途 ~2.3 KB、30K 514 MB、独立 50K 1.01 GB） |
| [RELEASE_NOTES_1_14_0.md](RELEASE_NOTES_1_14_0.md) | v1.14.0（认证/WS-FLV 快速路径、RTMP WaitQueue 核对、376 测试） |
| [RELEASE_NOTES_1_13_0.md](RELEASE_NOTES_1_13_0.md) | v1.13.0（独立 Windows 50K 全量、混合 100K、HLS 404 收口） |
| [RELEASE_NOTES_1_12_0.md](RELEASE_NOTES_1_12_0.md) | v1.12.0（serve future 592 B、HLS WaitQueue、8 目标 100K 验证） |
| [RELEASE_NOTES_1_11_0.md](RELEASE_NOTES_1_11_0.md) | v1.11.0（连接期 future 瘦身、30K RSS 535 MB、10K RSS 40 MB） |
| [RELEASE_NOTES_1_10_0.md](RELEASE_NOTES_1_10_0.md) | v1.10.0（WaitQueue、80K/100K 验证、架构/流管理对标） |
| [RELEASE_NOTES_1_9_0.md](RELEASE_NOTES_1_9_0.md) | v1.9.0（无读任务 hub、256 KB 背压、50K 双目标验证） |
| [RELEASE_NOTES_1_8_0.md](RELEASE_NOTES_1_8_0.md) | v1.8.0（零拷贝优化） |
| [RELEASE_NOTES_1_7_4.md](RELEASE_NOTES_1_7_4.md) | v1.7.4（极限压测与优化） |
| [RELEASE_NOTES_1_7_3.md](RELEASE_NOTES_1_7_3.md) | v1.7.3（全链路压测） |
| [RELEASE_NOTES_1_7_2.md](RELEASE_NOTES_1_7_2.md) | v1.7.2（补丁） |
| [RELEASE_NOTES_1_7_1.md](RELEASE_NOTES_1_7_1.md) | v1.7.1（补丁） |
| [RELEASE_NOTES_1_7_0.md](RELEASE_NOTES_1_7_0.md) | v1.7.0 |
| [RELEASE_NOTES_1_6_0.md](RELEASE_NOTES_1_6_0.md)、[RELEASE_NOTES_1_5_0.md](RELEASE_NOTES_1_5_0.md) | 近期版本 |
| [`archive/`](archive/) | 1.0–1.4 Release Notes、旧计划/旧压测/旧验收报告 |

## 7. 历史归档

`archive/` 保存早期 V5/V6 差异分析、阶段计划、旧压测/验收报告、旧架构与旧版本文档；
仅用于追溯，不代表当前行为。
