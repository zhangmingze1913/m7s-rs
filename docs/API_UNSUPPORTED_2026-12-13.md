# 未实现/降级接口说明（2026-12-15，v1.4.0 更新）

Apifox 125 个接口中，仅剩 **1 个路径**返回 `501 Not Implemented`。

## 1. 仍返回 501 的接口

| 接口 | 原因 | 替代方案 |
|---|---|---|
| `/debug/api/tcpdump` | 需要 `CAP_NET_RAW`/主机抓包权限，容器内不应默认开放 | 宿主机 `tcpdump` 或抓包 sidecar |

## 2. 已实现（v1.3.0 / v1.4.0）

### RTP/PS（v1.3.0）

| 接口 | 说明 |
|---|---|
| `/rtp/receive/ps` | 绑定 UDP，RTP/PS 序号重排与解复用，发布 `app/name` 流 |
| `/rtp/send/ps` | 订阅本地流，H.264/AAC → MPEG-PS → RTP/UDP |
| `/rtp/ps/list`、`/rtp/ps/stop?id=N` | 任务列表与停止 |

### 内置压测 API（v1.4.0）

| 接口 | 说明 |
|---|---|
| `GET /stress/api/push/{protocol}/{count}[?prefix=live/stress_]` | 创建 `count` 路合成 H.264/AAC 流（内部 StreamManager，协议标签仅记录）；`count` 1..=2000 |
| `GET /stress/api/pull/{protocol}/{count}[?stream=live/stress_0][&url=http://...]` | 启动 `count` 个 HTTP-FLV 客户端；`protocol` 支持 `flv`/`http-flv`/`http`；`url` 支持 `%d` 占位 |
| `GET /stress/api/stop/push`、`/stress/api/stop/pull` | 停止并返回停止数量 |
| `GET /stress/api/count` | `{"pull":N,"push":M}` |
| `GET /stress/api/status` | 每路 push 流与 pull 客户端字节/连接数 |

说明：

- 内置压测用于 Apifox 兼容与快速冒烟，任务数上限 2000；
- 大规模/长稳压测仍推荐外部 `examples/rtmp_push_load`、`examples/flv_pull_load`（独立进程，避免与服务争抢 CPU）；
- pull 目前仅支持 HTTP-FLV；RTMP/RTSP/SRT 拉流压测请使用外部工具；
- push 为合成流，不经过真实 RTMP 网络栈。

测试：`tests/stress_api.rs`、`src/stress_api.rs` 单元测试。

## 3. 响应约定

- 未实现能力返回 HTTP **501**，JSON `{"code":501,"message":"<reason>"}`；
- 参数错误返回 400，未知 `stress` 动作返回 404；
- 不接受“静默成功”或空数据。

## 4. 相关文档

- [README.md](../README.md) 已知限制
- [PROTOCOL_MATRIX.md](PROTOCOL_MATRIX.md)
- [API_UNSUPPORTED_2026-12-13.md](API_UNSUPPORTED_2026-12-13.md)
