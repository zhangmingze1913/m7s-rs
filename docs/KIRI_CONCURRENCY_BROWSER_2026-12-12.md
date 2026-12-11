# Kiri (Alpine WSL2) 并发与浏览器联调记录（2026-12-12，v0.6.93）

环境：Kiri Linux（Alpine 3.24 WSL2），4 vCPU / ~10 GB，release 构建；
关闭录像与不需要的协议插件，使用 200,000+ fd 上限，每轮测试前清理进程。

## 1. 1K/5K/10K 并发 HTTP-FLV

负载：100 路 RTMP 推流（200 B/500 ms，约 3.2 kbps/路）作为源；
`flv_pull_load` 按流分配观众，每个观众保持连接 20 s。

| 观众数 | 连接成功 | 失败 | 收到 FLV 头 | 读取错误 | 最大建连 | 服务端 RSS | CPU(20s) |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 1,000 | 0 | 1,000 | 0 | 79 ms | 22.6 MB | 115 ticks |
| 5,000 | 5,000 | 0 | 5,000 | 0 | 294 ms | 26.2 MB | 474 ticks |
| 10,000 | 10,000 | 0 | 10,000 | 0 | 587 ms | 29.2 MB | 921 ticks |

- 10K 场景服务端 fd 保持在 1122（1000 观众时）；测试后回落到 122；
- `/api/summary` 始终为 `streams=100`，无 subscriber 泄漏；
- 客户端总流量：1K≈8.9 MB、5K≈44.6 MB、10K≈88.5 MB（20 s 低压码率）；
- 说明：该组测试验证连接规模与长连接管理，不代表 10K 观众同时高码率场景。

工具：`examples/flv_pull_load.rs`，脚本 `tools/concurrency_kiri.sh`。

## 2. 浏览器端 WHEP/WHIP/BatchV2（Headless Chromium 158）

页面经本地静态服务加载，WebRTC 使用 Chromium 假摄像头；结果通过 CDP 读取。

| 能力 | 结果 |
|---|---|
| WHEP 拉流 | HTTP 201，`connectionState=connected`，收到 1 个 track，约 0.3 s |
| WHIP 推流 | HTTP 201 + `Location`，`connectionState=connected`，约 0.13 s；DELETE 接受 |
| BatchV2 | WebSocket 101；初始 offer/answer；subscribe 后 ICE/PC 均 `connected`，约 0.18 s |

Chromium 发送能力包含 H264/VP8/AV1/VP9，WHIP 推流选择 H264 成功。

工具：
- `tools/browser_e2e.html`：浏览器测试页；
- `tools/browser_e2e_kiri.sh`：启动服务/推流/Chromium/静态服务并输出结果；
- `tools/cdp_e2e.mjs`：CDP 等待并读取页面结果；\n- `tools/browser_e2e_attach.sh`：附着到正在运行的服务做联调，不重启 24 h soak。

## 3. 24 h 稳定性

已启动 24 h 持续测试：

- 100 路 RTMP 推流 + 1,000 路 HTTP-FLV 观众；
- 每分钟记录 RSS、CPU ticks、fd、streams 到 `/root/soak24.log`；
- 当前进行中，完成后在后续轮次补充最终曲线/结论。

启动记录：

```text
SOAK_START 2026-12-11T16:25:58Z pid=22185 push=22197 load=22218
SOAK t=1m rss_kb=27332 cpu_ticks=301 fds=1122 "streams":100
```
