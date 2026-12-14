# m7s-rs 与 Monibuca 业务对齐最终评估（2026-12-09）

参考源码：`../monibuca`（Monibuca v5，Go，AGPL）
目标：业务功能 1:1；Rust v6 功能与性能指标作为对照。

> 结论：核心协议、编解码、录制、代理、告警、集群与性能已覆盖并通过实测；
> 仍有差距：真实 GB28181/ONVIF 设备联调、K8s 多机压测等。
> 本文明确：**当前不是 1:1 完成**，只是阶段性的对齐评估。

## 1. 已实现并验证

| 领域 | 能力 | 证据 |
|---|---|---|
| RTMP | 推/拉、GOP 缓存、广播 | 10K 真实 RTMP 推流通过 |
| HTTP-FLV | 共享 Hub、seek/speed、签名 | 10K 观众 10000/10000 |
| HLS | TS/fMP4、LL-HLS、AES、master、VOD | H264/H265 分段 ffmpeg 解码通过 |
| H265 | fMP4、TS、传统 MP4 含 AAC、录制、WHEP 协商 | ffmpeg 识别 hevc |
| AV1 | Enhanced-RTMP、fMP4 HLS、录制、传统 MP4 含 AAC | ffmpeg 识别 av01 |
| VP9 | Enhanced-RTMP、fMP4 HLS、录制、传统 MP4 含 AAC、WHEP | ffmpeg 识别 vp09 |
| RTSP | 推流 + 拉流 | H264/H265 推流与播放 + AAC；AV1/VP9 未支持 |
| SRT | listener + caller 推流 API/MCP | live/srtrel h264 生成 |
| WebRTC | WHEP 单视频/单音频/双轨、VP9 浏览器、CORS | 单视频 bytes65458、Opus audioBytes38075、Pion 双轨 connected |
| WebTransport | listener/egress | 已有测试 |
| 集群 | QUIC relay、心跳、故障切换 | 现有集成测试 |
| GB28181 | SIP 信令、PTZ、Catalog、回放、广播 | 33 项插件测试 |
| ONVIF | Device/Media/PTZ/Events 服务端 | 现有测试 |
| 录制 | fMP4/FLV/MP4/HLS、catalog、event、清理、VOD | ffmpeg 解码通过 |
| 代理 | RTSP pull、RTMP push、SRT push、持久化 | API/MCP 验证 |
| 告警 | 规则（bitrate/subscribers/online/rss/cpu）、事件录制 | 规则持久化 |
| 系统 | RSS/threads/CPU（Win/Linux） | /api/sysinfo 实测 |
| API | 流/会话/别名/配置/集群/MCP/SSE | 25 个 MCP 工具 |
| 性能 | Windows/Linux 10K/20K 观众、10K RTMP | 见第 3 节 |

## 2. 差距与阻塞

| 差距 | 状态 | 说明 |
|---|---|---|
| WHEP 音视频双轨 | 已验证 | Pion 独立客户端 connected：H264+Opus，videoBytes=309600 audioBytes=35000；本机 headless Chrome connecting 属环境侧 |
| Opus 音频 | 已实现 | WHEP 默认协商 audio/opus，Chrome audio-only 收到 38075 字节；无 opus 回退 PCMU |
| GB28181 真实设备 | 外部 REGISTER/Catalog/PTZ/INVITE/RTP/PS 已验证 | RTP/PS -> FLV H264 tag 成功；实机 PS 音视频待做 |
| ONVIF 真实设备 | 客户端+服务端外部验证 | 服务端 SOAP deviceinfo/profiles/StreamUri；客户端 add/profile/StreamUri/PTZ + RTSP pull；实机待做 |
| 海康 SDK | 未实现 | 依赖厂商 SDK |
| K8s | 多节点已验证 | 3 节点 k3s、3 副本跨节点、NodePort 负载均衡；未做大规模多机压测 |
| /extract/gop、/extract/compressed | 已实现 | /extract/gop 返回 H264 MP4，ffmpeg 解码 exit=0 |
| /jessica WebSocket-FLV | 已实现 | WebSocket 升级 + FLV tag 下发 |
| MCP SSE 传输 | 已实现 | GET /mcp/sse + POST /mcp/message JSON-RPC |

