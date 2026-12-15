# Monibuca v6 上手实测与差异复盘（2026-12-15）

## 1. 网页阅读范围

- 快速开始：`/guides/introduction/`、`/guides/installation/`、`/guides/download/`、
  `/guides/quickstart/`、`/guides/configuration/`、`/guides/ports-and-firewall/`、
  `/guides/stress/`、`/guides/license-and-editions/`；
- 迁移与选型：`/guides/migration-from-agora-zego/`、`/guides/streaming-server-selection/`；
- 核心概念：architecture / ringbuffer / dispatcher / plugin-system / stream-management / monitoring；
- 协议与插件总览、API：`/api/http-api/`、`/api/stream/`、`/api/config/`、`/api/components/`、`/api/web-sdk-adapters/`；
- 进阶：performance / authentication / cluster。

关键信息：v6 闭源 Rust 引擎，30 静态插件（含 Room/GB28181/JT1078/Cluster 等），
YAML + DB + Env + Runtime 配置，`/v6/api/` REST、`/config/` 配置框架、Admin/Web SDK/独立 stress。

## 2. 执行网页步骤（Kiri Alpine，4 vCPU / 10 GB）

### 2.1 下载

- 官方文档的正式版 URL（`download.m7s.live/bin/monibuca_v6_linux_amd64.tar.gz`）当前返回 **404**；
- `https://monibuca.com/install.sh` 返回 **404**（文档步骤已过期）；
- **Beta 包可用**：`https://download.m7s.live/beta/monibuca_v6_linux_amd64.tar.gz`（26.1 MB）；
- 解压得到 `monibuca_linux_amd64`（64.7 MB），`--version` → **monibuca 6.0.0**，构建时间 2026-09-21。

### 2.2 启动与端口（默认配置）

无配置文件启动日志：

```text
No configuration file found, using defaults
Edition: free (max connections: unlimited, max rooms: unlimited, cluster: true)
Stream dispatcher pool: 4 workers (auto (CPU cores))
Registered 30 static plugins
Opening database: sqlite:m7s.db?mode=rwc
HTTP 0.0.0.0:8180 | RTMP 0.0.0.0:1935 | RTSP 0.0.0.0:8554
SRT 0.0.0.0:6000 | WebTransport 0.0.0.0:4433 | Cluster QUIC 0.0.0.0:8002
GB28181 SIP 127.0.0.1:5060 | JT1078 0.0.0.0:12051/12052
```

- `/health` → **404**；`/api/summary` 返回扁平结构（`streamCount`/`pushCount`/`memory`/`netWork` 等）；
- `/v6/api/streams` 返回 `{"data":[],"meta":{...}}`；
- `/config/` 返回 `count:28` 与 `global` 配置（其中 `global.http.max_connections = 1000`）；
- `/api/plugins` 返回插件数组（含 `pushAddr`/`playAddr`）。

### 2.3 推流与播放

- ffmpeg 推 H.264 320x240@15fps + AAC 到 `rtmp://127.0.0.1:1935/live/test` 成功；
- `/v6/api/streams` 详情：`path=live/test`、`video_track.codec=H264`、`audio_track.codec=AAC`；
- FLV：`/flv/live/test.flv` → 200 持续流；`/live/test.flv` → 404；
- HLS：`/hls/live/test/index.m3u8` 首次请求触发 lazy remuxer；等待 ≥12 s 后返回
  `#EXT-X-TARGETDURATION:7`、`#EXTINF:6.000, 0.ts`（3 s/8 s 超时会因等待首个 6 s 分片而超时）；
- RTSP：`rtsp://127.0.0.1:8554/live/test` ffmpeg TCP 解码 30 帧通过；
- `admin.zip`（12.3 MB）可下载并解压；启动日志显示 `Loaded ZIP archive: admin.zip (379 files)`、
  `Static UI 'admin' registered`；快速探测 `GET /admin` 返回 404（未进一步验证前端路由/尾斜杠）。

### 2.4 性能实测（Kiri，冻结 k3s，同机同压测工具）

压测工具：m7s-rs 仓库的 `examples/rtmp_push_load` 与 `examples/flv_pull_load`（独立客户端进程）。

