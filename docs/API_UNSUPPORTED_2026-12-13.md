# 未实现/降级接口说明（2026-12-15，v1.3.0 更新）

Apifox 125 个接口中，仍有 **5 个路径**返回 `501 Not Implemented`，均给出明确原因与替代方案。

## 1. 仍返回 501 的接口

| 接口 | 原因 | 替代方案 |
|---|---|---|
| `/debug/api/tcpdump` | 需要 `CAP_NET_RAW`/主机抓包权限，容器内不应默认开放 | 宿主机 `tcpdump` 或抓包 sidecar |
| `/stress/api/pull/{protocol}/{pullCount}` | 服务端内置压测需可控源/目标与隔离策略 | `examples/flv_pull_load` 等外部压测 |
| `/stress/api/push/{protocol}/{pushCount}` | 同上 | `examples/rtmp_push_load` 指向目标 |
| `/stress/api/stop/pull` | 同上 | 停止外部压测进程 |
| `/stress/api/stop/push` | 同上 | 停止外部压测进程 |

历史接口 `/stress/api/count` 仍返回 0 计数（无内置压测任务时）。

## 2. v1.3.0 新实现

| 接口 | 说明 |
|---|---|
| `/rtp/receive/ps` | 绑定 UDP 端口，接收 RTP/PS（含序号重排）、解复用 H.264/AAC 并发布为 `app/name` 流；参数：`stream`、`listen` 或 `port`、`ssrc`（可选） |
| `/rtp/send/ps` | 订阅本地流，将 H.264/AAC 复用为 MPEG-PS 并通过 RTP/UDP 发送到 `target`（如 `udp://127.0.0.1:5000`）；参数：`stream`、`target`、`ssrc`（可选） |
| `/rtp/ps/list` | 列出 RTP/PS 任务及包/字节统计 |
| `/rtp/ps/stop?id=N` | 停止指定 RTP/PS 任务 |

测试：`tests/rtp_ps.rs`（send/receive 环回、HTTP API、参数校验）。

## 3. 响应约定

- 未实现能力统一返回 HTTP **501**；
- JSON：`{"code":501,"message":"<reason>"}`；
- 不接受“静默成功”或空数据，避免调用方误判。

## 4. 相关文档

- [README.md](../README.md) 已知限制
- [HLS_RTSP_SRT_2026-12-13.md](HLS_RTSP_SRT_2026-12-13.md)
- [GB28181.md](GB28181.md)