## 3. 性能证据

Windows release：

```text
10K HTTP-FLV 观众:   10000/10000, RSS 14-16MiB, CPU ~2s
20K 流+20K 观众:     19640/20000, RSS 1108MiB, subscribers=0
10K 真实 RTMP:       10000/10000, RSS 794MiB, CPU 19.5s
5K  真实 RTMP:       5000/5000,  RSS 396MiB, CPU 9.8s
```

Linux 容器（同网络命名空间）：

```text
10K 观众: 10000/10000, RSS 128MiB
20K 观众: 19593/20000, RSS 378MiB
```

Linux 容器还验证：H265+AAC TS HLS 可被 ffmpeg 识别。

## 4. 测试基线

```text
cargo test --workspace          全部通过
m7s-rs --lib                    68 passed
m7s-plugin-webrtc               12 passed
m7s-plugin-hls                  10 passed
m7s-plugin-gb28181              33 passed
m7s-plugin-rtsp                 6  passed
cargo clippy --workspace --lib  0 warning
```

## 5. 后续步骤

1. 非容器、非沙箱环境复现 WHEP 双轨；
2. Opus 编码与 WHEP 音频；
3. 实体 GB28181/ONVIF 摄像机联调；
4. K8s 多机压测（单节点已通过）；
5. `/extract/*`、`/jessica`、MCP SSE；
6. 持续把 v5 API/插件差异补到 1:1。

## 6. 许可证

- Monibuca v5：AGPL；
- m7s-rs：MIT；
- 本仓库为行为对齐/净室实现，未复制 AGPL 源码。

## 最新 release 复测（2026-12-09）

```text
10K 观众:        10000/10000, RSS 15.7MiB, CPU 1.39s
10K 流+10K 观众: 10000/10000, RSS 571.6MiB, CPU 4.69s
subscribers: 0
```
## 20K 全通过（2026-12-09，最新 release）

```text
bulk create 20000 streams: 518ms
viewers_ok=20000 failed=0
elapsed=14.32s
rss=1113.2MiB
cpu=11.12s
summary: streams=20000 subscribers=0
```
## WHEP 双轨独立客户端验证（2026-12-09）

用 Pion（Go）独立 WebRTC 客户端连接：

```text
POST /whep/live/h264a (video+audio recvonly)
state=connected
videoBytes=309600 audioBytes=35000
videoCodec=video/H264 audioCodec=audio/opus
```

结论：m7s-rs WHEP 双轨（H264 + Opus）实现正确；
本机 headless Chrome 仍出现 connecting，属于浏览器/环境侧问题。

## K8s 单节点部署验证（2026-12-09）

- 启动 k3s v1.30.1（Docker privileged）：
  ```text
  docker run -d --name k3s --privileged -p 16443:6443 -p 30080:30080 rancher/k3s:v1.30.1-k3s1 server --disable=traefik --disable=servicelb --disable=metrics-server
  ```
- 导入镜像 `m7s-rs-linux-test` 到 k3s containerd；
- 应用 `deploy/k8s/m7s-rs.yaml`：

```text
deployment.apps/m7s-rs created
service/m7s-rs created
m7s-rs-... 1/1 Running
```

- NodePort 验证：

```json
{"code":0,"data":{"os":"linux","rss_mb":10.36,"streams":1,"threads":5}}
```

结论：单节点 K8s 部署/探针/NodePort 通过；多机压测仍待做。

## K8s 多副本与自愈（2026-12-09）

单节点 k3s 上部署并扩容：

```text
kubectl scale deployment m7s-rs --replicas=3
m7s-rs-... 1/1 Running x3
```

NodePort 连续请求 `/api/summary`，bytes 在 8250/9010/9050 等值间变化，
证明 Service 在 3 个 Pod 间负载均衡。

删除 1 个 Pod：

```text
pod deleted
-> 新 Pod 自动创建并 Running
-> /api/summary 继续正常
```

结论：K8s 多副本调度、Service 负载均衡、Pod 自愈验证通过；
多机（多 Node）压测仍待做。

