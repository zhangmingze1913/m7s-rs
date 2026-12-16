# m7s-rs v1.7.1 交付说明（补丁版）

日期：2026-12-16  
版本：`1.7.1`  
Tag / Release：`v1.7.1`（GitHub Release 附完整说明）  
完整交付基线：[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)（功能、部署、升级/回滚、限制均适用本版本）

## 1. 本版本增量

| 类别 | 内容 |
|---|---|
| 修复 | HTTP 请求体 `Content-Length` 解析改为大小写不敏感、容忍空白：`src/http.rs`、WHEP/WHIP、ONVIF、license server |
| 回归测试 | `tests/webrtc_compat.rs` 增加小写 `content-length` + 分段写入 + SDP 候选完整转发断言 |
| 清理 | 移除全部 `#[allow(dead_code)]`；删除 RTSP 未使用 RTCP 字段与客服 `Online` 状态 |
| E2E 工具 | `tools/whep_v6_probe.html`、`tools/webrtc_v6_proxy_e2e_kiri.sh` |
| 文档 | `RELEASE_NOTES_1_7_1.md`、本文件、`MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md` 更新、`CHANGELOG.md`、`README.md` |

## 2. 验证证据

| 项 | 结果 |
|---|---|
| 全量测试 | **373 passed, 0 failed** |
| fmt / clippy `-D warnings` | 通过 |
| `release_check.ps1 -Version 1.7.1` | READY |
| WHIP via 8180（ffmpeg，Kiri） | `/v6/api/streams/live/v6whip` 创建成功（代理到 8082） |
| WHEP via 8180（Chromium，Kiri） | `whep_status=201`、`connectionState=connected`、`inbound_bytes=142893`、`inbound_packets=256` |
| 直接 WHEP 8081 / WHIP 8082 | 正常（用于隔离定位） |
| 性能 | 数据面未改动，沿用 v1.7.0：100 推+100 拉 CPU 309 vs v6 1001 ticks；1K 观众 CPU 861 vs 3797 ticks |

## 3. 升级与回滚

- 从 1.7.0 升级：替换二进制即可，无配置/数据结构变化；
- 回滚：切回 `v1.7.0` 二进制；若依赖浏览器端小写/无空格 `Content-Length`，需保留 1.7.1 或更高；
- 已知限制：见 `DELIVERY_1_7_0.md` 第 5 节与 `RELEASE_NOTES_1_7_1.md`。

## 4. 交付物

- 源码与 bin：`main` @ tag `v1.7.1`；
- 文档：`README.md`、`CHANGELOG.md`、`docs/RELEASE_NOTES_1_7_1.md`、本文件、既有 `docs/` 与 `docs/archive/`；
- 工具：`tools/webrtc_v6_proxy_e2e_kiri.sh`、`tools/whep_v6_probe.html`、既有压测/发布脚本；
- 部署：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`。