| 场景 | Monibuca v6.0.0（默认 30 插件） | m7s-rs v1.4/v1.5 |
|---|---|---|
| 空闲 RSS / fd | 101 MB / 105 | 约 14–27 MB（按配置/流数） |
| 100 推 + 100 拉 | CPU 852 ticks、RSS 峰值 457 MB、100/100、max 15 ms | CPU 284–299 ticks、RSS 149 MB、100/100、max 23–26 ms |
| 1,000 观众 | 1000/1000、CPU 2901 ticks、RSS 560 MB、max 104 ms | 1000/1000、CPU 141 ticks、RSS 22 MB、max 88 ms |
| 5,000 观众 | 请求 5000、`headers=1000`、bytes≈1.05 GB（默认 `http.max_connections=1000` 限制） | 5000/5000、0 failed、CPU 564 ticks、RSS 26 MB、max 320 ms |
| 10,000 观众 | 默认配置未测（受 1000 HTTP 连接上限影响） | 10000/10000、0 错误、CPU 1067 ticks、峰值 RSS 101 MB、max 834 ms |

说明：v6 默认启用 30 个插件并包含 Admin/监控/房间/JT1078 等，空闲内存与连接上限不同；
以上是**默认配置实测**，不是同配置调优后的极限对比。v6 的 5K 结果 `headers=1000` 与
`max_connections=1000` 一致；提高该配置后可继续压测。官网“10K+ 订阅 / ~100ns 写”为官方口径，
本次未对闭源二进制调优复现。

### 2.5 v1.5.0 v6 REST / `/config/` 实测（Kiri release 二进制）

```text
GET /v6/api/streams?page=1&per_page=5
  -> {"data":[{"path":"live/src0","video_track":{"codec":"H264"},"audio_track":{"codec":"AAC"},
               "state":1,"start_time_ms":...}],"meta":{"page":1,"per_page":5,"total":1}}
GET /v6/api/streams/live/src0               -> 详情（200）
GET /v6/api/streams/live/src0/tracks/video  -> {"codec":"H264","is_ready":true,...}
GET /v6/api/streams/live/src0/subscribers   -> {"data":[],"meta":{"total":0}}
GET /v6/api/system/info|summary|health      -> 200
GET /v6/api/plugins                         -> v6 字段 {name,version,description,disabled,pushAddr,playAddr}
GET /v6/api/streams/secret?stream_path=live/src0&type=publish -> secret/expire
GET /config/                                -> count=13（本仓库配置节） + global
GET /config/hls                             -> segment_secs=4
PUT /config/hls {"segment_secs":2}          -> applied:true；/tmp 配置文件写入 segment_secs = 2
PUT/GET/DELETE /v6/api/aliases              -> 200；DELETE /v6/api/streams/live/src0 -> 204
DELETE 后 /v6/api/streams total=0
```

脚本：`tools/v6_api_e2e_kiri.sh`；单元/集成测试：`tests/http_v6.rs`。

## 3. 差异复盘与 v1.5.0 实施

### 3.1 已实施

1. **v6 REST API 兼容层**（`src/http_v6.rs`）：
   - `GET /v6/api/streams?page=&per_page=`（`{data,meta}`）；
   - `GET/DELETE /v6/api/streams/{streamPath}`（DELETE 204、404 problem+json）；
   - `GET /v6/api/streams/{path}/subscribers`、`/tracks/video|audio`；
   - `GET /v6/api/streams/secret`（`stream_path/type/expire/plugin`）；
   - `GET /v6/api/system/info|summary|health`；
   - `GET /v6/api/plugins`（v6 字段：`name/version/description/disabled/pushAddr/playAddr`）；
   - `GET/PUT/DELETE /v6/api/aliases`；
   - 未覆盖路径继续回退到原 `/v6/api` → `/api` 别名，保持 v5/Apifox 兼容。
2. **`/config/` 配置框架**（读写）：
   - `GET /config/`、`/config/global`、`/config/{plugin}`、`/config/schema/{plugin}`、
     `/config/debug`、`/config/debug/{plugin}`；
   - `POST /config/validate`、`POST /config/reset/{plugin}`；
   - `PUT /config/{plugin}`（合并 → 反序列化校验 → 保存 → 热重载 HLS/运行时配置 + 审计）；
   - 鉴权：`/config*` 纳入管理面 auth gate，写操作要求 admin。