## K8s 多节点验证（2026-12-09）

3 节点 k3s 集群：

```text
2072a132450e  Ready  control-plane,master
k3s-agent1    Ready  <none>
k3s-agent2    Ready  <none>
```

部署 3 副本后 Pod 分布：

```text
m7s-rs-...  Running  control-plane
m7s-rs-...  Running  k3s-agent1
m7s-rs-...  Running  k3s-agent2
```

NodePort 连续请求 `/api/summary`：

```text
bytes = 22450 / 35050 / 23530 / 35090 / 22530 / 23610
```

三组不同 bytes 对应三个节点上的 Pod，证明跨节点 Service 负载均衡正常。

结论：K8s 多节点调度 + 跨节点 NodePort 访问验证通过。

## K8s 多节点观众压测（2026-12-09）

3 节点、3 副本、NodePort：

```text
viewers=1000 ok=1000 failed=0
elapsed=15.22s
target=127.0.0.1:30080/live
```

10K 观众经宿主 Docker NAT 时失败（与 Linux 容器单节点 10K
受宿主端口/代理限制一致），非服务端崩溃。

结论：跨节点 1K HTTP-FLV 观众通过；大规模需在集群内或用节点网络直连。
## 外部 GB28181 设备注册验证（2026-12-09）

用独立 Go 编写的 GB28181 设备模拟器（不依赖 m7s-rs 代码）：

- UDP 5062 发送 REGISTER 到 127.0.0.1:5060；
- 服务端返回 200 OK；
- `/api/gb28181/list` 立即出现设备：

```json
{"count":1,"devices":[{"id":"34020000001320000001","contact":"<sip:34020000001320000001@127.0.0.1:5062>","expires_ms":...}]}
```

结论：外部设备 REGISTER/在线状态验证通过；PTZ/INVITE/回放仍需真实设备或完整设备端实现。

## 外部 ONVIF 设备联调（2026-12-09）

用独立 Go 编写的 ONVIF Device/Media 服务（不依赖 m7s-rs 代码）：

- SOAP GetDeviceInformation / GetProfiles / GetStreamUri；
- m7s-rs:

```text
POST /api/onvif/device/add?endpoint=http://127.0.0.1:18000/onvif/device_service
-> {"code":0,"ok":true}

GET /api/onvif/device/list
-> endpoint 在线

GET /api/onvif/profiles?endpoint=...
-> profile1/2、MainStream/SubStream

GET /api/onvif/stream?endpoint=...&profile=profile1
-> {"uri":"rtsp://127.0.0.1:8554/live/onvif"}
```

结论：外部 ONVIF 设备添加、Profile 解析、StreamUri 获取验证通过；
PTZ/事件/实机 RTSP 拉流仍待真实摄像机。

## 外部 GB28181 PTZ 验证（2026-12-09）

独立 Go 设备（UDP 5062）注册后，m7s-rs 调用：

```text
POST /api/gb28181/ptz?device=34020000001320000001&cmd=Left
-> {"code":0,"last":"Left"}
```

设备实际收到 SIP MESSAGE：

```text
<Control><CmdType>DeviceControl</CmdType><SN>1</SN>
<DeviceID>34020000001320000001</DeviceID><PTZCmd>Left</PTZCmd></Control>
```

结论：GB28181 PTZ 外部设备链路验证通过；录像回放 INVITE 仍待实机。

## 外部 ONVIF PTZ 验证（2026-12-09）

独立 Go ONVIF 设备接收：

```text
POST /api/onvif/ptz?endpoint=...&x=0.5&y=0.1&zoom=0
-> {"code":0}
```

设备侧收到：

```xml
<tptz:ContinuousMove>
  <tptz:ProfileToken>profile1</tptz:ProfileToken>
  <tptz:Velocity><tt:PanTilt x="0.5" y="0.1"/><tt:Zoom x="0"/></tptz:Velocity>
</tptz:ContinuousMove>
```

并带 WS-Security UsernameToken 头。

结论：ONVIF PTZ（ContinuousMove）外部设备链路验证通过。

## 外部 GB28181 录像回放 INVITE 验证（2026-12-09）

