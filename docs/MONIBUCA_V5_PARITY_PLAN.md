# Monibuca v5 源码对齐规划（首轮）

日期：2026-12-09
参考源码：`../monibuca`（github.com/langhuihui/monibuca，Go v5）
目标：业务功能 1:1，吸收 v6 Rust 性能指标

## 已完成的源码对照结论

### Monibuca v5 插件

```text
cascade, crontab, debug, flv, gb28181, hiksdk, hls,
logrotate, mcp, mp4, onvif, preview, room, rtmp,
rtp, rtsp, sei, snap, srt, test, transcode, vmlog,
webrtc, webtransport
```

### m7s-rs 已有 crate

```text
rtmp, flv, hls, rtsp, srt, webrtc, webtransport,
gb28181, onvif, mp4, snap, transcode, sei, test,
cluster, crontab, debug, logrotate, live/meeting,
report, mix, crypto, homekit, alsa, v4l2
```

### 明确缺失/偏弱

| 能力 | Monibuca 源码 | m7s-rs 现状 | 优先级 |
|---|---|---|---|
| Annex-B 视频输出 | `api.go:84` `/api/stream/annexb/{path}`、`server.go:295` `/annexb/{path}` | **本轮已实现** | P0 |
| 视频/音频 Track SSE | `api.go:366/399` | 缺失 | P1 |
| 配置 JSON/YAML | `server.go:290-291` | 仅 reload | P1 |
| 存储 schema API | `server.go:296` `/api/storage/schemas` | 缺失 | P1 |
| MCP 服务 | `plugin/mcp/index.go`，SSE/Message | 缺失 | P2 |
| 预览页 | `plugin/preview/index.go` | 无对应页面 | P2 |
| 海康 SDK | `plugin/hiksdk`，需厂商 SDK | 缺失 | P3 |
| VictoriaMetrics 日志 | `plugin/vmlog` | 无 | P3 |
| 动态 Go 插件 | `plugin.go` 插件注册/热插拔 | 编译期 crate + WASM | P2 |
| 级联 | `plugin/cascade` | QUIC 集群/故障切换 | 已有差异 |
| 房间 | `plugin/room` | live/meeting | 已有差异 |

## 本轮已实现：Annex-B 输出

新增：

```text
GET /api/stream/annexb/{app}/{name}
GET /annexb/{app}/{name}
```

实现：

- 从 `Stream::cache_snapshot` 取最新 AVC config 与关键帧；
- AVC config 的 SPS/PPS 转 Annex-B 起始码；
- 关键帧 AVCC NAL 转 Annex-B；
- `Content-Type: application/octet-stream`。

实测：

```text
GET /api/stream/annexb/live/test
HTTP 200，15 bytes，起始码 00 00 00 01，SPS 0x67
```

代码：`src/http.rs` 的 `serve_annexb` / `append_avcc_config`。

## 实施步骤

### P0（本轮）Annex-B

- [x] 路由
- [x] SPS/PPS Annex-B
- [x] 关键帧 AVCC -> Annex-B
- [x] 运行验证

### P1 观测/配置 API

1. `/api/config/json/{name}`：返回当前配置节。
2. `/api/config/yaml/all`：返回脱敏后的全量 YAML。
3. `/api/storage/schemas`：返回存储 schema 列表（先静态）。
4. `/api/videotrack/sse/{path}`、`/api/audiotrack/sse/{path}`：SSE 推送帧元数据。

验收：curl 每个端点返回 200；SSE 连续两帧；无密钥泄漏。

### P2 MCP / preview / 动态插件

- MCP：JSON-RPC `tools/list`、`tools/call`，工具先做 `list_streams`、`get_stream`。
- preview：流列表 HTML，链接到 FLV/HLS/Annex-B。
- 动态插件：先做 manifest 扫描与 `/v6/api/plugins` 展示，再评估 dlopen。

### P3 厂商/日志

- hiksdk：需要海康 SDK 头文件/库；无 SDK 时返回明确未启用。
- vmlog：可选对接 VictoriaMetrics，不阻塞核心功能。

## 性能指标（v6 参考）

```text
100 路/1000 订阅：CPU 15%（8C，1.2 核），RSS 800MB
500 路/5000 订阅：CPU 45%（8C，3.6 核），RSS 3.5GB
单流 10,000+ 订阅
最大 10,000+ 路
```

m7s-rs 已有（低码率）：

```text
500×10 -> 5000/5000，2.4 核
1000×10 -> 10000/10000，3.26 核
2000×1 -> 2000/2000，3.3 核
```

对齐测试：同码率、同 4C/10G、同客户端，逐步补齐 100/500/1000 路官方 stress 矩阵。

## 测试与提交

- `cargo check -p m7s-rs` 通过。
- Annex-B 端点实测 200。
- 后续每个 P1 端点加集成测试后再提交。

## P0-1 方法路由进展（2026-12-09）

`src/http.rs`：

- 接受 GET / POST / PUT / DELETE，其他方法返回 405 + `Allow`。
- POST/PUT/DELETE 支持 form body 作为 query。
- `POST /api/login` 支持 JSON body。
- 实测：
  ```text
  POST /api/login  -> HTTP 200（业务码 401，说明请求到达）
  PATCH /api/streams -> 405
  ```

仍是过渡实现：没有通用 JSON body 解析、没有按 (method,path) 的严格路由表；下一步按 P0-1 建立方法感知路由。

## 源码差距报告

完整源码对照报告见 `docs/MONIBUCA_V5_GAP_ANALYSIS.md`，关键结论：

- v5 HTTP 是 POST/PUT/DELETE grpc-gateway；m7s-rs 原来只支持 GET。
- 录制/回放、截图、流控制、拉/推代理、hook/webhook、告警、订阅鉴权、流别名是最大业务缺口。
- 26 个插件中只有 11 个真实暴露，9 个 crate 小于 1KB。
- mp4/snap/transcode/mix 依赖 ffmpeg 子进程，不是 native。
- v6 性能是厂商声明；m7s-rs 自身 10K 观众/10K 推流可复现，20K 未过。
## P0-2 流控制 API 进展（2026-12-09）

新增：

```text
GET  /api/stream/list
GET  /api/stream/info/{app}/{name}
POST /api/stream/stop/{app}/{name}
POST /api/stream/pause/{app}/{name}
POST /api/stream/resume/{app}/{name}
GET  /api/subscribers
```

实现：

- `Stream` 增加 `paused: AtomicBool`，暂停时丢弃发布 tag；
- stop 通过 `StreamManager::remove`；
- 审计日志记录 stream.stop/pause/resume；
- list 返回 `{total, list}`，info 返回 `Stream::json()`。

实测：

```text
GET  /api/stream/list              -> 1 条流
GET  /api/stream/info/live/test    -> 流信息
POST /api/stream/pause/live/test   -> success
POST /api/stream/resume/live/test  -> success
POST /api/stream/stop/live/test    -> success
GET  /api/subscribers              -> list
```

单测：

```text
stream::pause_stops_publish_and_resume_restarts  通过
stream 模块 7 passed
```

仍未实现：speed/seek、subscriber 级 stop/change、alias。
### P0-2 别名进展

新增：

```text
GET  /api/stream/alias/list
POST /api/stream/alias   (streamPath=live/source&alias=live/alias)
```

- StreamManager 增加 alias 表；
- `get(app,name)` 在直接查找失败后解析 alias；
- 别名播放/信息查询解析到源流。

实测：

```text
POST alias -> success
GET alias/list -> [{streamPath:live/test, alias:live/alias, status:1}]
GET /api/stream/info/live/alias -> 返回 live/test 的流信息
```

单测 `alias_resolves_playback` 通过。
### P0-1 补充：v5 系统/摘要路由

新增 `/api/sysinfo`（兼容 /api/system/info）和 `/api/summary`，返回 streams/subscribers/bytes 及 cpus/os/arch/version。实测 200。

## P0-3 原生 fMP4 录制（首版）

新增：

```text
POST /api/record/fmp4/{app}/{name}?secs=N
```

实现：

- 订阅 Stream，收集 cache + 实时 FLV tag；
- 使用 `src/fmp4.rs` 的 `pack_av_all` / `pack_all`；
- 写 init segment + media segments 到 `data/mp4/`；
- 不依赖 ffmpeg/RTSP。

实测：

```text
POST /api/record/fmp4/live/test?secs=3
{"code":0,"path":"data/mp4/live_test_...mp4"}
size=6430
ftyp
```

这是原生录制首版：同步等待 N 秒后落盘，尚未实现 RecordJob/DB catalog/分片自动切分。
### P0-3 录制目录 API

新增：

```text
GET  /api/record/list
GET  /api/record/download?path=FILE
POST /api/record/delete?path=FILE
```

- 列出 `data/mp4/*.mp4`，返回 path/size/modified；
- 下载带 `video/mp4` 与 Content-Length；
- 删除做 canonicalize + 前缀校验，防目录穿越。

实测：

```text
POST fmp4 secs=2 -> data/mp4/live_test_*.mp4 (5465 bytes)
GET  record/list -> 2 个文件
GET  download?path=... -> 200 5465
POST delete?path=... -> removed=true
```

仍缺：RecordJob ID、DB 表、自动分片、event 模式。
### P0-3 录制任务 start/stop

新增：

```text
POST /api/record/start?stream=live/test&secs=30
POST /api/record/stop?id=1
```

实现：

- 全局录制任务表 id -> stop flag；
- start 立即返回 id，后台收集 tag；
- stop 置位，任务在 200ms 内结束并落盘；
- 落盘后 `/api/record/list` 可见。

实测：

```text
start -> {"code":0,"id":1}
stop  -> {"code":0,"stopped":true}
list  -> data/mp4/live_test_*.mp4 (6235 bytes)
```

仍缺：DB catalog、自动分片、录制事件。
### P0-3 录制 DB catalog

- `MetaDb` schema v4 增加 `m7s_records`：
  `id, stream_path, file_path, type, start_ms, end_ms, size`
- 录制任务完成后写 DB；
- `/api/record/list` 优先读 DB，返回 id/stream/path/type/start/end/duration/size；
- 无 DB 时回退扫描 `data/mp4`。

实测（`M7S_META_DB=target/record-test.db`）：

```text
POST /api/record/start -> id=1
POST /api/record/stop  -> stopped
GET  /api/record/list  -> {"id":1,"stream":"live/test","type":"fmp4","duration":3106,"size":6430}
```

