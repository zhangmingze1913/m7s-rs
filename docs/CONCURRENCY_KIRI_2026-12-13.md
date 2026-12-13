# Kiri 1K/5K/10K 并发复测（2026-12-13，v0.7.0）

## 环境

- Kiri Alpine 3.24 WSL2，4 vCPU / 10 GB；
- release 构建；
- 100 路低码率 RTMP 推流（200 B / 500 ms）；
- HTTP-FLV 观众 1K / 5K / 10K，20 s；
- 脚本：`tools/concurrency_kiri.sh`。

## 结果

| 观众数 | 连接成功 | 失败 | 读错误 | 收到字节 | 最大建连 | CPU ticks | 服务端 RSS |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 1,000 | 0 | 0 | 9.1 MB | 845 ms | 238 | 23 MB |
| 5,000 | 5,000 | 0 | 0 | 44.7 MB | 593 ms | 712 | 27 MB |
| 10,000 | 10,000 | 0 | 0 | 85.7 MB | 1,300 ms | 1,745 | 30 MB |

- `peak_rss_kb=156844`（约 153 MB）；
- 所有档位均为 100% 连接成功、0 读错误；
- 10K 场景 `max_connect_ms=1300`，受 Kiri k3s 后台负载影响。

## 与历史对比

- v0.6.95 曾记录 1K/5K/10K 通过；
- 本次在 v0.7.0（媒体快路径 + gop_cache 256 默认）重新验证，结果保持全通过。

## 长 GOP 发现

- GOP 12 s：HTTP-FLV 新观众仍能收到 keyframe 起始（GOP cache/ring 覆盖）；
- GOP 30 s 且观众在 15 s 加入：8 s 内只收到 FLV 头，未收到媒体 tag（hub 路径），
  需要后续修复“无 keyframe 可用时等待下一个关键帧”的启动逻辑。
- 结论：生产长 GOP（>10 s）建议 `gop_cache=500+`，并等待 v0.8 的 keyframe 启动修复。