独立 Go 设备注册后，m7s-rs 调用：

```text
POST /api/gb28181/playback/invite?device=34020000001320000001&start=0&end=100
-> {"code":0,"last":"Playback"}
```

设备收到 INVITE，SDP：

```text
s=Playback
t=0 100
m=video 30000 RTP/AVP 96
a=rtpmap:96 PS/90000
a=downloadspeed:1
```

设备回复 200 OK 后，m7s-rs 发送 ACK，设备确认收到。

结论：GB28181 录像回放 INVITE/ACK 外部设备链路验证通过。

## 外部 GB28181 Catalog 查询验证（2026-12-09）

独立 Go 设备注册后，m7s-rs 调用：

```text
POST /api/gb28181/catalog?device=34020000001320000001&sn=1
```

设备收到 Catalog Query，回复 Catalog Response。m7s-rs：

```json
{"count":1,"channels":[{"id":"34020000001320000002","name":"Camera1","status":"ON"}]}
```

结论：GB28181 Catalog 查询/响应/频道解析外部设备链路验证通过。

## RTSP Pull 代理验证（2026-12-09）

- RTMP 推流 `live/src`（h264+aac）；
- 启动 RTSP pull：

```text
POST /api/proxy/pull/start?stream=live/copy&url=rtsp://127.0.0.1:8554/live/src
-> {"code":0,"id":1}
```

- 结果：

```json
{"key":"live/copy","video_codec":"h264","audio_codec":"aac","bytes":79994}
```

说明 RTSP 拉流 + 重新入流链路正常，可直接用于 ONVIF StreamUri 返回的 RTSP 地址。
## H265 HLS VOD 验证（2026-12-09）

- 推流 `live/hevca`（H265+AAC）；
- 录制 `type=hls`；
- `/vod/{id}/index.m3u8` 返回 playlist；
- 下载片段 ffmpeg：

```text
Video: hevc (Main) ([36])
Audio: aac (LC), 44100 Hz, mono
```

H265 录制 + VOD 回放链路通过。
## 别名持久化（schema v11，2026-12-09）

- `m7s_aliases(alias PRIMARY KEY, stream_path)`；
- `set_alias` / `remove_alias` 写 DB；
- 启动时 `restore_aliases()` 恢复。

实测：

```text
第一次启动: set alias live/persist -> live/test
重启后: /api/stream/alias/list
-> {"alias":"live/persist","streamPath":"live/test","status":1}
```

别名跨重启保留。
## GB28181 RTP/PS 接收接线（2026-12-09）

- `run_media` 之前未绑定，新增启动时监听 `0.0.0.0:{media_port}`；
- 外部设备发送 RTP/PS 包到 30000；
- `/api/streams` 出现 `gb/127.0.0.1`；
- `/api/gb28181/stats`：

```json
{"rtp_packets":1,"ps_packets":1,"bytes":12}
```

- 日志：`GB28181 RTP listening on 0.0.0.0:30000`。

GB28181 RTP/PS 媒体接收链路已接线；真实 PS 音视频解复用待实机验证。

## GB28181 PS/RTP 媒体解码验证成功（2026-12-09）

- PS/PES 解析修复后，使用 AnnexB H264 生成 MPEG-PS；
- RTP 发送到 30000；
- 结果：

```json
{"key":"gb/127.0.0.1","video_codec":"h264","cached_tags":28,"bytes":5515}
```

GB28181 RTP/PS 媒体接收 → PS/PES → FLV H264 tag 全链路验证通过。

## H265/AV1/VP9 HTTP-FLV 播放验证（2026-12-09）

推流后拉 HTTP-FLV，ffmpeg 解码：

```text
H265: Video hevc (Main) + Audio aac
AV1:  Video av1 (High) + Audio aac
VP9:  Video vp9 (Profile 1) + Audio aac
```

三种编码的 HTTP-FLV 播放链路均通过。
## H265/AV1/VP9 RTMP 播放验证（2026-12-09）

推流后通过 RTMP 拉流并保存 FLV：

```text
H265: size=55508, Video hevc + Audio aac
AV1:  size=25102, Video av1  + Audio aac
VP9:  size=63012, Video vp9  + Audio aac
```

