# m7s-rs v1.11.0 交付说明（连接期 future 瘦身：30K RSS 535 MB、10K RSS 40 MB）

日期：2026-12-17  
版本：`1.11.0`  
Tag / Release：`v1.11.0`  
基线：[DELIVERY_1_10_0.md](DELIVERY_1_10_0.md)、[DELIVERY_1_9_0.md](DELIVERY_1_9_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 诊断与优化

| 项 | 内容 |
|---|---|
| 实测 | `http::handle` future **79,264 B**（约 77 KB）；`http_flv::serve` 9,488 B；`serve_ws` 680 B |
| 根因 | 30K 连接风暴期大量 handler 同时在途，77 KB/个导致 ~1 GB 峰值；20K 建连快在途少仅 351 MB |
| 优化 1 | `src/http.rs`：连接入口读取请求头后，普通 `GET /flv/{app}/{name}.flv`（无凭据、非 WebSocket）直接 `Box::pin(http_flv::serve)`；其余请求经 `ReplayStream` 回放给 `handle_inner`（原 `handle` 正文），认证/租户/签名完全沿用 |
| 优化 2 | `src/http_flv.rs`：`start=`/`speed=`/非 hub fallback 拆为 `serve_fallback` 并装箱 |
| 优化 3 | `examples/flv_pull_load.rs`：`M7S_CONNECT_TIMEOUT_MS`、`M7S_FLV_LOAD_BUF_KB` 可配；读缓冲改 Vec |
| future 结果 | `handle` **79,264 → 4,872 B（-93.9%）**；普通 FLV 在途 ~14.2 KB（-82%） |
| 安全性 | 带 `Authorization`/`X-API-Token`/`token=` 的请求、WebSocket、所有 API/HLS 仍走原路由器；快路径仍校验订阅签名；全量鉴权测试通过 |

## 2. 关键结果（Kiri 4 vCPU 共置）

| 指标 | v1.9.0 | v1.11.0 | 变化 |
|---|---:|---:|---:|
| 20K 观众峰值 RSS | 351 MB | **155 MB** | **-55.8%** |
| 30K 观众峰值 RSS | 1,061 MB | **535 MB** | **-48.4%（<700 MB 目标达成）** |
| 30K max_connect | 17.30 s | **13.36 s** | -22.8% |
| 30K CPU | 4,684 ticks | **3,987 ticks** | -14.9% |
| 10K 观众峰值 RSS | 123.5 MB（v1.10） | **40.1 MB** | **-67.5%** |
| 4,000 观众扇出 | 3.13 Gbps | **3.14 Gbps** | 持平；CPU 3034 ticks |
| 1,000 流 + 1,000 观众 | CPU 346 / RSS 91 MB | CPU 288 / RSS 92 MB | 0 错误 |
| 全链路 100 推+100 拉 | CPU 289/283 | **274/265 ticks** | RSS 146 MB、0 失败 |
| v6 对标 100 推 CPU/RSS | 303 vs 968 / 143 vs 445 MB | **274 vs 909 ticks / 143 vs 443 MB** | 3.32× / 3.09× |
| v6 对标 1K CPU/RSS | 805 vs 3757 / 143 vs 545 MB | **743 vs 3539 ticks / 145 vs 549 MB** | 4.76× / 3.79× |
| 100K（4×25K，30 s 超时） | 65,434 连接（v1.10） | 64,374/100K 连接、0 读/服务端错误；峰值 RSS 2.36 GB | 本机 ~65K 天花板；50K 全量（v1.9） |
| 10 min soak 峰值 RSS | 147.7 MB | **148.1 MB**（持平；较 v1.7.3 -20.7%） | CPU 25,988 ticks、fd 1120、0 错误 |
| 全量测试 | 374 | **374 passed** | 新增测试无变化 |

## 3. 验证与门禁

- 全量测试 **374 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.11.0` → READY；
- Kiri release 构建 25m16s（含 examples）；各场景服务端日志 0 `ERROR`/`WARN`/`panic`；
- 测试环境：临时 TCP 调优 → 测试后恢复默认（4096/256/2/60/32768-60999）；清理进程/日志/临时文件。

## 4. 升级/回滚

- 从 1.10.x 直接替换二进制；无配置/数据结构变化；FLV 字节/顺序不变；
- 行为差异仅在连接入口的分发路径（普通无凭据 FLV 走快速路径）；带凭据请求与其它路由不变；
- 回滚到 `v1.10.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_11_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.11.0`；
- 文档：`docs/OPTIMIZATION_1_11_0_2026-12-17.md`、`docs/RELEASE_NOTES_1_11_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 脚本：`tools/extreme_viewers_multi_kiri.sh`（`EXTREME_DESTS`/`M7S_CONNECT_TIMEOUT_MS`/`M7S_FLV_LOAD_BUF_KB`）、`examples/flv_pull_load.rs`；
- 部署与基线：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`docs/`。
