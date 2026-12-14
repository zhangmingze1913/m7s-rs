# m7s-rs ↔ Monibuca v5/v6 业务对齐状态（2026-12-09）

参考源码：`../monibuca`（Go v5，commit `3c33109e`）
目标：业务功能 1:1；v6 Rust 性能指标作为对照。

状态：

- `[x]` 已实现并验证
- `[~]` 部分实现
- `[ ]` 未实现

## 1. 协议与播放

| 能力 | Monibuca v5 | m7s-rs | 状态 |
|---|---|---|---|
| RTMP 推流 | `plugin/rtmp` | `crates/m7s-plugin-rtmp` | `[x]` |
| HTTP-FLV | `/flv/{app}/{name}.flv` | `src/http_flv.rs` + Hub | `[x]` |
| HLS | `plugin/hls` | `crates/m7s-plugin-hls` | `[x]` |
| LL-HLS / fMP4 | `plugin/hls` | `/fmp4/`、`_HLS_msn` | `[x]` |
| RTSP | `plugin/rtsp` | `crates/m7s-plugin-rtsp` | `[x]` |
| SRT | `plugin/srt` | `crates/m7s-plugin-srt` | `[x]` |
| WebRTC WHIP/WHEP | `plugin/webrtc` | `crates/m7s-plugin-webrtc` | `[x]` |
| WebTransport | `plugin/webtransport` | `crates/m7s-plugin-webtransport` | `[x]` |
| Annex-B 输出 | `/api/stream/annexb` | `serve_annexb` | `[x]` |
| 多编码 | H264/H265/AV1/VP9/VP8 | H264；H265/AV1/VP9 fMP4+TS HLS/录制/传统 MP4；VP8/Opus 缺失 | `[~]` |

## 2. 流控制与 API

| 能力 | v5 路由 | m7s-rs | 状态 |
|---|---|---|---|
| 流列表 | `GET /api/stream/list` | `[x]` 分页 | `[x]` |
| 流信息 | `GET /api/stream/info/{path}` | `[x]` | `[x]` |
| pause/resume | `POST /api/stream/pause|resume` | `[x]` | `[x]` |
| stop publish | `POST /api/stream/stop` | `[x]` | `[x]` |
| subscribers | `GET /api/subscribers` | `[x]` | `[x]` |
| alias | `/api/stream/alias` | `[x]` 含播放解析 | `[x]` |
| speed/seek | `/api/stream/speed|seek` | HTTP-FLV `?start=`/`?seek=`；`?speed=` 0.05–8 | `[x]` |
| subscriber stop/change | `StopSubscribe/ChangeSubscribe` | stop/sessions 已实现；change 缺失 | `[~]` |
| sysinfo/summary | `/api/sysinfo`、`/api/summary` | `[x]` | `[x]` |
| 配置 JSON/YAML | `/api/config/*` | `[x]` 读写/脱敏 | `[x]` |
| cluster | QUIC/HTTP origin-edge | `[x]` 配置热重载 | `[x]` |
| MCP | `plugin/mcp` | `POST /mcp` 读写工具 | `[x]` |

## 3. 录制与回放

| 能力 | v5 | m7s-rs | 状态 |
|---|---|---|---|
| fMP4 录制 | `plugin/mp4` | 原生 fMP4 | `[x]` |
| FLV 录制 | `plugin/flv` | 原生 FLV | `[x]` |
| 普通 MP4 | `plugin/mp4` | 原生 moov/mdat H264+AAC | `[x]` |
| HLS 录制 | `plugin/hls` | 同步/增量 + VOD | `[x]` |
| catalog | DB `RecordStream` | SQLite `m7s_records` | `[x]` |
| start/stop | RecordJob | 统一 id + stop | `[x]` |
| 分片 | fragment/append/event | segment/append | `[~]` |
| event 模式 | 有 | pre/post API | `[x]` |
| 清理 | RecordFileExpireDays | `/api/record/cleanup` | `[x]` |
| 下载/删除 | catalog API | id/path | `[x]` |
| VOD 回放 | HLS VOD | `/vod/{id}/...` | `[x]` |

## 4. 拉/推流代理