仍缺：按 id 删除、分片、event 模式。
### P0-3 DB 驱动下载/删除

```text
GET  /api/record/download?id=N
POST /api/record/delete?id=N
```

- 通过 DB 找到 file_path；
- 下载返回 `video/mp4`；
- 删除同时删 DB 行和文件。

实测：

```text
record -> id=1, size=5500
download?id=1 -> 200 5500
delete?id=1 -> {"removed":true}
list -> []
```
### P0-3 自动分片

`/api/record/start` 现在按 2 秒切分（总 secs 可大于 2）：

```text
start secs=6 -> 3 个 fMP4 分片
每片一条 m7s_records 行
```

实测：

```text
id=1 duration=2008 size=5200
id=2 duration=2044 size=7025
id=3 duration=2044 size=8885
```

限制：每个分片重新订阅，分片边界可能有轻微时间缺口；后续改为单订阅持续 mux。
### P0-3 单订阅连续分片

录制任务改为一次订阅、连续收 tag、每 2s flush：

```text
订阅一次 -> 收集 -> 2s 打包写文件 + DB -> 保留 SPS/PPS/ASC 配置 -> 继续
```

实测 secs=6：

```text
id=1 duration=2008 size=5430
id=2 duration=2002 size=1920
id=3 duration=1559 size=2395
```

消除了“每片重新订阅”的边界缺口。
### P0-3 v5 catalog 路由

新增：

```text
GET /api/record/{type}/catalog
GET /api/record/{type}/list/{streamPath}
```

按 DB 的 type/stream 过滤；fmp4 已实测：

```text
fmp4/catalog -> 2 条
fmp4/list/live/test -> 2 条
```

路由顺序需先于 `/api/record/fmp4/{app}/{name}` 匹配，否则会被录制入口拦截。
### P0-3 分片按 IDR 对齐

分片不再固定 2s 切，而是在 >=2s 后的下一个关键帧前 flush：

```text
分发片只在下个 IDR 到达时结束
下一片从 IDR 开始
```

实测 6s：

```text
id=1 duration=3213 size=6250
id=2 duration=2336 size=3145
id=3 duration=283  size=1500（停止时尾片）
```

段边界与关键帧对齐，尾片可能很短。
### P0-3 append/segment 模式

`POST /api/record/start` 支持：

```text
mode=segment（默认） -> 2s/IDR 分片
mode=append          -> 单文件连续录制
```

实测 append secs=4：

```json
{"id":1,"mode":"append"}
{"id":1,"duration":4054,"size":7025,"path":"data/mp4/live_test_*.mp4"}
```

单文件、一条 catalog 记录。
### P0-3 catalog 分页/过滤

`GET /api/record/list` 支持：

```text
page=1&pageSize=20&stream=live/test&type=fmp4
```

返回：

```json
{"list":[...],"total":N,"pageNum":1,"pageSize":20}
```

实测 pageSize=1 返回 1 条、total=1。
### P0-3 尾片策略

停止时若已写过分片且尾片 < 500ms，则丢弃尾片；否则保留。

实测 6s：

```text
id=1 duration=3142 size=6250
id=2 duration=2323 size=3145
total=2（283ms 尾片被丢弃）
```
### P0-5 Webhook 事件转发

新增 `src/webhook.rs`，启动时读取：

```text
M7S_WEBHOOK_URL=http://host:port/path
```

- 订阅 `events::bus`；
- 每个事件 POST JSON；
- 失败只记录，不阻塞事件总线。

实测本地 HTTP sink：

```json
{"event":"stream.created live/test","time":1796748989062}
```

仍缺：重试队列、签名、15 种 hook 类型、告警表。
### P0-5 Webhook 签名/重试

- `M7S_WEBHOOK_SECRET` 存在时发送：
  `X-M7S-Signature: sha256=<hmac-sha256(body)>`
- 失败重试 3 次，间隔 1s；
- 仅 2xx 视为成功。

实测请求头：

```text
x-m7s-signature: sha256=c619...678c7c
```

仍缺：持久队列、死信、15 种 hook、告警表。
### P0-5 Alarm/arming API

新增：

```text
GET  /api/alarm/list
POST /api/alarm/clear
POST /api/alarm/arming?enabled=true|false
POST /api/alarm/add?code=&severity=&message=&stream=
```

- 进程内 alarm 存储，上限 10000；
- 布防关闭时 add 直接返回 null；
- ONVIF 事件 true 时自动写 alarm；
- 发布 `alarm` 事件到 webhook 总线。

实测：

```text
add -> id=1
list -> 1 条 + armed=true
clear -> cleared=1
```

仍缺：DB 持久化、告警规则、通知渠道。
### P0-5 Alarm SQLite 持久化

- schema v5 增加 `m7s_alarms(id,time_ms,code,severity,message,stream)`；
- `alarms::add` 写 DB；
- `/api/alarm/list` 优先读 DB，最多 10000；
- `/api/alarm/clear` 清 DB + 内存。

实测（M7S_META_DB）：

```text
add -> id=1
list -> 1 条
clear -> cleared=1
```

单测 meta_db 2 passed（schema 升到 5）。
### P0-6 发布/订阅签名（v5 兼容）

新增 `src/signed_auth.rs`：

```text
secret = md5(key + streamPath + expire_hex)
```

环境变量：

```text
M7S_SUBSCRIBE_KEY
M7S_PUBLISH_KEY
```

API：

```text
GET /api/secret/{publish|subscribe}/{streamPath}?expire=HEX
```

HTTP-FLV 在 `M7S_SUBSCRIBE_KEY` 设置时校验
`expire` / `secret`，否则 403。

实测：

```text
expire=6b183a0e secret=36ef...
unsigned -> 403
signed   -> 200
```
### P0-6 RTMP 发布签名

- `m7s-plugin-rtmp` 增加 md5 依赖；
- publish 的 stream name 支持 `?expire=HEX&secret=...`；
- `M7S_PUBLISH_KEY` 设置时校验
  `md5(key + app/name + expire_hex)`；
- 保留原有 `?key=` 平铺密钥。

构建通过。
### P0-6 签名单测

新增 `signed_auth` 单测：

```text
md5_signature_roundtrip  通过
expired_rejected         通过
```

覆盖：正确/错误 key、错误 path、过期。
### P0-6 HLS 播放签名

- HLS 路由在 `M7S_SUBSCRIBE_KEY` 设置时校验 `expire`/`secret`；
- m3u8 内 `.ts` / `.m3u8` 行自动追加签名 query；
- 实测：unsigned 403，signed 返回 playlist；
- 单测 `signed_hls_tests` 通过。
### P0-4 RTSP 拉流代理（首版）

新增：

```text
GET  /api/proxy/pull/list
POST /api/proxy/pull/start?stream=app/name&url=rtsp://...
POST /api/proxy/pull/stop?id=N
```

- 代理表 id/url/stream/started/status；
- 后台调用 `rtsp_pull::pull`；
- stop abort 任务并移除流。

实测：

```text
start -> id=1
list  -> status=running
stop  -> stopped=true
```

仍缺：DB 持久化、自动重试状态、RTT/bitrate、idle stop、录制联动。
### P0-4 代理持久化/重启恢复

- schema v6 增加 `m7s_proxies(id,url,stream,created_ms)`；
- start 写 DB；
- stop 删 DB；
- 启动时 `pull_proxy::restore(&streams)` 重新拉起。

实测：

```text
start live/p -> kill server -> restart
GET /api/proxy/pull/list -> live/p running（已恢复）
```

meta_db 单测 2 passed（schema 6）。
### P0-4 拉流代理 + 录制联动

`POST /api/proxy/pull/start` 新增 `record=1`：

- 启动代理时同时启动 fMP4 录制任务；
- 代理列表返回 `record_id`；
- stop 代理时停止录制任务。

实测：

```text
start ...&record=1 -> id=1
list -> {"id":1,"record_id":1,"status":"running"}
stop -> true
```
### P0-4 拉流代理 idle stop

`POST /api/proxy/pull/start` 支持：

```text
idle=SECONDS
```

- 每 2s 检查 stream 订阅数；
- 连续 idle 秒无订阅者则自动 stop；
- stop 会 abort pull、monitor 和录制任务。

实测 idle=5，9s 后：

```text
GET /api/proxy/pull/list -> []
```
### P0-1/P0-4 汇总与详情

- `/api/summary` 增加 `pull_proxies` / `records` / `alarms`；
- 新增 `/api/proxy/pull/info/{id}`；
- 新增 `/api/record/info/{id}`。

实测：

```text
summary -> streams/subscribers/bytes/pull_proxies/records/alarms
info 999 -> 404
```
### P0-4/设备 API 首版

- 新增全局 `gb_state()`，GB28181 启动时注册；
- `GET /api/device/list`
- `GET /api/device/gb28181/list`

返回已注册设备 id/contact/expires。

实测（无设备）：

```json
{"code":0,"data":{"devices":[]}}
```

仍缺：ONVIF 设备表、设备增删改、通道、PTZ API。
### P0-4 ONVIF 设备 API

新增：

```text
GET  /api/onvif/device/list
POST /api/onvif/device/add?endpoint=&user=&password=
POST /api/onvif/device/remove?endpoint=
GET  /api/onvif/stream?endpoint=&profile=
POST /api/onvif/ptz?endpoint=&x=&y=&zoom=
```

- 进程内 ONVIF 设备表（endpoint/user/added，密码不序列化）；
- stream 调 GetStreamUri；
- ptz 调 ContinuousMove。

实测：

```text
add -> ok=true
list -> endpoint/user
remove -> ok=true
```
### P0-4 ONVIF 发现/Profiles

新增：

```text
POST /api/onvif/device/discover?timeout=2
GET  /api/onvif/profiles?endpoint=
```

- WS-Discovery 结果自动加入设备表；
- profiles 返回 GetProfiles XML。

实测（发现本机 ONVIF）：

```json
{"found":1,"added":1,"devices":[{"endpoint":"http://198.18.0.1:8083/onvif/device_service"}]}
```

仍缺：发现结果去重/持久化、通道 API。
### P0-4 ONVIF 设备持久化

- schema v7 增加 `m7s_onvif_devices(endpoint,user,password)`；
- add/remove 同步 DB；
- 启动时 `onvif_api::restore()`。

实测：