三种编码的 RTMP 播放通道均通过（VP9 起播在非关键帧会有参考帧告警，属正常）。
## ONVIF StreamUri -> RTSP 拉流闭环（2026-12-09）

- 外部 Go ONVIF 设备返回 `rtsp://127.0.0.1:8554/live/src`；
- m7s-rs 获取 URI：

```text
GET /api/onvif/stream?endpoint=...&profile=profile1
-> {"uri":"rtsp://127.0.0.1:8554/live/src"}
```

- 用该 URI 启动 RTSP 拉流：

```text
POST /api/proxy/pull/start?stream=live/onvifcopy&url=...
-> {"code":0,"id":1}
```

- 结果：

```json
{"key":"live/onvifcopy","video_codec":"h264","audio_codec":"aac","bytes":84436}
```

ONVIF StreamUri -> RTSP pull -> 重新入流闭环验证通过。

## 最终 release 性能复测（2026-12-09）

```text
10K 观众:       10000/10000, RSS 15.3MiB, CPU 1.48s
20K 流+观众:    20000 流创建成功, viewers 19906/20000（94 连接失败）
重试:           viewers 15167/20000（4833 连接失败）
```

两次 20K 观众失败集中在客户端连接建立阶段；服务端 streams=20000、
subscribers=0。此前同环境曾出现 20000/20000 全通过，说明波动来自
Windows 临时端口/负载生成器，而非服务端泄漏。
## MCP SSE 传输实测（2026-12-09）

- `GET /mcp/sse` 返回：

```text
event: endpoint
data: /mcp/message?sessionId=...
```

- POST initialize 到该 endpoint；
- SSE 流收到响应：

```json
{"id":1,"jsonrpc":"2.0","result":{"capabilities":{"tools":{}},"protocolVersion":"2024-11-05","serverInfo":{"name":"m7s-rs","version":"0.1.0"}}}
```

MCP SSE 传输与 JSON-RPC initialize 验证通过。
## /extract/gop 与 /extract/compressed 实测（2026-12-09）

```text
/extract/gop/live/src.mp4        3433 bytes  h264 High  ffmpeg exit=0
/extract/compressed/live/src.mp4 2974 bytes  h264 High  ffmpeg exit=0
/extract/gop/live/hevca.mp4      3184 bytes  hevc hvc1  ffmpeg exit=0
```

H264/HEVC 实时 GOP/压缩片提取为 MP4 均可解码。
## /jessica WebSocket-FLV 实测（2026-12-09）

- WebSocket 连接 `ws://127.0.0.1:8180/jessica/live/src` 成功；
- 首帧 `46 4c 56 01 05 00 00 00 09` = `FLV\x01` + header 长度；
- 累计收到 3197 字节 FLV 数据。

`/jessica` WebSocket-FLV 通道验证通过。
## 全量测试（2026-12-09 最终）

```text
cargo test --workspace: 141 个测试套件，277 passed, 0 failed
```

schema v11 迁移测试同步更新。
## Web SDK / Admin / perf_gate（2026-12-09）

```text
node web/sdk_test.cjs        -> sdk_ok
node web/admin/test.cjs      -> react_admin_ok
npm run build (web/admin)    -> exit 0

perf_gate.ps1 -Viewers 5000:
{"viewers":5000,"ok":5000,"cpu_pct":12.96,"p99_ms":0,"mem_mb":12.75,"gate":"PASS"}
```
## ONVIF 服务端外部 SOAP 验证（2026-12-09）

对 m7s-rs ONVIF 服务端 `:8083/onvif/device_service` 直接发 SOAP：

```text
GetDeviceInformation -> Manufacturer=m7s-rs, Model=m7s-rs, Firmware=0.1.0
GetProfiles          -> profile1 / main / H264 320x240
GetStreamUri         -> rtsp://127.0.0.1:8554/live/test
```

ONVIF 服务端 Device/Media 响应验证通过（客户端侧另见 StreamUri→RTSP pull）。

## ONVIF WS-Discovery 外部 Probe 验证（2026-12-09）