| 能力 | v5 | m7s-rs | 状态 |
|---|---|---|---|
| RTSP pull | PullProxy | `[x]` | `[x]` |
| 持久化/恢复 | DB | `[x]` | `[x]` |
| idle stop | 有 | `[x]` | `[x]` |
| 码率/RTT | 有 | `[x]` | `[x]` |
| 录制联动 | 有 | `[x]` | `[x]` |
| RTMP push | PushProxy | `[x]` | `[x]` |
| push 重连/持久化 | 有 | `[x]` | `[x]` |
| push key | 有 | `[x]` | `[x]` |

## 5. 设备与告警

| 能力 | v5 | m7s-rs | 状态 |
|---|---|---|---|
| GB28181 REGISTER | `plugin/gb28181` | `[x]` | `[x]` |
| PTZ/INVITE/ACK/BYE | 有 | `[x]` + Digest | `[x]` |
| Catalog | 有 | 查询/响应/通道 | `[x]` |
| 录像检索 | RecordInfo | `[x]` | `[x]` |
| 语音广播 | Talk | `[x]` PCMA RTP | `[x]` |
| 录像回放 INVITE | 有 | `[x]` | `[x]` |
| ONVIF 设备/通道/PTZ | `plugin/onvif` | `[x]` | `[x]` |
| ONVIF 发现/持久化 | 有 | `[x]` | `[x]` |
| 海康 SDK | `plugin/hiksdk` | 缺失 | `[ ]` |
| alarm/arming | `AlarmInfo` | `[x]` SQLite | `[x]` |
| webhook | 15 hooks | 签名/重试 | `[~]` |
| 告警规则 | 有 | bitrate/subscribers/online/rss_mb/cpu_percent + SQLite | `[x]` |

## 6. 鉴权

| 能力 | v5 | m7s-rs | 状态 |
|---|---|---|---|
| API token/JWT | 有 | `[x]` | `[x]` |
| RTMP publish key | 有 | `[x]` | `[x]` |
| HTTP-FLV 签名 | 有 | md5 key+path+expire | `[x]` |
| HLS 签名 | 有 | playlist 自动加 query | `[x]` |
| RTMP 签名 | 有 | md5 校验 | `[x]` |
| 租户隔离 | 有 | token 鉴权 + viewer/max_streams 配额 + SQLite | `[x]` |

## 7. 性能

已验证（release，Windows 4C/10GB，低码率）：

```text
10K 观众:         10000/10000, RSS 15.3MiB, CPU 1.48s
10K 流+10K 观众:  10000/10000, RSS 571.6MiB, CPU 4.69s
20K 流+20K 观众:  20000/20000, RSS 1113MiB, CPU 11.12s（全通过一次；后续受客户端端口波动）
```

v6 厂商声明（未独立复现）：

```text
~100ns frame write
10K+ streams
25+ plugins
```

## 8. 测试

```text
cargo test -p m7s-rs --lib     68 passed
cargo test -p m7s-rs --tests   全部 test binary 通过
```

GB28181 专项：

```text
m7s-plugin-gb28181: 33 passed
```

## 9. 许可证

- Monibuca v5：AGPL。
- m7s-rs：MIT。
- 本仓库为行为对齐/净室实现，未复制 AGPL 源码；后续继续按此原则执行。

真实 RTMP 推流（release）：

```text
10K 路: published 10000/10000, RSS 794MiB, CPU 19.5s
5K 路:  published 5000/5000,  RSS 396MiB,  CPU 9.8s
```

## 最终 release 20K 观众全通过（2026-12-09）

```text
viewers=20000 ok=20000 failed=0
elapsed=30.13s
rss=19.9MiB
cpu=3.22s
subscribers=0
```

共享 Hub 下 20K 同时在线观众、单机 RSS 约 20MiB、CPU 3.22s。
## 10K 观众 60s 稳定性（2026-12-09）

```text
rss_start=7.2MiB
rss_mid=268.3MiB   （10K 连接持有 60s 期间）
viewers=10000 ok=10000 failed=0
rss_end=13.6MiB    （连接关闭后）
subscribers=0
```

说明连接期内存随 10K 会话增长，全部断开后回落到约 13.6MiB，无订阅/连接泄漏。
## 最终 release 20K 流+20K 观众全通过（2026-12-09）

```text
streams=20000 created_ms=623
viewers=20000 ok=20000 failed=0
elapsed=10.27s
rss=1113.8MiB
cpu=8.16s
subscribers=0
```

最终 release 下 20K 流与 20K 观众同时在线全通过。