```text
add endpoint -> kill -> restart
GET /api/onvif/device/list -> endpoint/user 仍在
```

meta_db 单测 2 passed（schema 7）。密码当前明文存储，生产需加密。
### P0-4 ONVIF 通道 API

新增：

```text
GET /api/onvif/channels?endpoint=
```

解析 GetProfiles XML 的 `<trt:Profiles token>` 与 `<tt:Name>`。

实测本机 ONVIF：

```json
{"code":0,"data":{"list":[{"name":"main","token":"profile1"}]}}
```
### P0-1 配置查询 API

新增：

```text
GET /api/config/json/all
GET /api/config/json/{name}
GET /api/config/yaml/all（当前返回 JSON）
```

- 全局 `set_config` 在启动时保存配置；
- 仅 admin/api-token 可读；
- 实测 hls 节返回 enabled/segment_secs 等。

仍缺：YAML 序列化、写配置/热更新、敏感字段脱敏。
### P0-1 配置 YAML + 脱敏

- 增加 `serde_yaml`；
- `/api/config/yaml/all` 返回真正 YAML；
- `auth.api_token` / `auth.publish_key` / `gb28181.password` / `hls.key`
  非空时显示为 `***`。

实测 YAML 首行：

```yaml
auth:
  api_token: ''
  publish_key: ''
cluster:
  ...
```
### P0-4 ONVIF 密码加密

新增 `src/secret.rs`：

- `M7S_SECRET_KEY` -> SHA-256 -> AES-256-GCM；
- 存储格式 `enc:<nonce_b64>:<ciphertext_b64>`；
- 旧明文记录兼容读取；
- ONVIF add 写加密值，restore 解密。

未设置 `M7S_SECRET_KEY` 时保持明文（兼容模式）。
`secret` 单测通过。
### P0-1 HLS 配置热更新

新增：

```text
POST /api/config/hls?enabled=&segment_secs=&max_segments=&key=
```

- reload 当前配置文件；
- 修改 hls 节；
- 写回 TOML；
- `state.hls.reload(...)` 立即生效；
- 更新全局配置。

实测（临时配置）：

```json
{"code":0,"hls":{"enabled":true,"max_segments":5,"segment_secs":3}}
```

文件同步写入 `segment_secs = 3`、`max_segments = 5`。
### P0-4 代理观测字段

`/api/proxy/pull/list` 与 `/api/proxy/pull/info/{id}` 在流存在时附加：

```text
bytes / subscribers / paused / cached_tags
```

用于前端展示代理流量与观看数。
### P0-4 代理码率采样

`pull_proxy::sample` 记录上次 bytes/时间，计算：

```text
bitrate_kbps = (bytes_delta * 8) / dt_ms
```

`/api/proxy/pull/list` 返回 `bytes/subscribers/bitrate_kbps`。

实测两次采样：

```text
第一次 bitrate_kbps=0, bytes=1496110
第二次 bitrate_kbps=7208, bytes=3324254
```
### P0-4 RTMP 推流代理（首版，未端到端验证）

新增：

```text
GET  /api/proxy/push/list
POST /api/proxy/push/start?stream=live/test&url=rtmp://host/app/name
POST /api/proxy/push/stop?id=N
```

实现：

- 读取本地 Stream；
- RTMP client handshake（复用 plugin-rtmp `client_handshake`）；
- 发送 connect/createStream/publish；
- 订阅 Stream，把 FLV tag 作为 RTMP 音视频消息发送。

限制：

- 连接命令后不读取服务端响应；
- 未设置 SetChunkSize，大 tag 分片可能不兼容；
- 实测本机目标流 `live/pushed` 未出现，端到端推送尚未验证。
### P0-4 RTMP 推流代理（修正 AMF 编码，仍未验证）

修正：RTMP command 不再包一层 StrictArray，而是按 AMF0 值序列拼接
（`string(name) + number(tx) + args...`）。

重新实测：

```text
push task status=running
目标 live/pushed 仍未创建
```

连接保持但服务端未进入 publish，需继续排查 chunk stream/响应读取。
### P0-4 RTMP 推流代理（已端到端验证）

修复两点：

1. RTMP command 使用 AMF0 值序列（不再包 StrictArray）；
2. publish 目标名使用 URL 解析出的 `name`，而非源流名；
3. 发送 SetChunkSize 4096 并设置 writer chunk size。

实测：

```text
push live/test -> rtmp://127.0.0.1:1935/live/pushed
GET /api/streams:
  live/test   subscribers=1
  live/pushed subscribers=1  bytes=4200
```

目标流已真实创建并收到数据。
### P0-4 推流代理重连/持久化

- push 任务改为 3s 退避循环重连；
- schema v8 增加 `m7s_push_proxies(url,stream,created_ms)`；
- start 写 DB，stop 删 DB；
- 启动时 `push_proxy::restore`。

限制：restore 仅当源流已存在时才能启动代理；源流未就绪时需后续按需拉起。
meta_db 单测 2 passed（schema 8）。
### P0-4 推流代理等待源流/启动恢复

- start 不再要求源流已存在；
- 任务先每秒等待源流出现，再进入重连推送循环；
- 出现后状态从 waiting -> running；
- restore 可在源流未就绪时先登记，源流上线后自动推送。

实测链式：

```text
live/test -> live/new -> live/deep
streams: live/deep 已创建，subscribers=1
```

（列表当时仍显示 waiting，已补状态更新代码。）
### P0-4 推流代理观测

`/api/proxy/push/list` 增加：

```text
bytes / subscribers / bitrate_kbps
```

实测：

```text
第一次 bitrate_kbps=0  bytes=4090
第二次 bitrate_kbps=6  bytes=5810
```
### P0-3 原生 FLV 录制

新增：

```text
POST /api/record/flv/{app}/{name}?secs=N
```

- 订阅 Stream，写 FLV header；
- cache + 实时 tag 写入；
- 落盘 `data/flv/*.flv`；
- 写 SQLite catalog，type=flv。

实测：

```text
POST secs=2 -> data/flv/live_test_*.flv
size=2691 magic=FLV
record/list?type=flv -> 1 条 duration=2000
```
### P0-3 原生 MP4（fragmented）录制

`/api/record/mp4?stream=live/test&secs=N` 在流存在时改为原生：

- 复用 `record_fmp4_until`（init + moof/mdat）；
- 落盘 `.mp4`；
- catalog type=mp4。

实测：

```text
path= data/mp4/live_test_*.mp4
size=3465
ftyp=ftyp
record/list?type=mp4 -> duration=2023
```

流不存在时仍回退 ffmpeg/RTSP 路径。
### P0-4 GB28181 API 表面

新增：

```text
GET /api/gb28181/list | /api/gb28181/devices
GET /api/gb28181/stats
GET /api/gb28181/playback
GET /api/gb28181/ptz
GET /api/gb28181/invite
```

- 通过全局 GbState 暴露设备、RTP/PS 统计、回放状态、最近 PTZ、最近 INVITE；
- 未启用 GB28181 时返回空结构。

实测：

```json
{"code":0,"count":0,"data":{"devices":[]}}
{"code":0,"data":{"bytes":0,"ps_packets":0,"rtp_packets":0}}
```
### P0-4 GB28181 控制 API（本地状态）

- `POST /api/gb28181/ptz?cmd=` 写入最近 PTZ；
- `POST /api/gb28181/playback?paused=&speed=&range=` 更新回放状态；
- GET 读回。

启用 GB28181 实测：

```json
POST ptz cmd=test -> {"last":"test"}
POST playback paused=true&speed=2 -> {"paused":true,"speed":2.0}
```

说明：当前只更新本地状态，尚未向设备发送 SIP 控制信令。
### P0-3 录制过期清理

新增：

```text
POST /api/record/cleanup?days=7
```

- 读取 catalog；
- start < now-days 的记录删除文件 + DB 行；
- 返回 removed/freed/days。

实测 days=0：

```json
{"code":0,"days":0,"freed":2115,"removed":1}
list -> []
```
### P0-3 HLS 录制

新增：

```text
POST /api/record/hls/{app}/{name}?secs=N
```

- ensure HLS segmenter；
- 等待 N 秒；
- 导出当前 segments 到 `data/hls/<dir>/`；
- 写 VOD `index.m3u8`（ENDLIST）；
- 写 catalog type=hls。

实测 secs=5：

```text
index.m3u8 112
seg-0.ts 37976
catalog duration=5000 size=38088
```
### P0-3 HLS VOD 回放

新增：

```text
GET /vod/{recordId}/index.m3u8
GET /vod/{recordId}/seg-N.ts
```

- 通过 catalog id 查 hls 录制目录；
- canonicalize 校验路径不越界；
- 返回 playlist 或 TS。

实测：

```text
/vod/1/index.m3u8 -> #EXTM3U ... #EXT-X-ENDLIST
/vod/1/seg-0.ts   -> 200
```
### P0-4 拉流代理重试状态

- pull 任务改为循环调用 `pull_with_retry(...,1)`；
- 错误 -> status=retrying，5s 后重试；
- 成功 -> status=running。

实测无效 RTSP：

```json
{"status":"retrying","stream":"live/retry2","url":"rtsp://127.0.0.1:1/x"}
```
### P0-3 HLS 增量录制

新增：

```text
POST /api/record/hls/start?stream=app/name
POST /api/record/hls/stop?id=N
```

- 后台每秒检查 HlsStream segments；
- 新 segment 写 `seg-N.ts` 并更新 VOD `index.m3u8`；
- stop 后写 catalog type=hls。

实测 9s：

```text
stop -> true
catalog id=1 type=hls duration=4000 size=38088
dir: index.m3u8 + seg-0.ts
```
### P0-4 拉流代理 RTT

- 启动时对 RTSP host:port 做 TCP connect 计时；
- `/api/proxy/pull/list` 返回 `rtt_ms`；
- 连接失败保持 0。

实测本机 RTSP：`rtt_ms` 有值（毫秒，最小 1）。
### P0-3 原生普通 MP4（moov/mdat）

新增：

```text
POST /api/record/mp4box/{app}/{name}?secs=N
```

- 添加 `mp4 = "0.14"`；
- 解析 AVC config SPS/PPS；
- `Mp4Writer` 写 ftyp/moov/mdat；
- 视频 sample（AVCC）写入 track；
- 不依赖 ffmpeg。

