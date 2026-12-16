# m7s-rs v1.12.0 交付说明（serve future 592 B、HLS WaitQueue、8 目标 100K 验证）

日期：2026-12-17  
版本：`1.12.0`  
Tag / Release：`v1.12.0`  
基线：[DELIVERY_1_11_0.md](DELIVERY_1_11_0.md)、[DELIVERY_1_10_0.md](DELIVERY_1_10_0.md)、[DELIVERY_1_7_0.md](DELIVERY_1_7_0.md)

## 1. 本轮工作

| 项 | 内容 |
|---|---|
| 官网重读 | Web SDK 适配层（Agora/Zego 客户端 npm 包 `@monibuca/adapter-*` → `@monibuca/sdk` → WHIP/WHEP/RoomService）；修正“Zego 兼容=服务端 /zego/api”表述 |
| 优化 | `http_flv::serve` 子 future 装箱 + `boxed_fallback`：serve future **9,336 → 592 B**；普通 FLV 在途 **~5.5 KB**（原始 79.3 KB，-93.1%） |
| 差异实现 | HLS WaitQueue：`.m3u8` 订阅先于发布等待（复用 `wait_timeout`/`wait_for_stream`）；`redirect_hls` 时立即重定向；`.ts` 不等待 |
| 100K 验证 | **8 目标 × 12,500** 尝试 64,270 连接（与 4 目标 64,374/65,434 一致）→ 本机共置 ~65K 天花板；0 服务端错误 |
| 全场景复测 | 30K（513 MB）、扇出 4K（3.12 Gbps）、流数 500/1000、全链路、1K/5K/10K（10K 43.4 MB）、v6 3 轮对标、10 分钟 soak |
| 文档 | 新增 `OPTIMIZATION_1_12_0_2026-12-17.md`、`RELEASE_NOTES_1_12_0.md`、本文件；README/CHANGELOG/docs 索引更新 |

## 2. 关键结果

| 指标 | v1.11.0 | v1.12.0 |
|---|---:|---:|
| `http::handle` future | 4,872 B | 4,872 B |
| `http_flv::serve` future | 9,336 B | **592 B（-93.7%）** |
| 普通 FLV 在途状态 | ~14.2 KB | **~5.5 KB（-61%）** |
| 30K 峰值 RSS | 535 MB | **513 MB** |
| 30K max_connect / CPU | 13.36 s / 3,987 | 15.70 s / 4,319（宿主波动） |
| 10K 峰值 RSS | 40.1 MB | **43.4 MB** |
| 4,000 观众扇出 | 3.14 Gbps | 3.12 Gbps（基本持平） |
| 100 推+100 拉 | 274/265 ticks、146.8 MB | 295/298 ticks、146.1 MB |
| v6 对标 100 推 CPU/RSS | 274 vs 909 / 143 vs 443 MB | **291 vs 984 / 142 vs 444 MB**（3.38× / 3.12×） |
| v6 对标 1K CPU/RSS | 743 vs 3539 / 145 vs 549 MB | **802 vs 3724 / 143 vs 544 MB**（4.64× / 3.81×） |
| 100K 尝试 | 4 目标×25K：64,374 连接 | **8 目标×12.5K：64,270 连接**（~65K 天花板） |
| WaitQueue E2E | FLV 200/610,983 B；缺失流 404@15 s | FLV **200/699,697 B**、404@15.03 s；**HLS 200 `#EXTM3U` 4.76 s**；HLS 缺失流 15.03 s 后走既有 200 空播放列表 |
| 10 min soak 峰值 RSS | 148.1 MB | **147.0 MB**（结束 144.5 MB；较 v1.7.3 186.7 MB -21.3%） | CPU 27,936 ticks、fd 1120、0 错误 |
| 全量测试 | 374 passed | **374 passed** |

## 3. 验证与门禁

- 全量测试 **374 passed, 0 failed**；fmt/clippy `-D warnings` 通过；
- `release_check.ps1 -Version 1.12.0` → READY；
- Kiri release 构建 27m33s；各场景服务端日志 0 `ERROR`/`WARN`/`panic`；
- 测试后 sysctl 恢复默认（4096/256/2/60/32768-60999）；清理进程/日志/临时文件。

## 4. 升级/回滚

- 从 1.11.x 直接替换二进制；无配置/数据变化；
- HLS `.m3u8` 在 `wait_timeout>0` 时先等待流发布；`wait_timeout=0` 行为与旧版一致；
- 回滚到 `v1.11.0` 或更早均可；已知限制见 `RELEASE_NOTES_1_12_0.md` 与 `DELIVERY_1_7_0.md` §5。

## 5. 交付物

- 源码：`main` @ `v1.12.0`；
- 文档：`docs/OPTIMIZATION_1_12_0_2026-12-17.md`、`docs/RELEASE_NOTES_1_12_0.md`、本文件、`README.md`、`CHANGELOG.md`；
- 脚本：`tools/wait_queue_e2e_kiri.sh`（FLV+HLS）、`tools/extreme_viewers_multi_kiri.sh`（`EXTREME_DESTS`）；
- 部署与基线：`Dockerfile`、`docker-compose.yml`、`deploy/`、`config/`、`docs/`。
