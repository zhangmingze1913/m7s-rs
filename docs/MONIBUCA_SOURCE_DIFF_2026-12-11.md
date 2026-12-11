# Monibuca v5 源码 → m7s-rs 差异复核（2026-12-11）

## 0. 源码与版本

| 侧 | 路径 | 版本 |
|---|---|---|
| Monibuca v5（Go） | `C:\Users\Administrator\Documents\deepseek-harness\default-workspace\monibuca` | `3c33109e34209c3ed4925c617d6b290b100185fc`（`m7s.live/v5`, go 1.24），517 个 `.go` 文件 |
| m7s-rs | `C:\Users\Administrator\Documents\deepseek-harness\default-workspace\m7s-rs` | v0.6.39（本轮提交） |

本轮按源码目录逐个读取，不复用旧文档中已过时的“缺失”结论。行号可能随上游提交变化，以下引用只对应上述 commit。

## 1. 从源码确认并补齐的差异

### 1.1 Auth：Logout / UserInfo

Monibuca 源码：

- `pb/auth.proto` 的 `Logout`、`GetUserInfo`，网关路由 `/api/auth/logout`、`/api/auth/userinfo`；
- `pkg/auth` 维护 JWT 用户上下文。

m7s-rs 此前只有 `POST /api/login`。本轮新增：

- `POST /api/auth/logout` → `{"code":0,"message":"logged out"}`（JWT 无状态撤销，客户端丢弃 token）；
- `GET /api/auth/userinfo` → 返回当前 `caller`/`role`（admin/tenant/api-token/guest）。

### 1.2 Crontab 录像计划\n\n源码：`plugin/crontab/crontab.go`、`api.go`、`recordplan.go`、`recordplanstream.go`。\n\n本轮新增：\n\n- 168-bit 计划串（7 天 ×24 小时）校验与按小时位判断；\n- Plan / PlanStream 内存注册表；\n- HTTP：`/plan/api/{list,add,update,delete}`、`/planstream/api/{list,add,delete}`；\n- 30s 调度器：按当前本地小时位启动/停止录制；\n- `Recorder` trait 与主程序 `PlanRecorder` 接入 `start_flv/start_mp4box/start_hls/start_fmp4` 及 stop；\n- 测试：`tests/record_plan.rs`、插件内计划位校验。\n\n仍待补：数据库持久化、重试 watcher、跨重启恢复。\n\n### 1.4 Room 专用 WS\n\n源码：`plugin/room/index.go`。\n\n本轮新增：\n\n- `GET /room/{roomId}/{userId}` WebSocket；\n- `joined` 下发 `room:user:uuid` token 与 userList；\n- `userjoin` / `msg` / `userleave` 广播；\n- `ping`→`pong`；\n- `M7S_ROOM_PASSWORDS=room=pass,...` 私有房密码；\n- 测试 `tests/room_ws.rs`（两个客户端加入、消息、心跳）。\n\n仍待补：外部 Verify URL、房间发布 token 绑定、Size 限制。\n\n### 1.6 ONVIF V6 API 别名\n\n源码：`plugin/onvif/api.go`（`API_list/adddevice/deldevice/status/capability/imageProfile/ptzPreset/...`）。\n\n本轮新增：\n\n- `/onvif/api/list|adddevice|deldevice|status|capability`；\n- `/onvif/api/ptzPreset|setPtzPreset|gotoPtzPreset|removePtzPreset` 通过 ONVIF SOAP；\n- `pull/close/ptz` 307 到现有 `/api/onvif/*` 实现；\n- `imageProfile` 307 到 `profiles`；\n- 测试 `tests/onvif_api.rs`。\n\n仍待补：Imaging SOAP、能力缓存、设备状态持久化。\n\n### 1.5 Snap 水印/批量\n\n源码：`plugin/snap/api.go:52` `snap()`、watermark 包、batchSnap。\n\n本轮新增：\n\n- `src/snap.rs`：JPEG 抓帧后绘制 5×7 位图水印（数字/时间戳字符），支持缩放；\n- `GET /api/snapshot?stream=...&text=12:34`；\n- `POST /api/snapshot/batch` body `{"streams":["live/a"],"text":"..."}`；\n- 测试：水印像素变化、JPEG 文件回读。\n\n仍待补：TrueType 字体/中文水印、按时间查询/历史索引。\n\n### 1.3 RTMP 推流出口\n\n源码：`plugin/rtmp/api.go:11` `PushOut` → `/rtmp/api/push/{streamPath}`。\n\n本轮新增：\n\n- `m7s-plugin-rtmp/src/push.rs`：RTMP 客户端（握手、connect/createStream/publish、chunk、AMF0、metadata、tag 转发、状态/停止）；\n- `POST /rtmp/api/push?stream=app/name&url=rtmp://host/app/name`；\n- `GET /rtmp/api/push/list`；\n- `POST /rtmp/api/push/stop?id=`；\n- 集成测试 `tests/rtmp_push_out.rs`：本机 RTMP server 作为目标，验证 `live/push-dst` 被创建。\n\n测试门禁：WSL `cargo test --workspace`（见第 4 节）。

## 2. 源码确认仍存在的差异（未在本轮实现）