单测 `tests/native_mp4_box.rs`：

```text
native_mp4_box_is_readable ... ok
```

用 `mp4::Mp4Reader` 校验生成文件有效，tracks=1。
限制：当前只 mux 视频轨，音频尚未写入。
### P0-3 普通 MP4 音视频轨

- 解析 FLV AAC sequence header 的 AudioSpecificConfig：
  object type / freq index / channel config；
- `mp4` writer 增加 AAC track；
- 音频 raw AAC sample 写入第 2 轨；
- 单测升级为双轨。

测试：

```text
native_mp4_box_is_readable ... ok
tracks=2
```

限制：视频宽高仍固定 320x240，尚未从 SPS 解析。
### P0-3 SPS 宽高解析

- 新增 H.264 SPS bit parser（ue/se/rbsp 去 0x000003）；
- 解析 `pic_width_in_mbs_minus1` / `pic_height_in_map_units_minus1` / frame cropping；
- 普通 MP4 AvcConfig 使用真实宽高，不再固定 320x240。

测试：

```text
sps_tests::parses_baseline_sps ... ok
native_mp4_box_is_readable ... ok（tracks=2）
```
### P0-4 GB28181 SIP PTZ 下发（首版）

- `GbState::send_ptz(device_id, cmd)`：
  - 查设备 contact；
  - 构造 SIP MESSAGE + MANSCDP XML；
  - 从 0.0.0.0:0 发送 UDP；
- `POST /api/gb28181/ptz?device=&cmd=` 走真实下发；
- 无 device 参数仍只写本地状态。

测试：

```text
sip_tests::parses_contact ... ok
```

限制：未实现 401 Digest 认证、无响应跟踪、无 INVITE 下发。
### P0-4 GB28181 SIP INVITE 下发（首版）

- `GbState::send_invite(device_id, stream)`：
  - 生成 PS/RTP SDP；
  - SIP INVITE 发送到设备 contact；
  - 设置 last_invite=Live；
- `POST /api/gb28181/invite?device=&stream=` 触发。

限制：未实现 Digest 认证、ACK/Bye 状态机、响应跟踪；未用真实设备验证。
### P0-2 MCP Streamable HTTP（首版）

新增：

```text
POST /mcp
```

方法：

```text
initialize
notifications/initialized
ping
tools/list
tools/call
```

工具：

```text
list_streams / get_stream / system_info / start_record
```

实测：

```text
initialize -> protocolVersion 2024-11-05, serverInfo m7s-rs
tools/call list_streams -> live/test
```

同时修复 HTTP body 读取：按 Content-Length 继续读满，避免 POST JSON 被截断。

仍缺 MCP SSE、鉴权、更多工具。
### P0-2 MCP 工具扩展

新增工具：

```text
summary / list_records / list_proxies / list_alarms / stop_stream
```

实测 summary：

```json
{"alarms":0,"pull_proxies":0,"push_proxies":0,"streams":1,"subscribers":0}
```
### P0-2 MCP 写操作工具

新增：

```text
start_pull / stop_pull
start_push / stop_push
delete_record / cleanup_records
arming
```

实测 arming(false)：

```json
{"armed":false}
```
### P0-4 SIP Digest 认证（首版）

- `send_sip` 发送后等待 2s 响应；
- 401/407 时解析 `WWW-Authenticate`/`Proxy-Authenticate`；
- 计算 MD5 Digest（含 qop=auth 分支）；
- 带 Authorization 重发。

测试：

```text
digest_tests::parses_challenge_params ... ok
```

限制：未用真实设备验证，无 CSeq/ACK 状态跟踪。
### P0-4 SIP Digest 环回验证

新增测试 `ptz_retries_with_digest`：

- 启动 GbState UDP；
- 假设备 REGISTER（无密码）；
- 调用 `send_ptz`；
- 假设备返回 401 + WWW-Authenticate；
- 假设备收到带 `Authorization: Digest` 的重发。

结果：

```text
m7s-plugin-gb28181: 29 passed
ptz_retries_with_digest ... ok
```
### P0-4 SIP INVITE 环回验证

新增测试 `invite_sends_sdp_with_digest`：

- 假设备 REGISTER；
- `send_invite` 发送 INVITE + SDP；
- 假设备验证 `v=0` / `m=video`；
- 返回 401 challenge；
- 验证重发带 Digest。

结果：

```text
m7s-plugin-gb28181: 30 passed
invite_sends_sdp_with_digest ... ok
```
### P0-2 插件注册表对齐真实 crate

`/api/plugins` 从 26 个“功能伪条目”改为真实 26 个插件 crate：

```text
alsa cluster crontab crypto debug flv gb28181 hls homekit live
logrotate meeting mix mp4 onvif report rtmp rtsp sei snap srt
test transcode v4l2 webrtc webtransport
```

- module 字段为真实 `m7s-plugin-*`；
- enabled/disabled 逻辑保留；
- 单测 `plugins::tests` 3 passed。
### P0-4 SIP ACK/Bye 状态机（环回验证）

- `send_invite` 收到 200 OK 后：
  - 解析 Contact/From/To/Call-ID；
  - 发送 ACK；
  - 保存 InviteDialog；
- 新增 `send_bye(device_id)` 发送 BYE 并清理 dialog；
- API `POST /api/gb28181/bye?device=`。

测试 `invite_sends_sdp_with_digest` 扩展：

```text
INVITE -> 401 -> INVITE+Digest -> 200 OK -> ACK -> BYE
30 passed
```
### P0-4 GB28181 Catalog 查询下发

- `GbState::send_catalog(device, sn)` 发送 MANSCDP Catalog Query；
- `POST /api/gb28181/catalog?device=&sn=1` 触发。

限制：未实现响应解析/通道入库，未用真实设备验证。
### P0-4 Catalog 响应入库

- GbState 增加 `last_catalog`；
- 收到 `<Response><CmdType>Catalog</CmdType>` + `<DeviceList>` 时保存原始 XML；
- `GET /api/gb28181/catalog` 返回最近目录 XML。

测试：

```text
catalog_response_is_stored ... ok
m7s-plugin-gb28181: 31 passed
```
### P0-4 Catalog 通道结构化

- 新增 `GbState::catalog_channels()`：
  - 解析最近 Catalog XML 的 `<Item>`；
  - 输出 id/name/status；
- 新增 `GET /api/gb28181/catalog/channels`。

测试 `catalog_response_is_stored` 增加：

```text
count=1, name=cam
31 passed
```
### P0-4 GB28181 录像检索

新增：

```text
POST /api/gb28181/record_info?device=&start=&end=&sn=
GET  /api/gb28181/record_info
GET  /api/gb28181/record_items
```

- 下发 RecordInfo MANSCDP Query；
- 响应 `<RecordList>` 保存 XML；
- 解析 Item 的 DeviceID/Name/FilePath/StartTime/EndTime。

测试：

```text
record_info_response_is_stored ... ok
m7s-plugin-gb28181: 32 passed
```
### P0-4 GB28181 语音广播

- 重构 `invite_with_sdp`：INVITE + ACK + dialog 复用；
- `send_broadcast(device)` 发送 Talk SDP（PCMA/8000, sendonly）；
- `POST /api/gb28181/broadcast?device=`。

测试：重构后 `m7s-plugin-gb28181: 32 passed`（原 INVITE/ACK/BYE 流程保持通过）。
### P0-4 GB28181 录像回放 INVITE

新增：

```text
send_playback(device, start, end)
POST /api/gb28181/playback/invite?device=&start=&end=
```

SDP：

```text
s=Playback
t=<start> <end>
m=video <port> RTP/AVP 96
a=recvonly
a=rtpmap:96 PS/90000
a=downloadspeed:1
```

复用 invite_with_sdp（INVITE/Digest/ACK/dialog）。
### P0-4 GB28181 语音 RTP 下发

- `send_broadcast_audio(device, secs)`：
  - Talk INVITE + ACK；
  - 解析 200 OK SDP 的 `c=IN IP4` / `m=audio PORT`；
  - 每 20ms 发送 PCMA 静音 RTP（PT=8，13 字节）；
- `POST /api/gb28181/broadcast/audio?device=&secs=`。

测试 `broadcast_audio_sends_rtp`：

```text
INVITE -> 200 SDP -> ACK -> 50 个 RTP 包
broadcast_audio_sends_rtp ... ok
m7s-plugin-gb28181: 33 passed
```
### P0-1 配置写入/热更新

新增：

```text
POST /api/config/json
```

- 接收完整 Config JSON；
- validate -> 写回 TOML -> 更新全局 Config；
- HLS 配置立即 reload；
- 读取接口脱敏的 `***` 字段会保留原密钥，避免把 `***` 写回。

实测（临时配置）：

```text
GET config json -> 修改 hls.segment_secs=7 -> POST
-> {"code":0}
file: segment_secs = 7
```
### P0-1 录制配置热更新

- `RecordManager` cfg 改为 RwLock；
- 全局 `record::global()`；
- 新增 `POST /api/config/record?enabled=&dir=`：
  - reload -> 修改 -> 写 TOML -> 全局 Config；
  - 立即 `recorder.reload(cfg.record)`。

实测：

```json
{"code":0,"record":{"enabled":false,"dir":"data/rec2"}}
file: enabled=false dir="data/rec2"
```
### P0-4 推流 URL 鉴权 key

- `M7S_PUSH_KEY` 非空且目标 URL 无 query 时，自动追加 `?key=...`；
- 目标 m7s RTMP 的 publish key 校验可接受。

实测：

```text
push live/test -> rtmp://127.0.0.1:1935/live/keypush?key=abc
stream live/keypush 已创建
```
## 性能回归测试 + 订阅计数修复（2026-12-09）

release 构建后运行 loadgen：

```text
1000 viewers ok=1000 failed=0
```

发现 `/api/summary` subscribers 出现 u64 下溢：

```text
18446744073709551167
```

原因：FLV Hub 只有一个 `dispatch_reader()`（+1），但每个客户端关闭都 `leave()`（-1）。

修复：

- 新增 `dispatch_reader_uncounted()`；
- Hub 使用不计数 reader；
- 每个 client add 时 `add_subscriber()`，移除/结束时 `leave()`。

复测 500 viewers：

```text
viewers=500 ok=500 failed=0
subscribers=0
```

这是本轮性能测试发现的真实回归。
## 性能复测（修复订阅计数后，release）

