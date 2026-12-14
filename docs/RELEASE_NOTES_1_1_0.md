# m7s-rs v1.1.0 Release Notes

发布日期：2026-12-15。

本版本基于对 <https://monibuca.com/> 文档的完整审阅，完成 README 重写与两项配置优化。

## 变更

### 1. README 全面重写

- 按官网信息架构重组：定位、与 Monibuca 关系、协议矩阵、架构、快速开始、端口、
  配置、API/鉴权、集群、监控/Admin/Web SDK、插件与仓库结构、验证与性能、已知限制、文档索引；
- 删除过时/失效的历史声明与超长内联链接；
- 明确“独立 MIT 实现，非 Monibuca 官方源码/发行版”。

### 2. 修复 SRT / WebRTC 默认端口冲突

- 原默认：SRT `0.0.0.0:9000`，WebRTC 媒体 `udp:9000-9100`，同为 UDP 9000；
- 现默认：SRT `0.0.0.0:6000`（与官网一致），WebRTC 保持 `udp:9000-9100`；
- 同步 `config.rs`、`config/server.toml`、`config/perf_stress.toml`、测试、Dockerfile EXPOSE。

### 3. `server.dispatcher_workers` 纳入 TOML

- 新增 `[server] dispatcher_workers`（默认 0）；
- 环境变量 `M7S_DISPATCHER_WORKERS` 仍可覆盖；
- 0 = 按流内联（保持已测 4 vCPU 默认性能），N = 分片 worker 池；
- 修改后需重启生效。

### 4. 文档

- 新增 `docs/MONIBUCA_SITE_REVIEW_2026-12-15.md`：官网信息摘要、对照表、决策与不做的重构；
- 更新 `docs/OPERATIONS_1_0.md`、`docs/ARCHITECTURE.md` 端口与配置说明。

## 验证

- `tests/rtmp_config.rs` 覆盖 gop_cache=256、idle_timeout=30、dispatcher_workers=0、SRT 6000；
- 使用 `config/server.toml` 启动冒烟：HTTP API 正常，日志显示
  `SRT listening on 0.0.0.0:6000`，WebRTC WHEP/WHIP 监听正常；
- 全量测试 360 passed（release gate 结果见提交后验证）；
- 版本 1.1.0。

## 已知限制

与 v1.0.1 相同：GB28181 真机未验证、7 个 501 接口、无 V6 运营大盘、无 ZEGO 兼容层、
未做物理磁盘满/网络分区注入。
