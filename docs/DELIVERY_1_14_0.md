# m7s-rs v1.14.0 交付说明（认证/WS-FLV 快速路径、RTMP WaitQueue 核对、376 项测试）

日期：2026-12-17  
版本：`1.14.0`  
Tag / Release：`v1.14.0`  
基线：[DELIVERY_1_13_0.md](DELIVERY_1_13_0.md)、[DELIVERY_1_12_0.md](DELIVERY_1_12_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 本轮工作

| 项 | 内容 |
|---|---|
| 共享认证 | 从 `handle_inner` 提取 `resolve_auth`（token 查询 / Bearer / X-API-Token / JWT / 租户 token），两处共用 |
| 快速路径扩展 | 所有 GET HTTP-FLV 与 WS-FLV（含凭据/租户）直接走 `http_flv::serve` / `serve_ws`，不再构造 ~77 KB `handle_inner`；订阅签名、租户隔离 403、配额 429 保持一致 |
| 测试 | 新增 `tests/flv_auth_fast_path.rs`（2 项）→ 全量 **376 passed**；tenant_http/ws_flv/flv_wait_queue/flv_keyframe_http/shard_redirect/rtmp_publish 通过 |
| RTMP WaitQueue 核对 | RTMP 播放经 `StreamApi::stream` → `try_get_or_create` 创建/取得流并进入 `play_loop`，订阅先于发布天然支持，无需 wait_timeout/404 改造；记录文档 |
| 复测 | 30K 观众、独立 Windows 50K、WaitQueue FLV+HLS E2E、全量测试/gate；数据面对标沿用 v1.12/v1.13 |
| 文档 | 新增 `OPTIMIZATION_1_14_0_2026-12-17.md`、`RELEASE_NOTES_1_14_0.md`、本文件；README/CHANGELOG/docs 索引更新 |

## 2. 关键结果

| 指标 | 结果 |
|---|---|
| 带 token/JWT/租户的 FLV 观众 | 不再走 77 KB `handle_inner`；`handle` ~5 KB + `serve` 592 B / `serve_ws` 680 B |
| 租户行为 | app 隔离 403、max_viewers 配额 429、订阅签名校验保持不变（新测试验证） |
| 30K 观众（v1.14） | 30,000/30,000、0 错误；峰值 RSS **517 MB**、max 15.34 s、CPU 4,307 ticks、API 1.53 ms |
| 独立 Windows 50K（v1.14） | **50,000/50,000、0 失败/0 读错误**；峰值 RSS 1.06 GB、max 7.5–9.2 s；0 服务端错误 |
| 首次独立 50K 重试 | 19,349/50K（0 read_errors）；等待 25 s 后 50K 全量，记录为环境恢复时间 |
| WaitQueue E2E | FLV 200 / 545,001 B / 20 s、缺失流 404@15.01 s；HLS 200 `#EXTM3U`@4.77 s、缺失流 404@15.05 s |
| 全量测试 | **376 passed, 0 failed** |
| 数据面对标 | v1.12 结果继续适用：4,000 观众 3.12 Gbps、1,000 流 330 ticks/91 MB、100 推+100 拉 295/298 ticks、v6 对标 3.38×/4.64× CPU 优势、10 min soak 147.0 MB |

## 3. 验证与门禁

- 全量测试 **376 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.14.0` → READY；
- Kiri release 构建 20m39s；各场景服务端日志 0 `ERROR`/`WARN`/`panic`；
- 测试后：Windows 动态端口恢复 49152/16384；WSL 别名移除、sysctl 恢复默认；进程/临时文件清理。

## 4. 升级/回滚

- 从 1.13.x 直接替换二进制；无配置/数据变化；
- 认证/租户/WS-FLV 行为不变（改为快速路径直接调用）；其它路由不变；
- 回滚到 `v1.13.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_14_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.14.0`；
- 文档：`docs/OPTIMIZATION_1_14_0_2026-12-17.md`、`docs/RELEASE_NOTES_1_14_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 测试：`tests/flv_auth_fast_path.rs`（全量测试 376）；
- 脚本/基线：`tools/independent_viewers_*`、`hybrid_viewers_kiri.sh`、`wait_queue_e2e_kiri.sh`、`Dockerfile`、`deploy/`、`config/`、`docs/`。