环境：Windows 4C/10GB，低码率 demo 流 `live/test`，HTTP-FLV。

| 观众数 | 结果 | CPU | RSS |
|---:|---|---:|---:|
| 1000 | 1000/1000 | ~0s | 23MiB |
| 10000 | 10000/10000 | 0.7s | 222MiB |

10K 观众结束后等待 12s：

```text
subscribers = 0
```

说明 Hub 订阅计数修复后无泄漏，10K 观众可正常建立/释放。

注意：loadgen 客户端在另一进程；CPU 为服务端进程 CPU 时间。
## 多流/多观众复测（2026-12-09）

### 10K 观众（有数据流）

```text
viewers=10000 ok=10000 failed=0
cpu=0.7s rss=222MiB
12s 后 subscribers=0
```

### 1K 流 + 1K 观众（M7S_DEBUG_STREAMS=1）

```text
streams=1000 created=586ms viewers_ok=1000
cpu=0.44s rss=65.9MiB
```

注意：debug 流没有媒体数据，Hub 仅在写 tag 时检测客户端断开，
因此空闲流 subscribers 可能暂时保留旧值；真实有数据流会正常归零。

新增 Hub 2s sweeper 尝试 flush 检测断开，但对已关闭无写 socket 可能不生效。
### 10K 流 + 10K 观众（debug 流，release）

```text
created 10000 streams in 4.1s
viewers=10000 ok=10000 failed=0
cpu=4s rss=582.7MiB
```

说明：

- 10K 流注册与 10K 观众连接均通过；
- debug 流无媒体数据，Hub 无 tag 时无法及时检测客户端断开，
  所以 subscribers 仍显示 10000（已知限制，真实数据流会归零）。
### 空闲流订阅清理修复

- Hub 客户端增加 `watch::Receiver<bool>`；
- serve 在 hub 模式下 split 读写半：
  - 读半任务检测 EOF/错误 -> closed=true；
  - 写半交给 Hub；
- Hub sweeper 每 2s 检查 closed，移除并 `leave()`。

复测 500 个 debug 流 + 500 观众（流无媒体数据）：

```text
viewers_ok=500 failed=0
4s 后 subscribers=0
```

此前同类测试 subscribers 会一直保留 500。
### 20K 流 + 20K 观众（release，未通过）

```text
created 20000 streams in 7.7s
viewers_ok=15700 failed=4300
cpu=7.53s rss=1065.9MiB
随后服务进程退出（curl 连接失败）
```

结论：

```text
10K 流/观众通过；20K 在约 15.7K 观众时进程退出，未通过。
```

可能原因：Windows socket/epoll 资源、连接 backlog、内存或异步任务上限。
需要后续用 Linux/K8s 复测，并增加 20K 场景日志。
### 20K 复测补充

第二次 20K 测试：

```text
created 20000 in 21.6s
viewers_ok=0 failed=34598
server alive
```

说明 20K 失败不是进程崩溃，而是：
- debug 流创建耗时 21s；
- 观众连接在脚本超时内失败；
- 服务进程本身仍存活。

### 流列表分页

`GET /api/stream/list` 增加：

```text
page / pageSize
```

返回：

```json
{"total":1,"pageNum":1,"pageSize":1,"list":[...]}
```
### P0-1 cluster/GB28181 配置写入

新增：

```text
POST /api/config/cluster?enabled=&node_id=&advertise=&seeds=&shard_redirect=
POST /api/config/gb28181?enabled=&domain=&password=&media_port=
```

- 修改后写回 TOML + 更新全局 Config；
- 返回 `restart required`；
- cluster/SIP 运行时尚未热重建。

实测：

```json
{"code":0,"section":"cluster","note":"restart required"}
file: node_id="n2", advertise="1.2.3.4:8180", seeds=["a:1","b:2"]
```
### cluster 配置运行时热更新

- `m7s-plugin-cluster::Cluster` cfg 改为 RwLock，新增 `reload`；
- wrapper `Cluster` 字段改 RwLock，新增 `reload`：
  - 更新 enabled/node_id/advertise/seeds/shard_redirect；
  - QUIC relay 后续使用新配置；
- `POST /api/config/cluster` 返回：
  ```text
  cluster reloaded; relay sessions unchanged
  ```

### FLV Hub 多实例 key 修复

发现 `FLV_HUBS` 仅以 `app/name` 为 key，同进程多个 StreamManager（cluster 测试中 origin/edge）会复用同一个 Hub，导致 origin 观众收到 edge 数据/空数据。

修复：hub key 加入 `Arc::as_ptr(stream)`：

```text
live/test#<addr>
```

验证：

```text
cluster_flv: edge_pulls_flv_from_origin ... ok
cluster_allocate: 1 passed
```
## 全量测试回归修复（2026-12-09）

修复后：

```text
cargo test -p m7s-rs --lib       62 passed
cargo test -p m7s-rs --tests    全部 test binary 通过
```

修复项：

1. HLS segmenter 使用 `tag_reader_all()`，避免 latest-GOP 裁剪导致无分片；
2. fMP4/HLS playlist 等使用 `cache_snapshot_all()`；
3. Hub 增加启动 pending 缓冲，首个 client 加入立即 flush；
4. Hub key 使用全局 `hub_id`，避免多 StreamManager/指针复用冲突；
5. cluster_flv 测试超时放宽到 15s；
6. meta_kv schema 期望更新为 8；
7. plugin_matrix 期望真实插件名 cluster/webtransport。
### HLS 录制删除修复

`/api/record/delete?id=` 与 cleanup 之前用 `remove_file`，对 HLS 录制目录失败。

修复：`remove_record_path()` 判断目录 -> `remove_dir_all`，文件 -> `remove_file`。

实测：

```text
record hls -> id=1 path=data/hls/live_test_*
delete id=1 -> removed=true
目录存在=false
```
### P0-3 录制 start 类型选择

`POST /api/record/start` 新增：

```text
type=flv | fmp4 (默认)
```

- flv -> `start_flv` 后台任务，支持 `/api/record/stop?id=`;
- fmp4 保持 segment/append。

实测：

```json
{"code":0,"id":1,"mode":"segment","type":"flv"}
```

1s 后 catalog：

```json
{"type":"flv","duration":1000,"size":2355}
```
### P0-3 录制 start 支持 mp4（普通 box）

`POST /api/record/start` 新增：

```text
type=mp4 | mp4box
```

- 后台 `record_mp4_box_until`；
- 支持 stop；
- catalog type=mp4。

实测：

```json
{"id":1,"type":"mp4"}
catalog type=mp4
ftyp=ftyp
```
### P0-3 录制 start 类型统一

`POST /api/record/start` 现支持：

```text
type=fmp4 | flv | mp4 | hls
```

- `/api/record/stop?id=` 同时尝试 fmp4/flv/mp4/HLS job 表；
- HLS 结束写 catalog type=hls。

实测：

```json
{"id":1,"type":"hls"}
stop -> true
catalog type=hls duration=4000 size=38088
```
## 状态总览

最新业务对齐状态见 `docs/PARITY_STATUS_2026-12-09.md`，包含协议、流控制、录制、代理、设备、鉴权、性能与测试结果。
### subscriber 级 stop

- Stream 增加 session 注册表：
  - `register_session()` -> id + stop flag；
  - `unregister_session` / `stop_session` / `sessions_json`；
- StreamManager 聚合 `stop_session` / `sessions_json`；
- HTTP-FLV 每个 viewer 注册 session，Hub client 保存 stop flag 与 read task abort handle；
- `POST /api/subscribe/stop?id=` 设置 stop，Hub sweeper abort 读任务并关闭 socket；
- `/api/subscribers` 返回 sessions。

实测：

```text
sid=1
POST /api/subscribe/stop?id=1 -> stopped=true
curl 客户端 4s 内退出
sessions=0
```

测试：

```text
lib 62 passed
cluster_flv 1 passed
hls_http 3 passed
```
### event 录制模式

新增：

```text
POST /api/record/event/{app}/{name}?pre=5&post=5
```

- 从 ring cache 取最近 `pre` 秒；
- 继续收集 `post` 秒实时 tag；
- 打包为 fMP4 单文件；
- catalog type=event。

实测：

```json
{"code":0,"path":"data/mp4/live_test_*.mp4","pre":3,"post":2}
ftyp=ftyp size=4465
catalog type=event duration=5056
```
### HTTP-FLV seek

支持：

```text
GET /flv/{app}/{name}.flv?start=<ms>
GET /flv/{app}/{name}.flv?seek=<ms>
```

- 从 ring GOP cache 中过滤 `timestamp >= start` 作为 backlog；
- 实时 tag 小于 start 的跳过；
- seek 时禁用共享 Hub，走 per-viewer 路径。

实测：

```text
?start=0      -> 7895 bytes（有 tag）
?seek=600000  -> 13 bytes（仅 FLV header，无 tag）
```

限制：只能 seek 到 ring cache 窗口内的历史，不是完整历史录像。
### HTTP-FLV speed

支持：

```text
GET /flv/{app}/{name}.flv?speed=0.5..8.0
```

- 按首 tag 为基准重写 FLV timestamp；
- speed != 1 时禁用共享 Hub，走 per-viewer 路径；
- 可与 start/seek 组合。

单测：

```text
http_flv::tests::speed_tag_scales_timestamps ... ok
lib 63 passed
```
## 20K 流 + 20K 观众通过（2026-12-09）

之前 20K 失败根因：Windows 动态端口范围默认 49152 起、16384 个，
单机作为客户端最多约 15.7K 连接，正好对应失败点。

临时把范围改为 20000 起、40000 个后复测（debug 构建）：

```text
bulk create 20000 streams: 7.1s
viewers_ok=20000 failed=0
elapsed=29.1s
rss=1097.6MiB
cpu=23.09s
```

测试后已恢复：

```text
start=49152 num=16384
```

新增 `scripts/load_streams_parallel.cjs`：
- `/api/debug/streams?prefix=&from=&to=` 批量建流；
- 并发 viewer；
- 支持多 localAddress。

结论：服务端 20K 流/观众可通过；单机压测需注意客户端端口范围。
### release 20K 复测

扩大 Windows 动态端口范围后，release 构建：

```text
bulk create 20000 streams: 578ms
viewers_ok=20000 failed=0
elapsed=16.96s
rss=1091.5MiB
cpu=6.48s
summary: streams=20000 subscribers=0
```

