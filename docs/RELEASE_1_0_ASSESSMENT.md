# m7s-rs 1.0 就绪评估（2026-12-11，v0.6.90）

## 结论

**单机中小规模直播场景：达到 1.0 发布候选标准，建议发布 1.0.0-rc1。**

**超大规模（万级并发/多机级联）：尚不建议直接宣称 1.0 大规模版本**，需要独立 Linux 硬件复测
10K 连接与 24 h 稳定性等剩余验证。

## 1. 功能覆盖

以 `docs/MONIBUCA_SOURCE_DIFF_2026-12-11.md` 为准：

- RTMP/HTTP-FLV/HLS/RTSP/SRT/WebRTC 主链路齐全；
- WebRTC：WHEP/WHIP、DELETE、DataChannel、H265、BatchV2 subscribe/publish/unpublish；
- GB28181：SIP/UDP/TCP/TLS、Catalog/INVITE/PTZ/录像/回放/下载/级联、通用 DeviceControl、媒体端口 bitmap；
- RTP：PS 回放、UDP/TCP 全组合转发、SSRC 过滤/重写；
- 录像/截图/转码/crontab/房间/ONVIF/插件市场与沙箱；
- 已知缺口：GB28181 port bitmap；万级并发基准受当前 Windows 10/WSL 环境限制。

## 2. 正确性

- WSL2 全量测试：**351 passed, 0 failed**；
- Windows：fmt 通过、clippy 0 warning；
- 压测期间 100 路推流全部在线，100 路 FLV 拉流 `connected=100 failed=0`；
- `/api/streams` 延迟 1.8–2.4 ms，p99 流内延迟样本 12–17 µs。

## 3. 性能基线（v0.6.90，干净 WSL 环境）

场景：100 路 RTMP 推流（4 KB/帧 × 25 fps ≈ 0.8 Mbps/路，合计约 80 Mbps）
+ 100 路 HTTP-FLV 拉流，20 s。

| 指标 | 优化前 v0.6.88 | 优化后 v0.6.89 |
|---|---|---|
| 服务端 CPU | 428 ticks / 20 s | **280 ticks / 20 s（-34.6%）** |
| 拉流输出 | 117.5 MB / 12 s | 118.1 MB / 12 s |
| RSS 峰值 | 214 MB | 216 MB（分配器高水位，约 2.1 MB/流） |
| 推流在线 | 100/100 | 100/100 |
| 拉流连接 | 100/100 | 100/100 |
| API `/api/streams` | 1.7–2.4 ms | 1.8–2.4 ms |

### 每流独立观众（100 推 + 100 拉，各拉自己，关闭录像）

| 指标 | v0.6.89 | v0.6.90 |
|---|---|---|
| CPU | 467 ticks / 20 s | **283 ticks / 20 s（-39.4%）** |
| 拉流输出 | 127.7 MB | 127.6 MB |
| RSS 峰值 | 259 MB | 258 MB |
| `/api/streams` | 1.5–1.7 ms | 1.4–1.5 ms |

60 s 持续压测：CPU 2464 → **1433 ticks（-41.8%）**，RSS 峰值 343 MB，无持续增长。

优化项：

1. **HTTP-FLV 去掉 tag 序列化缓存**（v0.6.90，直接写合并缓冲）；
2. **RTMP 读取 64 KiB 缓冲**：头字段逐字节读取改为 `BufReader`，相同负载 CPU 下降约 34.6%；
3. **GOP ring 容量 2×→1×**：快照最多读取 `gop_cache` 个 tag，2× 无消费者；
   长时运行时每流保留上限从约 4 MB 降到约 2 MB；
4. 压测工具支持真实帧大小/帧间隔，避免小帧压测低估负载。

## 4. Kiri 24 h 实测（v0.6.95）\n\n- 1,000 路 HTTP-FLV + 100 路 RTMP，运行 24.01 h；\n- 观众 1000/1000、失败 0、读取错误 0，拉流 38.6 GB；\n- RSS 27→48 MB（稳定期 47 MB），fd 1122–1133，CPU 456,630 ticks；\n- 报告：[SOAK24_KIRI_2026-12-12.md](SOAK24_KIRI_2026-12-12.md)。\n\n## 5. 发布建议

发布 1.0.0 前建议完成：

- [ ] 在独立 Linux 物理机/云主机复测 1K/5K/10K 并发；

- [x] Kiri 24 h 稳定性：1,000 观众 + 100 推流，RSS 47 MB、无断流/panic；
- [ ] 浏览器端 WHEP/WHIP/BatchV2 真机联调。

以上不含阻断性缺陷；当前版本可作为 1.0.0-rc1 对外试用。
