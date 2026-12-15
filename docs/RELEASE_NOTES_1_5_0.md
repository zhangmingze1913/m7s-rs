# m7s-rs v1.5.0 Release Notes

发布日期：2026-12-15。

本版本完整执行 Monibuca v6 官网步骤（beta 二进制/默认启动/推送播放/API/配置，
含与 m7s-rs 同机性能对照），并补齐 v6 REST 与 `/config/` 配置框架兼容层。

## 新增功能

### v6 REST API（`src/http_v6.rs`）

| 接口 | 说明 |
|---|---|
| `GET /v6/api/streams?page=&per_page=` | 分页 `{data:[...],meta:{page,per_page,total}}`；codec 大写 `H264/AAC` |
| `GET /v6/api/streams/{streamPath}` | 流详情；支持 `%2F` 编码 |
| `DELETE /v6/api/streams/{streamPath}` | 停止/卸载流，返回 `204`；不存在返回 problem+json 404 |
| `GET /v6/api/streams/{path}/subscribers` | 订阅者列表 |
| `GET /v6/api/streams/{path}/tracks/video|audio` | Track 快照 |
| `GET /v6/api/streams/secret?stream_path=&type=&expire=&plugin=` | 推/拉流签名 |
| `GET /v6/api/system/info|summary|health` | 系统信息/扁平摘要/健康检查 |
| `GET /v6/api/plugins` | 插件列表（v6 字段） |
| `GET/PUT/DELETE /v6/api/aliases` | 别名列表/创建/删除 |

未实现的 v6 路径继续回退到原 `/v6/api` → `/api` 别名，保持 v5/Apifox 兼容。

### `/config/` 配置框架

- `GET /config/`、`/config/global`、`/config/{plugin}`；
- `GET /config/schema/{plugin}`（基于既有 Schema）；
- `POST /config/validate`、`POST /config/reset/{plugin}`；
- `GET /config/debug`、`/config/debug/{plugin}`；
- `PUT /config/{plugin}`：增量合并 → 反序列化校验 → 保存 → HLS/运行时配置热重载 → 审计；
- `/config*` 纳入管理面鉴权，写操作要求 admin。

## 官方 v6 实测与差异复盘

新增 [MONIBUCA_V6_HANDS_ON_2026-12-15.md](MONIBUCA_V6_HANDS_ON_2026-12-15.md)：

- 官网正式版下载 URL 与 `install.sh` 当前 404；**beta 包可用**（`monibuca 6.0.0`，64.7 MB）；
- 默认启动：30 静态插件、Dispatcher 4 workers、SQLite、HTTP8180/RTMP1935/RTSP8554/SRT6000/
  WebTransport4433/QUIC8002/GB SIP5060/JT1078 12051-12052；
- 实测 RTMP→FLV、RTMP→HLS（6 s 分片）、RTMP→RTSP（30 帧）；`/config/` count=28；
- 同机对照（Kiri，冻结 k3s，同压测工具）：
  - 100 推 + 100 拉：v6 CPU 852 ticks / RSS 峰值 457 MB；m7s-rs CPU 284–299 / RSS 149 MB；
  - 1K：v6 CPU 2901 / RSS 560 MB；m7s-rs CPU 141 / RSS 22 MB；
  - 5K：v6 默认 `http.max_connections=1000`，仅 1000 完成响应头；m7s-rs 5000/5000；
  - 10K：v6 默认未测；m7s-rs 10000/10000、最大建连 834 ms、CPU 1067 ticks、峰值 RSS 101 MB；
- v6 默认启用 30 插件，且连接上限/插件能力不同，以上为默认配置实测而非引擎极限对比。

## 验证

- 全量测试 **372 passed**；
- v6 REST/config 实测脚本 `tools/v6_api_e2e_kiri.sh` 全部通过（流列表/详情/删除204/
  别名/config PUT 持久化/secret/system/plugins）；
- 100 推 + 100 拉、1K/5K/10K 性能回归通过，数据面未改动；
- release gate READY。

## 已知限制

- `tcpdump` 仍为 501；
- `/config/page` HTML 配置页未实现（JSON API 可用；Admin/Web 前端可接入）；
- 无 JT1078、无官方 Admin/三级上报大盘、无 ZEGO/Agora 适配层；
- `/v6/api/proxies/*`、`/v6/api/tasks/*` 等高级 v6 端点未逐一实现（回退到旧 `/api` 或 404）；
- GB28181/ONVIF 真机、VLC/Safari、物理故障注入未覆盖。
