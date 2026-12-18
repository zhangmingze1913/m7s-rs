# Monibuca v5 / v6 兼容矩阵（2026-12-16，v1.7.0）

m7s-rs 是独立的 MIT 实现；为了便于从 Monibuca v5 迁移以及对接 v6 管理面，
同时提供两套 HTTP 表面。两者都保留，互不破坏。

## 1. 表面总览

| 表面 | 前缀 | 响应风格 | 主要消费者 |
|---|---|---|---|
| v5 兼容 / Apifox | `/api/*` | `{code, message, data}` | 既有脚本、Apifox 125 接口 |
| v6 REST（新增） | `/v6/api/*` | REST 资源 / `{data, meta}` / problem+json | v6 客户端、Admin |
| 配置框架（新增） | `/config/*` | `{code, data}` | 配置 UI / 自动化 |
| 集群 | `/cluster/api/*` | 既有 v5 风格 | 集群运维 |
| 原生协议 | `/flv/*`、`/hls/*`、`/rtmp`、`:8554`、`:6000` 等 | — | 播放器/采集端 |

v6 中未实现的路径会回退到原 `/v6/api` → `/api` 别名；其余走 404/501（见
[API_UNSUPPORTED_2026-12-13.md](API_UNSUPPORTED_2026-12-13.md)）。

## 2. v6 REST 已实现

### 流

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/v6/api/streams?page=&per_page=` | 分页；`{data,meta:{page,per_page,total}}`；codec 大写 `H264/AAC` |
| GET | `/v6/api/streams/{streamPath}` | 详情；`%2F` 编码支持 |
| DELETE | `/v6/api/streams/{streamPath}` | 删除流，返回 204 |
| GET | `/v6/api/streams/{path}/subscribers` | 订阅者列表 |
| GET | `/v6/api/streams/{path}/tracks/video\|audio` | Track 快照 |
| GET | `/v6/api/streams/secret?stream_path=&type=&expire=&plugin=` | 推/拉签名 |

### 代理 / 任务 / 别名

| 方法 | 路径 | 说明 |
|---|---|---|
| GET/POST | `/v6/api/proxies/pull`、`/v6/api/proxies/push` | 列表/创建 |
| GET/PUT/DELETE | `/v6/api/proxies/{pull\|push}/{id}` | 详情/更新/删除（204） |
| POST | `/v6/api/proxies/{pull\|push}/{id}/start\|stop\|enable\|disable` | 生命周期 |
| GET | `/v6/api/tasks/tree` | streams / proxies / transcodes / stress / tasks |
| POST | `/v6/api/tasks/{id}/stop\|restart` | `pull:<id>`、`push:<id>`、`stream:<app>/<name>`、数字代理 id |
| GET/PUT | `/v6/api/aliases`、`/v6/api/aliases/{alias}` | 列表 / 创建 / 删除 |
| POST | `/v6/api/aliases/{alias}/enable\|disable` | 启停 |

### 系统

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/v6/api/system/info` | 名称/版本/OS/arch/pid |
| GET | `/v6/api/system/summary` | 扁平摘要（streamCount/pushCount/subscribeCount/memory/...） |
| GET | `/v6/api/system/health` | 健康检查 |
| GET | `/v6/api/plugins` | 插件数组（name/version/description/disabled/pushAddr/playAddr） |

### v6 快速上手路由

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/webrtc/whip?app=live&stream=test` | 8180 入口，按 `[webrtc] whip_bind`（默认 8082）转发到 `/whip/live/test` |
| POST | `/webrtc/whep?app=live&stream=test` | 8180 入口，按 `[webrtc] whep_bind`（默认 8081）转发到 `/whep/live/test` |
| POST | `/webrtc/whip/{app}/{name}`、`/webrtc/whep/{app}/{name}` | 路径形式；另保留 `/webrtc/push|pull/{app}/{name}` |

测试：`tests/webrtc_compat.rs`（dummy upstream 验证目标路径、请求转发、小写 `content-length`
分段写入与 SDP 候选完整性）；Kiri 实机 `tools/webrtc_v6_proxy_e2e_kiri.sh`
（ffmpeg WHIP 建流、Chromium WHEP 连接并收包）。

## 3. `/config/` 配置框架

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/config/` | 配置节列表 + global |
| GET | `/config/global` | 当前完整配置（secrets 掩码） |
| GET | `/config/{plugin}` | 节配置（`mp4`→record、`global`→server 映射） |
| GET | `/config/schema/{plugin}` | JSON Schema 片段 |
| POST | `/config/validate` | 结构校验（`{plugin,config}`） |
| POST | `/config/reset/{plugin}` | 该节恢复默认并保存 |
| PUT | `/config/{plugin}` | 增量合并 → 校验 → 保存 → 热重载 → 审计 |
| GET | `/config/debug`、`/config/debug/{plugin}` | 配置来源概览 |
| GET | `/config/page`、`/config/page/{plugin}` | 只读 HTML 配置页 |

插件名映射：`global`/`server`/`http` → `[server]`；`mp4`/`record` → `[record]`；
其余同名节（`rtmp/rtsp/srt/webrtc/webtransport/hls/gb28181/cluster/tls/auth`）。

## 4. v5 / Apifox 能力

保留原有的 125 路由覆盖（见 [APIFOX_API_EVALUATION_2026-12-13.md](APIFOX_API_EVALUATION_2026-12-13.md)），
包括流管理、录制、代理、GB28181 管理、SNMP/告警、插件、鉴权、房间/直播/会议/客服等。
`/debug/api/tcpdump` 已实现（需主机 `tcpdump` 与 admin/抓包权限；二进制缺失时返回 501 并提示安装或
`M7S_TCPDUMP`）。

## 5. 与 Monibuca v6 的已知差异

| 项目 | Monibuca v6 | m7s-rs v1.7.0 |
|---|---|---|
| 插件 | 30 静态插件（含 JT1078、完整 Room/Live/Meeting UI） | 31 crate；无 JT1078；Room 为 API 子集 |
| 配置存储 | YAML + DB + Env + Runtime | TOML + Env + reload（`/config/` 写回 TOML） |
| 代理元数据 | 完整持久化/开关/名称 | 运行时注册表；重启按既有 DB restore |
| 压测 | 独立 stress CLI/Web | `examples/*` + `/stress/api/*` |
| Admin/监控 | 官方 Admin + 三级上报 + 大盘 | 内置 Admin/播放器/SDK、`/metrics`、告警/SSE |
| HTTP 连接默认上限 | 1000（`global.http.max_connections`） | 不设默认上限；`M7S_MAX_CONNECTIONS` 可选 |
| 诊断 | `/health` 404、`/api/summary` 扁平 | `/health` 200、`/api/summary` 旧信封 + v6 summary |
| tcpdump | 内置（需主机 tcpdump + admin/CAP_NET_RAW；缺失返回 501） | 有界抓包（pcap/json） |
| ZEGO/Agora 适配 | 有 | 无 |

## 6. 参考

- [MONIBUCA_V6_HANDS_ON_2026-12-15.md](MONIBUCA_V6_HANDS_ON_2026-12-15.md)（官方 beta 实测/对照）
- [API_UNSUPPORTED_2026-12-13.md](API_UNSUPPORTED_2026-12-13.md)
- `tests/http_v6.rs`、`tests/stress_api.rs`、`tests/rtp_ps.rs`
