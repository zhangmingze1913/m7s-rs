# m7s-rs v1.7.0 软件交付说明

> 后续补丁 `v1.7.1` 见 [DELIVERY_1_7_1.md](DELIVERY_1_7_1.md)（Content-Length 健壮性修复与
> WHIP/WHEP E2E），本文件仍作为完整功能/部署/升级基线。

日期：2026-12-16  
版本：`1.7.0`  
仓库：<https://github.com/zhangmingze1913/m7s-rs>  
Tag / Release：`v1.7.0`（发布提交即 tag `v1.7.0` 指向的 `main` 提交，见 GitHub Release）  
许可证：MIT

## 1. 交付范围

| 类别 | 内容 |
|---|---|
| 引擎 | RTMP/RTSP/HTTP-FLV/HLS/WebRTC/SRT/GB28181/WebTransport、RingBuffer、Dispatcher、集群、录制/截图/转码、房间/Web SDK |
| API | v5/Apifox 125 路由、v6 REST（streams/proxies/tasks/system/plugins/aliases/secret）、`/config/` 配置框架、RTP/PS、内置 `/stress/api/*` |
| 本轮重点 | Dispatcher 自动分片优化、与 Monibuca v6 同机性能对标、死代码清理、README/docs 重整与归档、交付文件补齐 |
| 部署物 | 源码、`Dockerfile`、`docker-compose.yml`、`deploy/`（K8s/Caddy）、`config/` 示例、`examples/` 压测工具、`tools/` 脚本 |
| 文档 | `README.md`、`CHANGELOG.md`、`CONTRIBUTING.md`、`SECURITY.md`、`SUPPORT.md`、`docs/`（现行 45+ 篇）与 `docs/archive/`（历史归档） |

## 2. 关键变更

1. **性能**：`dispatcher_workers=0` 自动按 CPU 核数分片（4 vCPU=4），与 v6 语义对齐；
   同机对标 CPU/RSS 均显著低于 v6 默认（见下表）。
2. **代码清理**：删除 `stdin_wait`/`require`/`LEGACY_POLL_INTERVAL`/
   未使用 TLS DER 辅助/GB 未使用字段等死代码。
3. **文档整理**：README 与 docs/README 重写；18 份被替代的历史报告移入 `docs/archive/`；
   新增 `COMPATIBILITY.md`、`PERFORMANCE_1_7_0_2026-12-16.md`、本交付说明。
4. **v6 兼容**（累计 v1.5/v1.6）：完整 v6 REST + `/config/` + proxies/tasks/aliases/config page，
   已实机验证；差异见 `docs/COMPATIBILITY.md`。
5. **v6 快速上手路由**：HTTP 8180 新增 `/webrtc/whip?app=&stream=`、`/webrtc/whep?app=&stream=`
   及路径形式，转发到 WHIP 8082 / WHEP 8081；`tests/webrtc_compat.rs` 回归。

## 3. 验证证据

### 3.1 发布门禁

- `tools/release_check.ps1 -Version 1.7.0` → **READY**；
- `cargo test --workspace --offline` → **373 passed, 0 failed**；
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；
- release 构建（Windows `--offline`）通过；文档链接检查 0 broken。

### 3.2 与 Monibuca v6.0.0 beta 同机对标（Kiri 4 vCPU，各 3 轮中位）

| 场景 | v6 默认 | m7s-rs v1.7.0 | 结果 |
|---|---|---|---|
| 100 推 + 100 拉（20 s） | CPU 1001 ticks、RSS 峰值 447 MB、100/100 | CPU **309** ticks、RSS **147 MB**、100/100 | CPU 3.2× 低、RSS 3.0× 低 |
| 1,000 观众（100 推 30 s + 拉 12 s） | CPU 3797 ticks、RSS 峰值 549 MB、1000/1000 | CPU **861** ticks、RSS **168 MB**、1000/1000 | CPU 4.4× 低、RSS 3.3× 低 |
| 5K / 10K 观众 | 默认 `max_connections=1000` 受限 | 5000/5000、10000/10000，0 错误 | 默认可承载更高并发 |

- 全部轮次 0 failed / 0 read_errors；m7s-rs 1K 场景 12 s 交付 ~1.18 GB（v6 ~0.85–0.89 GB）。
- 说明：v6 为官网 beta 默认配置（30 静态插件，未调优）；m7s-rs 为仓库默认配置
  （GB/ONVIF/录制关闭，其余协议开启）。这是**默认开箱**对比，不是极限对比。
- 详细原始数据、复现命令：[PERFORMANCE_1_7_0_2026-12-16.md](PERFORMANCE_1_7_0_2026-12-16.md)。

### 3.3 功能与稳定性