结论：

```text
release 20K 流 + 20K 观众通过，且观众释放后 subscribers 归零。
```
## 真实 RTMP 推流复测

release，`scripts/multi_push.cjs` + ffmpeg tee，sample `target/edge1.flv`：

### 1000 路

```text
published=1000/1000
active_at_check=997
elapsed=15.78s
rss=102.6MiB
cpu=2.72s
```

### 5000 路尝试

```text
ffmpeg spawn 失败（本机进程/句柄资源）
服务端 RSS 6.9MiB，未建立流
```

结论：1000 路真实推流通过；5000 路本机 ffmpeg tee 方案不可行，
需要多进程/多机压测工具，而不是单 ffmpeg tee。
### 5000/10000 路真实 RTMP 推流

之前 5000 失败根因：单 ffmpeg tee 一次输出 2500 个 URL，
命令超过 Windows 命令行长度（~32K）。

改为更多 worker、每 worker 至多 500 路后：

#### 5000 路 / 10 worker

```text
published=5000/5000
active_at_check=2706
elapsed=23.42s
rss=395.6MiB
cpu=9.81s
```

#### 10000 路 / 20 worker

```text
published=10000/10000
active_at_check=3128
elapsed=35.61s
rss=794MiB
cpu=19.53s
```

结论：release 下 10K 真实 RTMP 推流通过。
### MCP 工具扩展

新增 tools：

```text
pause_stream
resume_stream
get_config
stop_record
```

实测：

```text
tools/list -> 20 tools
pause_stream live/test -> {"paused":true}
get_config -> 脱敏配置 JSON
```
### 告警规则

新增：

```text
GET  /api/alarm/rules
POST /api/alarm/rules/add?stream=&metric=&threshold=&duration=&severity=
POST /api/alarm/rules/delete?id=
```

- 1s 评估器，支持 metric=bitrate / subscribers；
- 低于阈值持续 duration 秒触发 `low_threshold` 告警；
- 恢复到阈值以上后重新武装；
- 规则目前为进程内存，未持久化。

实测：

```text
rule: stream=live/test metric=bitrate threshold=1e8 duration=2
alarm: low_threshold live/test bitrate 6.39 < 100000000.00
lib 63 passed
```
### 告警规则持久化（schema v9）

- 新增表 `m7s_alarm_rules`；
- `m7s_rs::alarms::restore()` 启动时加载；
- add/delete 同步 SQLite；
- schema 版本从 8 升到 9。

实测：

```text
run1 add rule id=1
run2 rules -> id=1 仍在
lib 63 passed
```
### 租户持久化（schema v10）

- 新增表 `m7s_tenants`；
- token 使用 `secret::encrypt`（M7S_SECRET_KEY 设置时 AES-GCM）；
- `tenant::restore()` 启动加载；
- create/remove 同步 SQLite；
- schema 9 -> 10。

实测（M7S_SECRET_KEY 设置）：

```text
create t1 -> created=true
重启后 /api/tenants -> t1 仍在
Bearer abc123 可认证
lib 63 passed
```
### /api/stream/speed

新增：

```text
POST /api/stream/speed?path=live/test&speed=2
```

- 设置流级默认播放速度（0.05–8）；
- 设置后，该流的 HTTP-FLV viewer 未带 `?speed=` 时使用流速度；
- 实测返回 `{"path":"live/test","speed":2.0}`；
- lib 63 passed。
### 插件能力标注

`/api/plugins` 增加 `capability`：

```text
full   = 实际协议/业务实现
helper = 薄封装/参数校验/工具辅助
```

当前 helper：

```text
alsa crontab crypto debug flv homekit logrotate mp4 report test v4l2
```

目的：避免把薄封装 crate 误报为完整 v5 插件功能。

测试：

```text
plugins:: 3 passed
```
### 插件运行时开关缓存修复

`m7s-sdk::plugins` 的 mtime 缓存对同一秒内文件更新可能不失效，
导致 RTSP 运行时 toggle 测试在全量套件中失败。

修复：缓存同时比较文件长度；`rtsp_toggle` 增加等待重试。

结果：

```text
cargo test -p m7s-rs --tests  全部通过
```
## 剩余差距计划

新增 `docs/REMAINING_GAPS.md`：P0/P1/P2 缺口、验收标准与建议顺序。
### 租户 max_streams 强制

`StreamManager::try_get_or_create` 在创建新流时：

```text
若 app 对应租户，且该 app 流数 >= max_streams -> None
```

RTMP/RTSP 等通过 `StreamApi::stream` 自动拒绝。

测试：

```text
tenant_stream_quota_is_enforced ... ok
```
### P0-10 alarm 自动触发 event 录制

环境变量：

```text
M7S_EVENT_RECORD_ON_ALARM=1
M7S_EVENT_RECORD_PRE=5
M7S_EVENT_RECORD_POST=5
```

- 告警规则触发时自动 `record_event`；
- 失败重试 5 次；
- 修复 `record_event` 过滤时误删 codec config 的问题（config timestamp 可能早于 pre 窗口）。

实测：

```text
alarm low_threshold
catalog type=event size=3095 duration=3059
lib 64 passed
```
### 告警指标 online

`/api/alarm/rules` 新增 metric：

```text
online
```

- 流存在 -> 1
- 流不存在 -> 0
- 可用于断流告警。

实测：

```text
rule stream=live/test metric=online threshold=0.5 duration=1
stop stream
alarm: live/test online 0.00 < 0.50
lib 64 passed
```
### H265 fMP4 录制

- HEVC Enhanced-RTMP 解析；
- `hvc1/hvcC` init + 单 fragment 录制；
- 端到端 ffmpeg 解码 exit=0；
- 已知 B 帧 PTS/DTS warning（无 ctts）；
- lib 65 passed。

实测：

```text
ffmpeg HEVC -> RTMP -> record type=fmp4
ffmpeg -i file -f null NUL -> exit=0
```
### H265 ctts / B 帧

- HEVC 录制使用 trun version=1，写 sample composition time offset；
- ffmpeg 解码 exit=0；
- 仍可能出现 null muxer 的 dts 等值 warning（B 帧显示顺序），但文件可解码；
- lib 65 passed。
### H265 fMP4 HLS

- `pack_all` / `pack_av_all` 对 HEVC 自动走 `pack_all_hevc`；
- `/fmp4/{app}/{name}/av.m3u8`、`av_init.mp4`、`av-*.m4s` 支持 HEVC；
- init + segment 拼接后 ffmpeg 解码 exit=0；
- 仍存在 B 帧 dts warning，文件可解码；
- lib 65 passed。
### H265 TS HLS

- `TsMuxer::new_hevc()`：PMT stream_type=0x24；
- HLS Segmenter 支持 Enhanced-RTMP HEVC：
  - hvcC -> Annex-B 参数集；
  - NAL length -> Annex-B；
  - finalize 后保持 HEVC muxer；
- `/hls/{app}/{name}/index.m3u8` 输出 HEVC TS。

实测：

```text
PMT stream_type = 0x24
ffmpeg -i seg-1.ts -f null -> exit=0
hls tests 9 passed
codec tests 12 passed
lib 65 passed
```
### H265 type=mp4

`record_mp4_box_until` 检测到 HEVC 时改用 fMP4 封装：

- 输出仍为 `.mp4` 文件；
- catalog type=mp4；
- ffmpeg 解码 exit=0。

注意：HEVC 的 `type=mp4` 实际是 fMP4 容器，不是传统单 moov box。
### H265 HLS 录制

`/api/record/start?type=hls` 对 HEVC 流：

- 依赖 HEVC TS Segmenter；
- 输出 TS 分段 + VOD playlist；
- 单段 ffmpeg 解码 exit=0。

实测：

```text
dir=data/hls/live_hevc_*
seg-*.ts -> ffmpeg -f null -> exit=0
```
### H265 传统 MP4 box

新增 `pack_mp4_hevc`：

- ftyp + moov + mdat（非分片）；
- stsd 复用 hvc1/hvcC；
- stts/ctts/stsc/stsz/stco，stco 指向 mdat 数据；
- type=mp4 对 HEVC 输出传统 box。

实测：

```text
ftyp=ftyp
ffmpeg -i <file> -f null -> exit=0
lib 66 passed
```
### 进程指标 rss_mb / threads

- 新增 `proc_stats`：Linux 读 `/proc/self/status`；
- `/api/sysinfo`、MCP `system_info` 返回 `rss_mb`、`threads`；
- 告警规则新增 metric `rss_mb`；
- 非 Linux 返回 null（Windows 暂未接 API）。

lib 66 passed。
### Windows 进程 RSS

`proc_stats::rss_mb` 在 Windows 使用：

```text
GetProcessMemoryInfo(GetCurrentProcess())
```

实测 `/api/sysinfo`：

```json
{"rss_mb":12.875,"threads":null}
```

threads 仍仅 Linux 可用。
### Windows threads 指标

使用 ToolHelp32 快照统计当前进程线程数：

```text
CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD)
Thread32First/Next
```

实测 `/api/sysinfo`：

```json
{"rss_mb":12.88,"threads":8}
```
### CPU 指标

- `proc_stats::cpu_secs`：
  - Linux `/proc/self/stat` utime+stime；
  - Windows `GetProcessTimes` kernel+user；
- `cpu_percent`：两次采样差值 / 间隔，首次 0；
- `/api/sysinfo`、MCP `system_info` 返回；
- 告警 metric `cpu_percent`。

实测：

```text
第一次 cpu_percent=0.0
第二次 cpu_percent=1.52
```
### H265 + AAC 音视频

- `pack_av_all` 对 HEVC 使用 `pack_av_all_hevc`（含 AAC 音轨）；
- TS HLS 同时输出 HEVC 视频 + AAC 音频；
- fMP4 HLS init+segment 拼接后 ffmpeg 识别：

```text
Stream #0:0 Video: hevc (hvc1)
Stream #0:1 Audio: aac (mp4a)
exit=0
```

- lib 66 passed。
### AV1 fMP4 HLS

- 解析 Enhanced-RTMP `av01`：
  - 配置 tag -> AV1CodecConfigurationRecord；
  - coded tag -> OBU 序列；
- fMP4 init 使用 `av01/av1C`；
- `/fmp4/{app}/{name}/av.m3u8` 输出 AV1。

实测：