| # | 功能 | Monibuca v5 源码 | m7s-rs 现状 | 优先级 |
|---|---|---|---|---|
| 1 | RTMP 推流出口 API | `plugin/rtmp/api.go:11` `PushOut`，`/rtmp/api/push/{streamPath}` | **已实现**：`/rtmp/api/push`、`/rtmp/api/push/list`、`/rtmp/api/push/stop` + RTMP 客户端推流 | ✅ |
| 2 | MP4 原生封装/目录/片段提取 | `plugin/mp4/`（native muxer/demuxer、catalog、extract、snap） | `/api/record/*` + **V6 `/mp4/api/{list,catalog,start,stop,delete,extract}`**；extract 原生 FLV→fMP4；**demux 原生 fMP4→FLV（音视频轨 + esds ASC）** | ✅ |
| 3 | 截图水印/批量/按时间查询 | `plugin/snap/api.go:52` `snap()`，watermark、batchSnap、querySnap | `/api/snapshot` 支持 `text=` 位图水印；batch 批量；`/api/snapshot/{history,query,delete}` 按时间/流查询与删除 | ✅ |
| 4 | 转码 launch/close/list | `plugin/transcode` RPC 与 TransTwin | **已实现**：`/api/transcode` 一次性 FFmpeg 到文件 + 会话 launch/close/list | ✅ |
| 5 | 录像计划（Crontab plan） | `plugin/crontab`（plan/planstream RPC、DB、重试） | **已实现基础版**：168-bit 计划、`/plan/api/*`、`/planstream/api/*`、30s 调度器、Recorder 回调、JSON 持久化/启动恢复、**失败重试统计 `/plan/api/retries`** | ✅ |
| 6 | Room 专用 WS 通道 | `plugin/room`：`/{roomId}/{userId}`、`AppName/Size/Private/Verify`、userjoin/leave/msg 广播 | **已实现基础版**：`/room/{room}/{user}`、token、joined/userjoin/msg/userleave、ping/pong、`M7S_ROOM_PASSWORDS`、`M7S_ROOM_SIZE`、`M7S_ROOM_VERIFY_URL` | ✅ |
| 7 | WebRTC DataChannel/H265/BatchV2 | `plugin/webrtc`：`EnableDC`、H265、`batchv2.go`、DELETE teardown | WHIP/WHEP、DC、H265、BatchV2 subscribe/publish/unpublish、DELETE | ✅ |
| 8 | GB28181 高级能力 | 79 RPC：groups、preset/cruise/scan/wiper/auxiliary、talk、download、alarm、SIP TCP/TLS、port bitmap | 注册/Catalog/INVITE/PTZ/回放/录像查询/广播/级联 REGISTER+Catalog+媒体转发/设备下载与转封装；高级设备控制与 SIP/UDP、**SIP/TCP**、**SIP/TLS** 入站；新增 `/gb28181/api/devices/{id}/control` 通用 DeviceControl XML（preset/cruise/scan/wiper/talk/group）；port bitmap 仍缺 | 🟡 |
| 9 | ONVIF 设备注册表与 API | `plugin/onvif` 14 个 handler | **已实现 V6 别名基础版**：`/onvif/api/{list,adddevice,deldevice,status,capability,ptzPreset,setPtzPreset,gotoPtzPreset,removePtzPreset,pull,close,ptz}`；Imaging Get/Set + 能力缓存 + 在线状态持久化 + `GetServices` | ✅ |
| 10 | 插件 ABI/WASM 市场 | `plugin.go` 动态 `.so` + WASM 实验 | `src/dynamic.rs` C ABI + `src/wasm_plugin.rs` + 本地 manifest/SHA-256 校验 + **远程 registry 拉取/安装 + 动态库 SHA-256 校验 + `M7S_PLUGIN_SANDBOX=1` 独立 runner 进程隔离** | ✅ |
| 11 | 配置系统 4 层合并/Formily | `pkg/config`、插件 config schema | TOML + `M7S_*` 环境变量覆盖 + `/api/config/*` + **`/api/config/schema`（Formily 兼容子集）** | ✅ |

## 3. 已在 m7s-rs 中实现、无需再对齐（源码核对）

- `/api/stream/{list,info,pause,resume,stop,alias}`：`src/http.rs` 已实现；
- pull/push proxy：`/api/proxy/pull|push/{list,start,stop,info}` 已实现；
- recording：`/api/record/*`、`/api/recordings`、DVR 导出；
- HLS TS/fMP4/LL-HLS、ABR、AES、DVR、VoD 导出；
- WebRTC `/webrtc/push|pull` 兼容代理、PLI/NACK/CORS/TURN；
- GB28181 V6 API 别名、级联 REGISTER/Catalog/媒体转发、设备录像下载与 FLV/TS/MP4 转封装；
- Room `RoomApi` trait、HTTP/WS 广播、回调、webhook 跨进程；
- customer-service 会话/坐席/队列/评分/WS 信令；
- 插件生命周期状态与真实监听器 stop。

## 4. 测试环境（WSL）

本轮按要求在 **WSL2（Ubuntu 26.04）** 中运行 Rust 测试：

- WSL 内核：`6.18.58.1-microsoft-standard-WSL2`，4 vCPU / 9.7 GiB；
- 安装 `build-essential pkg-config` 与 rustup 1.100.1；
- 源码通过 `/mnt/c/.../m7s-rs` 访问，`CARGO_TARGET_DIR=$HOME/m7s-target`（ext4）；
- 测试命令：`cargo test --workspace`，日志 `$HOME/wsl-test.log`。

> Kiri 在本机未找到可执行文件；本轮使用 WSL 完成测试要求。

| 12 | RTP/PS dump 回放与 Forward | `plugin/rtp`：`/replay/ps/{streamPath}`、Forward RPC | **已实现**：PS dump 回放 + `/rtp/api/forward` **UDP/TCP 全组合转发**（长度前缀）/SSRC 过滤与重写/stop/list | ✅ |
