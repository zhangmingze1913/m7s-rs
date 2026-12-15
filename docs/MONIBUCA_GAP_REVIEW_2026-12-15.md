# m7s-rs 与 Monibuca 功能差异复盘（2026-12-15，v1.4.0）

依据：<https://monibuca.com/> 公开文档（v6）、仓库当前代码/测试与 [`archive/`](archive/) 历史对照。
复盘目标：明确已对齐、仍差异与本轮补齐项；不复制闭源实现，保持独立 MIT 实现。

## 1. 本轮补齐

| 项目 | 状态 |
|---|---|
| `/stress/api/push|pull|stop|count|status` | v1.4.0 实现（内置合成流 + HTTP-FLV 客户端，上限 2000；大规模仍推荐独立压测） |
| `/rtp/send/ps`、`/rtp/receive/ps` | v1.3.0 实现 |
| 501 接口 | 7 → 1，仅剩 `/debug/api/tcpdump`（需主机抓包权限） |
| PS 链路 | PTS/DTS、连续 PES、ADTS、4 字节起始码、多 slice 访问单元修复 |
| HLS 链路 | config tag 保留、keyframe 对齐修复（v1.2.0） |
| 文档 | 重写 PROTOCOL_MATRIX / API_UNSUPPORTED / README / FAQ；docs 归档与索引 |

## 2. 能力对照

| 能力 | Monibuca v6（官网） | m7s-rs v1.4.0 | 差异/说明 |
|---|---|---|---|
| RTMP/RTMPS | ✅ | ✅ | 握手/chunk/AMF0/鉴权/GOP；测试+ffmpeg |
| RTSP | ✅ | ✅ | TCP/UDP/Digest/multicast/backchannel；无真机 |
| HTTP-FLV / WS-FLV | ✅ | ✅ | HTTP/WS-FLV、keyframe 门控、10K 并发 |
| HLS | ✅ | ✅ | TS/fMP4/LL-HLS/AES/ABR/DVR；ffmpeg+hls.js 验证 |
| WebRTC WHIP/WHEP | ✅ | ✅ | 独立 8081/8082；BatchV2；TURN 配置；无 TCP ICE 双栈/浏览器 WebTransport |
| SRT | ✅ | ✅ | HSv5/TS 解复用/egress/AES；默认 6000 |
| GB28181 | ✅ | ✅（无真机） | SIP UDP/TCP、Catalog、Invite/Playback、PS/RTP、PTZ、级联、管理 API；真机未联调 |
| WebTransport | ✅ | ✅ | datagram/stream ingest + egress；无浏览器 SDK |
| ONVIF | ✅ | ✅（无真机） | Device/Media2/PTZ/Events、WS-Security、Discovery、客户端、自动拉流 |
| 插件体系 | 26 插件 + Room；内置/动态/WASM | 31 workspace crate；动态/WASM | 结构与数量接近；部分插件为轻量实现 |
| 集群 | QUIC Origin-Edge | QUIC Origin-Edge | 端口 9443 vs 8002；节点/会话/Relay/故障切换 |
| 配置 | YAML，Runtime>DB>Env>File>Default | TOML + Env + reload | 无 DB 配置层（1.x 不重构） |
| 鉴权 | JWT、签名 URL、admission webhook、Signed Policy | token/JWT/publish key/签名 URL/RBAC/审计/webhook | 未做 Signed Policy 完整策略语言 |
| Admin/监控大盘 | 自研 Admin + 三级上报 + 三大仪表盘 | 基础 Admin/Web 播放器/SDK、`/metrics`、告警、SSE | 缺 V6 级运营大盘/房间质量分析 |
| 独立 stress 工具 | `stress` 独立程序 + CLI/Web | `examples/*` + 内置 `/stress/api` | 无同款独立 Web 控制台 |
| ZEGO 兼容层 | 有 | 无 | 不在当前产品目标 |
| tcpdump | 有 | 501（需权限） | 建议宿主机/sidecar |
| 压测工具 | 官方 stress | 外部 examples + 内置 API | 已可满足冒烟与回归 |

## 3. 性能对照

- 官网数据：Ring ~100ns 写入、10K+ 订阅、启动 <1s（官方口径，未在本环境复测官方二进制）；
- m7s-rs 实测：
  - 24 h soak：100 推 + 1,000 拉，RSS 峰值 38 MB、fd 1142、0 错误；
  - 无 k3s 4 vCPU：100 推 + 100 拉 CPU 294–308 ticks、RSS 149–150 MB；
  - 10K HTTP-FLV：100% 连接成功、0 读错误、最大建连 0.74–1.04 s、CPU 1160–1196 ticks；
  - 30/60 min soak：100 流、fd 1122 稳定、RSS 峰值 31 MB。
- 未做 m7s-rs 与官方 v6 二进制的同机 head-to-head；官网闭源二进制未在测试环境安装。

## 4. 仍存在的差距与决策

1. **V6 级 Admin/监控大盘**：工作量大、偏前端；1.x 不复制，保留 `/metrics`/告警/SSE/基础 Admin。
2. **YAML/DB 多层配置、ZEGO 兼容**：与当前 TOML+env 部署模型冲突，暂不重构。
3. **GB28181/ONVIF 真机、VLC/Safari、物理故障注入**：环境限制，已公开为验证边界。
4. **tcpdump**：权限模型不适合容器默认开放；保留 501 与替代方案。
5. **独立 stress Web 控制台**：先以内置 API + examples 覆盖；如需可后续抽独立 crate。

## 5. 结论

- 协议矩阵、插件化、集群、鉴权、压测入口与官网差距已收敛；
- 仅剩 `tcpdump` 1 个 501 与前端/真机类非阻塞差距；
- 本轮未改动数据面，性能回归结果见 [FULLCHAIN_1_4_0_2026-12-15.md](FULLCHAIN_1_4_0_2026-12-15.md)。