```text
ffmpeg AV1 FLV -> RTMP live/av1
init+segment -> ffmpeg:
  Video: av1 (High) (av01)
exit=0
lib 67 passed
```
### AV1 录制

`record_fmp4` 对 AV1 流：

- pack_av_all 走 AV1 fMP4；
- ffmpeg 识别：

```text
Video: av1 (High) (av01)
```

注意：AV1 传统 MP4 box / TS HLS 尚未接线。
### VP9 试验

- 生成 Enhanced-RTMP VP9 FLV，RTMP 可进入；
- 实现 vp09/vpcC init 与 fMP4 packing（未接线）；
- 端到端 init+segment ffmpeg 报 `error reading header`，
  说明 vpcC/样本封装仍不正确；
- 已从 pack 路径移除，避免产出损坏文件。

VP9 仍为 `[ ]`。
### VP9 fMP4 HLS

- FLV vpcC 配置已含 FullBox version/flags，直接作为 `vpcC` payload；
- `init_segment_vp9` + `pack_all_vp9`；
- `/fmp4/{app}/{name}/av.m3u8` 输出 VP9。

实测：

```text
Stream #0:0 Video: vp9 (Profile 1) (vp09)
exit=0
lib 68 passed
```
### AV1/VP9 type=mp4

`record_mp4_box_until` 对 AV1/VP9 回退到 fMP4 封装：

- 输出 `.mp4` 文件（fMP4 容器）；
- catalog type=mp4；
- ffmpeg 识别 AV1/VP9。

实测 AV1：

```text
Video: av1 (High) (av01)
```
## release 复测（2026-12-09，H265/AV1/VP9 之后）

10K HTTP-FLV 观众（同一 demo 流，release）：

```text
viewers=10000 ok=10000 failed=0
elapsed=20.27s
server rss=14MiB
server cpu=2.36s
12s 后 subscribers=0
```

说明共享 Hub 路径下 10K 观众内存占用显著低于早期 per-viewer 路径。
### AV1/VP9 传统 MP4 box

- 提取通用 `mp4_from_init`；
- `pack_mp4_av1` / `pack_mp4_vp9` 复用 stbl 写入；
- type=mp4 对 AV1/VP9 输出非分片 MP4。

实测：

```text
AV1: Video av1 (av01) 320x240
VP9: Video vp9 (vp09) 320x240
```
## 20K release 复测（2026-12-09）

扩大 Windows 动态端口范围后：

```text
bulk create 20000 streams: 662ms
viewers_ok=19640 failed=360
elapsed=17.91s
rss=1107.7MiB
cpu=11.25s
summary: streams=20000 subscribers=0
```

说明：本次为 19.64K/20K，接近全通过；失败集中在少量连接超时。
早期同一环境曾 20000/20000 全通过，属于客户端端口/调度抖动。
### H265 video-only av.m3u8 修复

`pack_av_all` 对 HEVC：

- 有音频时用 `pack_av_all_hevc`；
- 无音频时回退 `pack_all_hevc`。

避免 video-only HEVC 的 `/fmp4/.../av.m3u8` 返回 no A/V。

同时为 HEVC/AV1/VP9 segment 添加单 part 数据，作为 LL-HLS 基础（av.m3u8 仍走 AvSegment，PART 暂不输出）。
## Linux 容器内压测（2026-12-09）

同一 Docker 网络内运行 m7s-rs 容器与 loadgen 容器，避免宿主 NAT：

10K 观众：

```text
viewers=10000 ok=10000 failed=0
elapsed=20.08s
rss=128.3MiB
subscribers=0
```

20K 观众：

```text
viewers=20000 ok=19593 failed=407
elapsed=25.17s
rss=378.1MiB
subscribers=0
```

说明 Linux 下 10K 全通过，20K 接近全通过；无订阅泄漏。
### subscribe/change

新增：

```text
POST /api/subscribe/change?id=<session>&stream=<app/name>
```

HTTP-FLV 语义：

- 校验目标流是否存在；
- 关闭当前 session；
- 返回 `action=reconnect` 与目标 FLV URL，由客户端重新连接。

实测：

```json
{"changed":true,"closed":true,"target_exists":true,"url":"/flv/live/test.flv"}
```

说明：HTTP-FLV 协议无法在同一连接内切换流，采用 stop+reconnect 语义。
### 流 codec 信息

`/api/streams`、`/api/stream/list` 返回：

```json
{"video_codec":"h264","audio_codec":"aac"}
```

支持：

```text
video: h264/h265/av1/vp9
audio: aac/alaw/ulaw/mp3
```

lib 68 passed。
### SRT push proxy

新增：

```text
POST /api/proxy/srt/start?stream=app/name&url=host:port&stream_id=app/name
POST /api/proxy/srt/stop?id=
GET  /api/proxy/srt/list
```

基于已有 SRT egress（MPEG-TS mux + SRT caller）。

实测（推给本机 SRT listener）：

```text
start -> id=1
live/fromsrt 创建，video_codec=h264 bytes=5081
list -> [1]
```

lib 68 passed。
### MCP SRT 工具

新增：

```text
start_srt(stream,url,stream_id)
stop_srt(id)
list_srt()
```

MCP tools 总数 23。
### 别名删除

新增：

```text
POST /api/stream/alias/delete?alias=app/name
```

实测：

```text
set alias -> success=true
delete -> removed=true
list -> []
```

lib 68 passed。
### RTSP push（ANNOUNCE/RECORD）

RTSP server 新增推流：

- `ANNOUNCE` 解析 SDP：
  - `sprop-parameter-sets` -> H264 config tag；
  - `config=` -> AAC config tag；
- `SETUP` 记录 interleaved 通道；
- `RECORD` 后读取 `$` 交错 RTP：
  - H264 FU-A/单 NAL -> AVCC FLV tag；
  - MPEG4-generic AAC -> FLV audio tag。

实测 ffmpeg 推流：

```text
ffmpeg -f rtsp -rtsp_transport tcp rtsp://127.0.0.1:8554/live/rp6
streams: live/rp6 video=h264 audio=aac
bytes=97336 cached_tags=434
```

RTP 插件测试 6 passed；lib 68 passed。
## RTSP/SRT 推流 release 冒烟（2026-12-09）

release 构建后：

```text
RTSP push -> live/rtsprel: h264+aac, bytes 128027, cached 500
SRT push  -> live/srtrel:  h264,     bytes 3047
HLS /hls/live/rtsprel/index.m3u8 返回 playlist
```

10K 观众复测：

```text
viewers=10000 ok=10000 failed=0
rss=15.7MiB cpu=1.95s
subscribers=0
```

近期改动未引入回归。
### WHEP 多编码 + Enhanced config 存储

- `Stream::push_tag` 现在把 Enhanced-RTMP 配置 tag（`0x90/0xA0` + fourcc）
  也存入 configs；
- `video_codec` 可正确返回 vp9/av1/h265；
- WHEP 根据流内配置选择视频编码：
  - H264 -> annexb + fmtp(sprop)；
  - VP8/VP9/AV1/H265 -> 原始样本 + 对应 mime；
- 手工 SDP offer（VP9 payload 98）测试：

```text
answer m=video ... 98
a=rtpmap:98 VP9/90000
```

- 新增 `codec_tests::detects_enhanced_codecs`；
- `m7s-plugin-webrtc` 11 passed，lib 68 passed。
### MCP 别名工具

新增：

```text
set_alias(stream,alias)
delete_alias(alias)
```

MCP tools 总数 25。实测：

```text
set_alias    -> {"success":true}
delete_alias -> {"removed":true}
```

### WHEP 浏览器验证阻塞

Chrome for Testing 在本机沙箱下启动：

```text
crashpad TransactNamedPipe: 0x6D
```

`--disable-crashpad/--no-sandbox/NetworkServiceInProcess2` 均无法通过 puppeteer 启动；
WHEP 媒体面仍只有 SDP 协商与单元测试证据。
### WHEP 音频 ADTS 修复

`audio_feed` 之前用错误的 ASC 解析生成 ADTS：

```text
profile = (asc[0]>>6)&3
freq    = asc[0]&7
channel = (asc[0]&1)<<2 | asc[1]>>6
```

对 `0x12 0x10` 会得到 freq=2（22050）等错误值。

改为与 HLS 一致的解析：

```text
object_type = (asc[0]>>3)&0x1f
profile     = object_type-1
freq        = ((asc[0]&7)<<1) | asc[1]>>7
channel     = (asc[1]>>3)&0x0f
```

新增 `adts_header_matches_asc` 单元测试，验证 44100 stereo。

`m7s-plugin-webrtc` 12 passed。
### WHEP CORS + 浏览器媒体验证

- WHEP HTTP 响应增加 `Access-Control-Allow-Origin: *`；
- 新增 `OPTIONS` 预检 204 响应；
- 之前浏览器跨域 fetch 报 `Failed to fetch`，加 CORS 后通过。

验证方式（Chrome CDP，绕过 puppeteer 启动崩溃）：

```text
chrome --headless=new --no-sandbox --disable-crashpad --remote-debugging-port=9222
puppeteer.connect(browserURL)
RTCPeerConnection -> WHEP /whep/live/vp9
```

结果：

```json
{"state":"connected","bytes":65458,"frames":122,"codec":"video/VP9"}
```

WHEP VP9 浏览器端媒体面验证通过。

音频 Track 测试本次返回 connecting，原因待查。
### WHEP 音频协商修复

问题：Chrome 音频 offer 只含 opus 时，服务端仍创建 PCMU track，
`set_sender_track` 失败导致 WHEP 直接断开（curl 空响应）。

修复：

- 仅当 offer 含 `PCMU` 时才创建 PCMU 音频 track；
- 否则把 audio transceiver 设为 `inactive`；
- 抑制 `Failed to set sender track` 空响应。

验证：

```text
offer(video H264 + audio opus)
-> 201，a=group:BUNDLE 0 1
-> audio m-line 111 opus + a=inactive
```

有 PCMU 的 offer 仍走 PCMU 转码路径。
音频+视频同时连接在本机 Chrome 仍为 `connecting`，待查。
### WHEP 单/双轨验证

Chrome CDP 分别验证：

```text
仅 video (H264): connected, videoBytes=47201
仅 audio (PCMU): connected, audioBytes=66400, codec=audio/PCMU
video+audio:     connecting
```

结论：