3. **v6 对齐细节**：流详情 codec 大写（`H264`/`AAC`）；时间戳 `start_time_ms`；
   404 使用 problem+json；分页默认 20、上限 200。

### 3.1.1 v1.6.0 追加（按 v6 文档补齐剩余端点）

- 代理：`GET/POST /v6/api/proxies/pull|push`、`GET/PUT/DELETE /v6/api/proxies/pull|push/{id}`、
  `POST .../{id}/start|stop|enable|disable`；映射到已有 `pull_proxy`/`push_proxy` 任务；
- 任务树：`GET /v6/api/tasks/tree`（streams/proxies/transcodes/stress/tasks）；
  `POST /v6/api/tasks/{id}/stop|restart`，支持 `pull:<id>`、`push:<id>`、`stream:<app>/<name>` 与数字代理 id；
- 别名：`POST /v6/api/aliases/{alias}/enable|disable`；
- 配置页：`GET /config/page`、`GET /config/page/{plugin}`（只读 HTML，修改用 `PUT /config/{plugin}`）；
- 测试扩展：`tests/http_v6.rs` 覆盖代理 CRUD/启停、任务树 stop/restart、别名启停、配置页。

### 3.2 仍存在的差异

| 项目 | Monibuca v6 | m7s-rs v1.5.0 | 决策 |
|---|---|---|---|
| 插件数量/内容 | 30 静态插件（含 JT1078、Room/Live/Meeting 全量 UI） | 31 workspace crate（无 JT1078；Room 为 API 子集） | 不复制闭源；JT1078 暂不实现 |
| Admin / 监控大盘 / Demo | 官方 admin.zip + 5 个 Demo + 三级上报 | 内置 Admin/播放器/SDK、`/metrics`、告警/SSE | 保留轻量实现 |
| 配置存储 | YAML + DB + Env + Runtime + Schema UI | TOML + Env + reload；`/config/` 兼容层 | 不引入 YAML/DB 重构 |
| `/config/page` HTML | 有配置页 | v1.6.0 提供只读 HTML 配置页 | 修改走 `PUT /config/{plugin}` |
| `/v6/api/proxies/*`、`/v6/api/tasks/*` | 有 | v1.6.0 实现（映射 `pull_proxy`/`push_proxy` + 任务树） | 高级调度/持久化策略不同 |
| 压测工具 | 独立 `stress` CLI/Web 控制台 | `examples/*` + `/stress/api/*` | 已满足冒烟；无 Web 控制台 |
| HTTP 连接上限 | 默认 `max_connections=1000` | 默认不设该上限（`M7S_MAX_CONNECTIONS` 可选） | 保持高并发默认 |
| HLS | 首请求 lazy remuxer、6 s 分片、`0.ts` | 4 s 分片、`seg-N.ts`、keyframe 对齐 | 命名/时长不同，协议兼容 |
| 诊断接口 | `/health` 404；`/api/summary` 扁平 | `/health` 200；`/api/summary` 旧信封 + v6 summary | 增量兼容，不破坏旧客户端 |
| tcpdump | 内置（需权限） | 501 | 保留 501 与宿主机方案 |
| ZEGO/Agora 适配层 | 有 | 无 | 不在当前目标 |
| GB28181/ONVIF 真机 | 商业验证 | 未联调 | 已公开限制 |

## 4. 结论

- 官网步骤已实际执行：beta 二进制下载、默认启动、API/配置/插件探测、RTMP→FLV/HLS/RTSP、admin.zip；
- 性能实测显示 m7s-rs 在 100 推+100 拉、1K/5K/10K 场景下资源占用显著低于 v6 默认 30 插件配置，
  但 v6 默认连接上限/插件能力不同，不能简单等同“引擎极限对比”；
- v1.5.0 补齐了 v6 REST 与 `/config/` 兼容层，保留原 v5/Apifox 行为；
- 仍剩 `tcpdump` 1 个 501 与 Admin/监控大盘、JT1078、真机/前端类差距，均已记录决策。