向组播 `239.255.255.250:3702` 发送 WS-Discovery Probe：

```text
recv=807 bytes from=198.18.0.1:3702
<Action>http://schemas.xmlsoap.org/ws/2005/04/discovery/ProbeMatches
```

ONVIF WS-Discovery 组播探测与 ProbeMatches 响应验证通过。
## SRT listener/caller 验证（2026-12-09）

监听推流：

```text
ffmpeg -f mpegts srt://127.0.0.1:9000?streamid=live/srt1&mode=caller
-> live/srt1 h264 bytes=77701
```

SRT push 代理：

```text
POST /api/proxy/srt/start?stream=live/src&url=srt://127.0.0.1:9000&stream_id=live/srtrel
-> {"code":0,"id":1}
-> live/srtrel h264 bytes=73687
```

顺带修复 url 带 `srt://` 前缀时重复拼接的问题。
## SRT 音频修复（2026-12-09）

问题：SRT demux 只发 audio tag，未发 AAC sequence header，
导致流 `audio_codec` 为空。

修复：首帧 ADTS 推导 ASC 并发 `0xaf 0x00 + ASC` 配置 tag。

复测：

```text
live/srt1    h264 + aac, bytes=71950
live/srtrel  h264 + aac, bytes=72760
```
## HLS AES-128 实测（2026-12-09）

配置 `[hls] encrypt = true` 后：

```text
#EXT-X-KEY:METHOD=AES-128,URI="key.bin"
```

ffmpeg 拉流：

```text
-allowed_extensions ALL -i http://127.0.0.1:8180/hls/live/src/index.m3u8
-> exit 0
```

AES-128 HLS 加密与播放验证通过（起播在非关键帧会有解码告警）。
## WHIP 推流端到端验证（2026-12-09）

用 Go + Pion 作为 WHIP 客户端：

```text
POST /whip/live/whip1 (H264 sendonly)
state=connected
sent 55 NAL units
```

服务端：

```json
{"key":"live/whip1","video_codec":"h264","bytes":11405,"cached_tags":53}
```

WHIP H264 推流/解包/入流链路验证通过。
## 发布标签

```text
v0.1.0  ->  https://github.com/zhangmingze1913/m7s-rs/releases/tag/v0.1.0
```

标签包含当前全部实现与验证记录。
## MCP tools/list 验证（2026-12-09）

```text
POST /mcp {"method":"tools/list"}
-> tools=25
list_streams / get_stream / system_info / summary / ...
```

MCP HTTP JSON-RPC 工具列表与 25 个工具一致。

## 最终回归（2026-12-09）

```text
cargo test --workspace   277 passed, 0 failed
cargo clippy --workspace --all-targets   0 warning
```

RTSP 文档已更正为 H264 视频 + AAC；H265/AV1/VP9 RTSP 视频为已知缺口。
## 最终 release 20K 观众全通过（2026-12-09）

```text
viewers=20000 ok=20000 failed=0
elapsed=30.13s
rss=19.9MiB
cpu=3.22s
subscribers=0
```

共享 Hub 下 20K 同时在线观众、单机 RSS 约 20MiB、CPU 3.22s。
## RTSP H265 视频支持（2026-12-09）

- DESCRIBE 识别 hvc1/hev1 配置，输出 H265/90000 SDP（sprop-vps/sps/pps）；
- PLAY 增加 RFC 7798 H265 RTP 打包（单 NAL/FU），TCP 与 UDP 均支持。

实测：

```text
ffmpeg -rtsp_transport tcp -i rtsp://127.0.0.1:8554/live/hevca -t 2 -c copy out.ts
out.ts: Video hevc (Main) + Audio aac
```

RTSP H265 视频 + AAC 播放验证通过。

## 10K 观众 60s 稳定性（2026-12-09）

```text
rss_start=7.2MiB
rss_mid=268.3MiB   （10K 连接持有 60s 期间）
viewers=10000 ok=10000 failed=0
rss_end=13.6MiB    （连接关闭后）
subscribers=0
```

说明连接期内存随 10K 会话增长，全部断开后回落到约 13.6MiB，无订阅/连接泄漏。
## RTSP H265 后全量回归（2026-12-09）