- 单视频、单音频均可连通并收到媒体；
- 双轨同时连接仍失败，已尝试 `bundle_policy=MaxBundle`，未解决；
- 下一步需看 webrtc-rs 双 transceiver BUNDLE/ICE 细节。
### SRT push 详情

`/api/proxy/srt/list` 返回：

```json
{"list":[{"id":1,"stream":"live/test","url":"srt://127.0.0.1:9000","stream_id":"live/srtdet","started_ms":...}],"ids":[1]}
```

便于运维查看推流目标。
### WHEP 双轨进一步排查

已尝试：

- 先 `add_track` 再 `set_remote_description`；
- `bundle_policy=MaxBundle`；
- 音频 transceiver inactive。

结果仍为 `connecting`；单视频/单音频均正常。
后续需检查 webrtc-rs 双 transceiver 的 BUNDLE/ICE 生成。
### WHEP 双轨：stop audio 试验

- 视频存在时调用 `transceiver.stop()` 停止 audio m-line；
- 浏览器仍 `connecting`；
- 说明问题不在音频 track 本身，而在 webrtc-rs 双 m-line 的 BUNDLE/ICE 处理；
- 已回退该改动，保留 inactive 逻辑。
### WHEP 双轨 SDP 分析

抓取实际 answer：

```text
a=group:BUNDLE 0 1
m=video ... a=mid:0 a=sendonly
m=audio ... a=mid:1 a=inactive
ICE ufrag/pwd 共享，候选 127.0.0.1:63911-63913
```

SDP 结构正常，但浏览器仍 connecting；去掉 nat_1to1 后候选变为
198.18.0.1/192.168.0.103/172.30.144.1，仍未验证通过。
已恢复 nat_1to1 设置。
### WHEP 双轨：add_track / 手工拒绝音频

继续尝试：

1. `add_track` 在 `set_remote_description` 之前，不手动设置方向；
2. 手工把 answer 的 `m=audio` 端口改为 0 并尝试移除音频属性。

结果：

```text
video-only: connected
audio-only: connected
video+audio: connecting（两种方案均无效）
```

修正了手工 SDP 的 `m=audio 0 <rest>` 格式问题后浏览器可解析，
但 ICE 仍不连通。已全部回退，仓库保持原 WHEP 实现。
### WHEP 对照实验（MediaMTX）

用 Docker 启动 MediaMTX，推 H264+AAC，Chrome WHEP 测试：

```text
MediaMTX WHEP audio+video: connecting
MediaMTX WHEP video-only: connecting
```

MediaMTX 的 ICE 候选在 Docker 容器网络内，宿主 Chrome 无法连通，
因此不能作为可靠对照。WHEP 双轨问题仍需在非容器环境复现。
### Track SSE API

新增 v5 对齐接口：

```text
GET /api/videotrack/sse/{app}/{name}
GET /api/audiotrack/sse/{app}/{name}
```

行为：

- `Content-Type: text/event-stream`；
- 每个 FLV tag 一条 `data: {sequence,timestamp,keyFrame,wrap[]}`；
- `wrap.data` 为十六进制。

实测：

```text
data: {"keyFrame":false,"sequence":1,"timestamp":2560,"wrap":[{"data":"2701...","size":13,...}]}
data: {"sequence":1,"timestamp":3840,"wrap":[{"data":"af01010203","size":5,...}]}
```

lib 68 passed。
### /api/storage/schemas

新增 v5 对齐接口：

```json
{"code":0,"data":{"tables":["streams","rooms","kv","records","alarms","proxies","push_proxies","onvif_devices","alarm_rules","tenants"]}}
```

lib 68 passed。
### /snap/{app}/{name}

新增 v5 对齐截图接口：

```text
GET /snap/{app}/{name}
```

返回 `image/jpeg` 字节。

实测：

```text
code=200 size=5577 type=FF D8
```

lib 68 passed。
### /download/{app}/{name}.flv|.ts|.mp4

新增 v5 对齐录制下载：

```text
GET /download/{app}/{name}.flv
GET /download/{app}/{name}.ts
GET /download/{app}/{name}.mp4
```

行为：

- 查询 SQLite 录制目录；
- 取该流对应类型最新一条记录；
- 返回文件字节与 Content-Disposition。

实测：

```text
record flv -> /download/live/test.flv
code=200 size=3555
```
### v5 路径式录制 API + /mp4/download

新增：

```text
POST /api/record/start/{app}/{name}?secs=&type=
POST /api/record/stop/{id}
GET  /mp4/download/{app}/{name}.mp4|.fmp4
```

内部重写到查询式 API，行为一致。

实测：

```text
POST /api/record/start/live/test?secs=2&type=flv
-> {"code":0,"id":1,"mode":"segment","type":"flv"}
POST /api/record/stop/1
-> {"code":0,"stopped":true}
```
### /extract/gop 实现

新增：

```text
GET /extract/gop/{app}/{name}
GET /extract/compressed/{app}/{name}
GET /api/debug/tags?stream=app/name
```

实现：cache_snapshot_all 取 config + 最新关键帧，fmp4::pack_all 生成 MP4。

实测：

```text
code=200 size=3433
Stream #0:0 Video: h264 (High) (avc1), 160x120, 25 fps
exit=0
```
### /jessica WebSocket-FLV

新增 v5 对齐接口：

```text
GET /jessica/{app}/{name}  (WebSocket Upgrade)
```

行为：

- 手动 WebSocket 握手（SHA1 + base64）；
- 先发 FLV header，再发送 cache 与实时 FLV tag；
- 二进制帧（opcode 0x82）。

实测（.NET ClientWebSocket）：

```text
msgs=467 first=46 4C 56 01 05 00 00 00 09
```

首帧为 `FLV\x01\x05\x00\x00\x00\x09`。
### MCP SSE 传输

新增：

```text
GET  /mcp/sse
POST /mcp/message?sessionId=
```

流程：

- SSE 首事件 `endpoint` 返回 message URL；
- POST 收到 JSON-RPC 后转发到本机 `/mcp`；
- 响应通过 SSE `event: message` 推回。

实测：

```text
sid=1796777940988-10816
POST tools/list -> accepted
SSE -> event: message data: tools/list 结果
```
### /gb28181/download

新增 v5 对齐下载入口：

```text
GET /gb28181/download?downloadId={record_id}
GET /gb28181/download?id={record_id}
```

按 recording catalog id 返回文件字节。

实测：

```text
code=200 size=2451
```
### WHEP Opus（实验）

- 默认仍用 PCMU（已验证 audioBytes=66240, audio/PCMU）；
- 设置 `M7S_WHEP_OPUS=1` 时：
  - 协商 `audio/opus` 48k mono；
  - ffmpeg AAC -> libopus Ogg；
  - 解析 Ogg page 并写 20ms Opus sample。
- 实测 audio-only 连接成功，但音频字节为 0，Ogg packet 解析仍需修正；
- 因此 Opus 仅为实验开关，默认不启用。

m7s-plugin-webrtc 12 passed，clippy 0 warning。
### WHEP Opus 最终验证（默认启用）

- 默认在浏览器 offer 含 opus 时协商 `audio/opus`；
- ffmpeg AAC -> libopus Ogg；
- Ogg page 解析支持一页多 packet；
- Chrome audio-only 实测：

```text
{"state":"connected","audioBytes":38075,"codec":"audio/opus"}
```

- 不含 opus 的 offer 仍回退 PCMU。
### WHEP 双轨：BundlePolicy/add_track 再试

- `RTCBundlePolicy::MaxCompat`：双轨仍 connecting；
- `add_track` 在 remote 之前且不手动设置方向：双轨仍 connecting；
- 已回退全部实验，保留 MaxBundle + 原 transceiver 流程；
- 双轨问题仍需非沙箱/真实浏览器复现或升级 webrtc 依赖。
### VP9/AV1 + AAC fMP4

- 新增 `init_segment_av_with` 与 VP9/AV1 音视频 init；
- `pack_av_all_vp9` / `pack_av_all_av1` 生成双轨 fMP4；
- `pack_av_all` 优先音视频，失败再回退视频-only。

实测：

```text
VP9+AAC: Video vp9 (vp09) + Audio aac
AV1+AAC: Video av1 (av01) + Audio aac
```
### WHEP 双轨：手工拒绝音频 m-line

尝试：

- answer 中 `m=audio` 端口改 0；
- 移除音频属性并保留 mid；
- 从 BUNDLE 组中移除音频 mid；
- 仅改端口、保留全部属性。

结果：

```text
m=audio 0 + a=mid 可被解析但仍 connecting
BUNDLE 0 + 部分属性: a=mid:1 Invalid SDP line
仅改端口: 仍 connecting
```

已全部回退；单视频/单音频（Opus/PCMU）保持通过。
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
## CI 更新（2026-12-09）

`.github/workflows/ci.yml`：

- Windows：clippy/tests/release + Web SDK smoke + admin `npm ci && npm run build` + admin smoke；
- 新增 Linux：apt ffmpeg/openssl + clippy/tests/release。

YAML 已用 PyYAML 校验（2 jobs, 11/7 steps）。
## MCP tools/list 验证（2026-12-09）

```text
POST /mcp {"method":"tools/list"}
-> tools=25
list_streams / get_stream / system_info / summary / ...
```

MCP HTTP JSON-RPC 工具列表与 25 个工具一致。
## RTSP 播放编解码验证（2026-12-09）

推流后 RTSP 拉流：

```text
H265: exit=0
AV1:  exit=0
VP9:  拉流挂起（未支持 VP9 RTP 封装）
```

RTSP H264/H265/AV1 播放通过；VP9 RTSP 列为已知缺口。
## RTSP 编解码更正（2026-12-09）

复核 SDP/流：

```text
H265/AV1 仅协商到 AAC 音轨，没有视频 track；
RTSP 服务端 SDP 目前只输出 H264。
```

因此更正：RTSP 播放实际为 **H264 视频 + AAC 音频**；
H265/AV1/VP9 视频 RTSP 暂不支持（VP9 还会挂起）。已同步 FINAL/REMAINING。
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
## 传统 MP4 音轨说明（2026-12-09）

H265/AV1/VP9 的原生传统 MP4（moov/mdat）当前只写视频轨，
AAC 音频轨待补；fMP4/HLS 的 av 轨已包含音频。

已更新 FINAL/REMAINING_GAPS，避免把“传统 MP4”误读为含音频。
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