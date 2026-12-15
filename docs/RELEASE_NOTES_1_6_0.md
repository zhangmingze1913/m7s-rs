# m7s-rs v1.6.0 Release Notes

发布日期：2026-12-15。

本版本继续对照 Monibuca v6 文档补齐剩余 REST/config 端点，并做全量回归。

## 新增功能

### 代理管理（`/v6/api/proxies/*`）

- `GET/POST /v6/api/proxies/pull`、`GET/PUT/DELETE /v6/api/proxies/pull/{id}`；
- `GET/POST /v6/api/proxies/push`、`GET/PUT/DELETE /v6/api/proxies/push/{id}`；
- `POST /v6/api/proxies/{pull|push}/{id}/start|stop|enable|disable`；
- 字段：`name`、`pull_url`/`push_url`（兼容 `url`）、`stream_path`（兼容 `stream`）、
  `pull_on_start`/`push_on_start`、`enabled`、`record`、`idle_secs`；
- 映射到已有 `pull_proxy` / `push_proxy` 任务；删除返回 204；写操作要求 admin。

### 任务树（`/v6/api/tasks/*`）

- `GET /v6/api/tasks/tree`：streams、pull/push proxies、transcodes、stress、统一 tasks 列表；
- `POST /v6/api/tasks/{id}/stop|restart`：
  - `pull:<id>`、`push:<id>`、`stream:<app>/<name>`、或数字代理 id；
  - stream 任务不支持 restart（400），stop 移除流；
  - 未知任务返回 404 problem+json。

### 别名启停

- `POST /v6/api/aliases/{alias}/enable|disable`（disable 暂存并移除别名，enable 恢复）。

### 配置页

- `GET /config/page`、`GET /config/page/{plugin}`：只读 HTML（配置节导航 + JSON 视图），
  修改仍通过 `PUT /config/{plugin}`。

## 文档与验证

- 更新 `docs/MONIBUCA_V6_HANDS_ON_2026-12-15.md`、`README.md`、`docs/PROTOCOL_MATRIX.md`；
- `tests/http_v6.rs` 覆盖代理 CRUD/启停、任务树 stop/restart、别名 enable/disable、配置页；
- Kiri 实测 `tools/v6_api_e2e_kiri.sh` 全部通过（user_version=1.6.0）：
  - 代理创建/列表/启动（active_id=1、status=running）/任务树/停止/重启/删除 204；
  - 别名 disable→隐藏、enable→恢复、删除 200；
  - `/config/page/hls` 返回 1280 字节 HTML 且包含 `segment_secs`；
  - 流删除 204 后 `/v6/api/streams` total=0；
- 全量测试 **372 passed**；release gate READY；
- 100 推 + 100 拉、1K/5K/10K 回归通过（数据面未改动）。

## 已知限制

- 代理元数据（name/on_start/enabled）为运行时注册表；重启后依赖 `pull_proxy`/`push_proxy`
  既有 DB restore（不保留 v6 名称/开关）；
- 未实现 JT1078、官方 Admin/三级上报大盘、ZEGO/Agora 适配层；
- v6 官方同样未提供 stream pause/resume/踢订阅者 HTTP（本仓库保留自身 v5 兼容接口）；
- `tcpdump` 仍为唯一 501；GB28181/ONVIF 真机、VLC/Safari、物理故障注入未覆盖。