| 验证 | 结果 | 证据 |
|---|---|---|
| v6 REST/config/proxies/tasks/aliases/config page | Kiri 实机通过（v1.6.0 构建） | `tools/v6_api_e2e_kiri.sh`、`tests/http_v6.rs` |
| v6 WHIP/WHEP 8180 路由 | 转发到 `/whip/{app}/{name}`、`/whep/{app}/{name}`；缺参 400 | `tests/webrtc_compat.rs` |
| v6 文档能力核对 | 简介/快速上手/端口/配置/性能/API 逐项核对，差异已记录 | `MONIBUCA_V6_DOC_VERIFICATION_2026-12-16.md` |
| 10K HTTP-FLV | 10000/10000、0 失败、0 读错误 | `tools/concurrency_kiri.sh`、本报告 |
| 24 h soak（100 推 + 1,000 拉） | 1000/1000、0 失败/0 读错误、RSS 峰值 38 MB | `SOAK24_KIRI_2026-12-13.md` |
| 真实 H.264/AAC E2E | HLS/RTSP 解码、hls.js 播放、WHEP/WHIP/BatchV2/FLV | `REAL_STREAM_E2E_2026-12-14.md` |
| 浏览器 E2E | 五条播放链路通过（含 soak 负载） | `BROWSER_E2E_2026-12-13.md` |
| 协议/故障/GB28181/许可证 | 通过或已记录边界 | `docs/README.md` 第 2 节 |

## 4. 安装、升级与回滚

### 安装

```bash
git clone https://github.com/zhangmingze1913/m7s-rs.git
cd m7s-rs && git checkout v1.7.0
cargo build --release -p m7s-rs --bin m7s-rs
./target/release/m7s-rs --config config/server.toml
```

Docker/K8s 见 `docs/DEPLOY_CONTAINER.md`。生产环境必须配置 `auth.api_token`/JWT、
TLS 与网络访问控制（见 `SECURITY.md`）。

### 从 1.5/1.6 升级

- 代码/API 向后兼容；新增 v6 proxies/tasks/aliases/config page 端点；
- **行为变化**：`server.dispatcher_workers=0` 由“内联分发”变为“自动 CPU 核数 worker”；
  `N≥1` 为精确 worker 数；旧的内联语义已移除，如需完全回退请使用 v1.6.0；
- 配置文件格式不变（TOML）；`/config/` 写回启动配置文件。

### 回滚

- 二进制：切回上一 tag 重新构建/部署；
- 数据：本版本无 DB schema 破坏；代理/别名/配置写入按既有文件/DB 结构；
- 若需回滚 dispatcher：回退到 v1.6.0（`dispatcher_workers=0` 为内联）；或设置 `N` 调整分片数。

## 5. 已知限制与风险

- `tcpdump` 为唯一 501；需主机抓包时使用宿主 `tcpdump`；
- 无 JT1078、官方 Admin/三级上报大盘、ZEGO/Agora 适配层；
- v6 代理元数据（name/on_start/enabled）为运行时注册表，重启按既有 DB 恢复；
- 配置为 TOML+Env+reload，不提供 Monibuca 的 YAML + DB 多层配置；
- GB28181/ONVIF 未真机联调；未覆盖 VLC/Safari；未做物理磁盘满/网络分区注入；
- 性能对比为默认配置同机对照（宿主负载有波动，已用多轮中位与交替顺序降低偏差）；
- 未做第三方安全审计。

## 6. 验收清单

- [x] `cargo fmt --all -- --check` 通过
- [x] `cargo clippy --workspace --all-targets --offline -- -D warnings` 通过
- [x] `cargo test --workspace --offline`：373 passed
- [x] `tools/release_check.ps1 -Version 1.7.0` → READY
- [x] 与 v6 同机性能对标：100 推+100 拉、1K 观众均优于 v6 默认，0 错误
- [x] 10K HTTP-FLV 回归通过
- [x] v6 REST/config/proxies/tasks 实机验证通过（v1.6.0 构建，v1.7.0 未改该路径）
- [x] README/docs 重写与归档；链接 0 broken
- [x] CHANGELOG/CONTRIBUTING/SECURITY/SUPPORT/交付说明齐备
- [x] `main` 与 `v1.7.0` tag 推送 GitHub，Release 已创建
- [x] 远程引用与工作区干净

## 7. 交付物清单

| 路径 | 说明 |
|---|---|
| `README.md` | 项目总览与入口 |
| `CHANGELOG.md` | 版本变更 |
| `CONTRIBUTING.md` / `SECURITY.md` / `SUPPORT.md` | 贡献、安全、支持 |
| `docs/DELIVERY_1_7_0.md` | 本交付说明 |
| `docs/RELEASE_NOTES_1_7_0.md` | 版本说明 |
| `docs/PERFORMANCE_1_7_0_2026-12-16.md` | 性能对标报告 |
| `docs/COMPATIBILITY.md` | v5/v6 兼容矩阵 |
| `docs/MONIBUCA_V6_HANDS_ON_2026-12-15.md` | 官方 v6 上手与差异 |
| `docs/README.md` | 文档索引（现行/归档） |
| `LICENSE` | MIT |
| `Dockerfile`、`docker-compose.yml`、`deploy/`、`config/` | 部署与配置 |
| `tools/`、`examples/` | 压测、E2E、对标与发布脚本 |