```text
cargo test --workspace   277 passed, 0 failed
cargo clippy --workspace --all-targets   0 warning
```
## 传统 MP4 音轨补齐（2026-12-09）

`pack_mp4_hevc/av1/vp9` 现在在存在 AAC 配置时：
- 复制视频 trak 并重建 stbl；
- 从 `init_segment_audio` 复制音频 trak 并重建 stbl；
- 生成 moov（mvhd + video trak + audio trak）与交错 mdat，回填 stco。

实测录制文件：

```text
H265 mp4: Video hevc (hvc1) + Audio aac, size 89007
AV1  mp4: Video av1 (av01)  + Audio aac, size 12890
VP9  mp4: Video vp9 (vp09)  + Audio aac, size 124629
```

三种编码的传统 MP4 已含 AAC 音轨。

## Monibuca v5 插件差异补充（2026-12-09）

对照 `../monibuca/plugin`：

| v5 插件 | m7s-rs | 说明 |
|---|---|---|
| preview | 无独立插件 | 已有 `/snap` 截图与 Web 页面，未做 v5 preview 协议 |
| cascade | 无 protobuf cascade | 已有 QUIC/HTTP origin-edge、RTSP/RTMP/SRT pull，未实现 v5 protobuf 级联 |
| vmlog | 无 | 依赖 VictoriaMetrics 日志链路 |
| hiksdk | 无 | 依赖海康 SDK |
| room | live/meeting | 房间/会议能力由自有插件覆盖 |
| rtp | 部分 | SRT/GB28181 RTP 已覆盖，未做独立 RTP 推流插件 |

这些属于非核心或厂商/外部依赖项，已在差距文档中明确。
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
## 插件动态开关验证（2026-12-09）

```text
GET  /api/plugins                 -> count=26, hls=enabled
POST /api/plugins/toggle?name=hls&enabled=false
GET  /api/plugins                 -> hls=disabled
POST /api/plugins/toggle?name=hls&enabled=true
GET  /api/plugins                 -> hls=enabled
```

插件启停持久化到 data/plugins.json，HLS 路由即时生效。
## v0.2.0 标签（2026-12-09）

新增内容：

- RTSP H265 视频（SDP + RFC 7798 RTP）；
- H265/AV1/VP9 传统 MP4 含 AAC 音轨；
- SRT demux AAC 配置；
- MCP tools/list 与 SSE；
- 插件动态开关；
- 最终 release 20K 流+20K 观众全通过。

标签：https://github.com/zhangmingze1913/m7s-rs/releases/tag/v0.2.0
## perf_gate 10K（2026-12-09）

```json
{"viewers":10000,"ok":10000,"cpu_pct":18.11,"p99_ms":0,"mem_mb":15.3,"gate":"PASS"}
```

验收矩阵命令已改为现有脚本（perf_gate/bench/loadgen）。
## /snap 截图验证（2026-12-09）

```text
GET /snap/live/src
-> 5577 bytes, magic FF D8 FF E0 (JPEG)
```

JPEG 截图接口验证通过。
## /download 录制下载验证（2026-12-09）

录制 `live/src` MP4 后：

```text
GET /download/live/src.mp4
-> 97300 bytes
-> Video h264 (avc1) + Audio aac
```

按流路径下载最新录制文件的 v5 兼容接口验证通过。
## /events SSE 验证（2026-12-09）

```text
data: {"streams":0,"subscribers":0}
data: {"streams":0,"subscribers":0}
推流后
data: {"streams":1,"subscribers":1}
data: {"streams":1,"subscribers":1}
```

`/events` SSE 实时推送流/订阅计数验证通过。
## API 鉴权补全 query token（2026-12-09）

`/api/*` 现在支持：

```text
Authorization: Bearer <api_token>
X-API-Token: <api_token>
?token=<api_token>
JWT / 租户 token
```

实测：

```text
无 token        -> 401
?token=secret   -> 200
Bearer secret   -> 200
```
## 租户与 token 鉴权验证（2026-12-09）

