# Apifox 未实现接口说明（v0.8，2026-12-13）

本文档明确 Apifox 125 接口中仍返回 **501 Not Implemented** 的能力、原因与替代方案。
目标：1.0 前要么实现，要么以明确降级语义公开，避免“路由存在但语义不明”。

## 1. 当前 501 列表（7 个路径）

| 接口 | 原因 | 替代方案 |
|---|---|---|
| `/debug/api/tcpdump` | 需要 `CAP_NET_RAW`/主机抓包权限，容器内不应默认开放 | 宿主机使用 `tcpdump`；或挂载抓包 sidecar |
| `/stress/api/pull/{protocol}/{pullCount}` | 服务端内建压测需要可控源/目标与隔离策略，尚未设计 | 使用 `examples/rtmp_push_load` + `examples/flv_pull_load` |
| `/stress/api/push/{protocol}/{pushCount}` | 需要内建合成源与出站 RTMP 客户端管理 | 使用 `examples/rtmp_push_load` 指向目标 |
| `/stress/api/stop/pull` | 同上 | 停止外部压测进程 |
| `/stress/api/stop/push` | 同上 | 停止外部压测进程 |
| `/rtp/receive/ps` | 需要 GB/PS 会话上下文与完整 PS 解复用 | 使用 GB28181/RTSP 接入 |
| `/rtp/send/ps` | 需要 PS 复用与目标会话 | 使用 GB28181/RTSP 转发 |

已实现：

- `/api/config/file/update`（v0.7.4）
- `/stress/api/count` 返回 0 计数（无内建压测时）

## 2. 响应约定

- 未实现能力统一返回 HTTP **501**；
- JSON：`{"code":501,"message":"<reason>"}`；
- 不接受“静默成功”或空数据，避免调用方误判。

## 3. 1.0 决策

- 上述 7 个接口在 1.0 中**继续作为明确不支持能力**，并在 API 文档标注；
- 若后续版本实现，需增加：
  - 鉴权与资源配额；
  - 压测任务生命周期/停止/超时；
  - 抓包权限模型；
  - PS 会话上下文；
- 1.0 Release Notes 将列出这些限制。