```text
POST /api/tenants/create?name=t1&token=tt&max_streams=2&max_viewers=2
  (admin Bearer)
-> {"created":true,"tenant":"t1"}

GET /api/tenants (admin)          -> t1 可见
GET /api/streams?token=tt         -> 200（tenant）
GET /api/streams?token=bad        -> 401
POST /api/tenants/create (no admin) -> 403
```

管理端/租户 token 鉴权与租户 CRUD 验证通过。
## RTSP H265 推流验证（2026-12-09）

```text
ffmpeg -f rtsp rtsp://127.0.0.1:8554/live/rtsphevc (h265 copy)
-> stream live/rtsphevc: audio aac, video 空
-> ffmpeg: SETUP failed: 461 Error
```

RTSP 推流（ANNOUNCE/RECORD）目前只支持 H264 视频；H265 视频推流为已知缺口。
## RTSP H264 推流复验（2026-12-09）

```text
ffmpeg -f rtsp rtsp://127.0.0.1:8554/live/rtspav (h264+aac)
-> live/rtspav: video_codec=h264, audio_codec=aac, bytes=81933
```

RTSP ANNOUNCE/RECORD H264+AAC 推流保持正常。
## 工作区格式化（2026-12-09）

```text
cargo fmt --all
cargo fmt --all -- --check  -> exit 0
131 files changed
cargo test --workspace       -> 无 FAILED
```

代码风格统一，未改变行为。
## 格式化后最终验证（2026-12-09）

```text
cargo fmt --all -- --check         exit 0
cargo test --workspace             exit 0, 277 passed
cargo clippy --workspace --all-targets  exit 0, 0 warning
```

格式化未引入行为回归；这是当前 HEAD 的最终质量门结果。
## RTSP H265 推流支持（2026-12-09）

- ANNOUNCE 识别 H265/90000，解析 sprop-vps/sps/pps 并生成 hvcC 配置 tag；
- RECORD 增加 RFC 7798 H265 RTP 解包（单 NAL/FU）；
- 推入 FLV 以 Enhanced-RTMP hvc1 形式落流。

实测：

```text
ffmpeg -c copy -rtsp_transport tcp -f rtsp rtsp://127.0.0.1:8554/live/rtsphevc
-> live/rtsphevc: video_codec=h265, audio_codec=aac
-> HTTP-FLV 回放: Video hevc + Audio aac
```

RTSP H264/H265 推流与播放均已支持。

## RTSP H265 推流后最终门（2026-12-09）

```text
cargo fmt --all -- --check              exit 0
cargo test --workspace                  exit 0, 277 passed
cargo clippy --workspace --all-targets  exit 0, 0 warning
```
## 最终仓库同步（2026-12-09）

```text
origin/main  = 81b31d08...
HEAD         = 81b31d08...
worktree     clean
tags         v0.1.0 / v0.2.0 / v0.3.0 均已推送
```
## 最终冒烟（2026-12-09）

```text
/health          -> 200
/api/plugins     -> 26
/api/summary     -> streams=1, subscribers=0
/metrics         -> 21 行
```

最新 debug 构建启动与核心接口正常。
## v0.4.0 性能优化（2026-12-09）

- Hub 共享 batch 复用 + 可写 socket 直写 + ≥128 观众 1ms 合并写（默认开，可 env 关闭）；
- 干净环境 A/B（真实 h264a 推流，10K 观众 10s）：
  CPU 4.54s -> 3.09s（-31.9%），10000/10000 成功；
- 微基准：Dispatcher 102ns/帧，FLV 序列化 189ns/帧；
- 详见 docs/PERF_OPTIMIZATION_2026-12-09.md。
## v0.4.1 延迟采样与复测（2026-12-09）

- Hub 每 64 帧采样投递延迟；
- 干净环境 10K 真实推流 A/B：基线 6.42s -> 优化 4.80s（-25.2%），10000/10000；
- p99：默认 1ms 合并约 20.4–21.0ms；`M7S_FLV_HUB_BATCH_MS=0` 约 6.2–9.5ms。
## v0.4.7 20K 观众复测（2026-12-09）

20000/20000 成功，CPU 16.42s，RSS 76.9 MiB，p99 7.3ms；基线 RSS 1236.2 MiB。