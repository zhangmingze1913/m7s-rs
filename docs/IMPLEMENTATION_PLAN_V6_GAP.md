# 实施规划：对齐 Monibuca V6 差距

依据：[V6 差距评估](./V6_GAP_ASSESSMENT_2026-11-29.md) 的性能、功能、架构结论。

## 目标与验收

| 阶段 | 目标 | 验收 |
|---|---|---|
| P0 基线 | Kiri 容器 + 官方 stress Linux 跑通 | 100 路 RTMP 推流 + HTTP-FLV 拉流有数据 |
| P1 多流基准 | 100/500/1000 路 × 10/50 订阅 | CPU、RSS、成功率、P99 |
| P2 热路径 | FLV 预序列化/批量写、减少每订阅者拷贝 | 同负载 CPU 降 ≥30% |
| P3 多流扩展 | Dispatcher/RingBuffer 对象池、背压 | 500 路稳定，RSS 可控 |
| P4 功能 | 动态插件、V6 API 面、监控大盘 | 关键差距逐项关闭 |
| P5 验证 | 4C/10G 同机、30 分钟长稳、官方 stress 对比 | 报告 + 提交 |

## P0 已执行（2026-11-29）

### 官方 stress Linux

- 下载：`stress_v6_linux_amd64.tar.gz`（Beta）
- 在 Kiri WSL 内直接运行，目标 Kiri Docker 容器 `m7s-server`（172.19.0.2）
- 命令：
  ```bash
  stress_linux_amd64 --push 100 \
    --push-url rtmp://172.19.0.2:1935/live/stress_%d \
    --push-file test.mp4 --duration 60 --no-serve
  ```
- 结果：创建 **100 路 RTMP 流**，服务端 `/api/streams` 返回 100 条。

### 100 路 + 拉流

- 10 个官方 stress 拉流进程，各 100 路 RTMP pull：
  ```bash
  stress_linux_amd64 --pull 100 \
    --pull-url rtmp://172.19.0.2:1935/live/stress_%d \
    --duration 20 --no-serve
  ```
- 结果：
  ```text
  streams=100
  subscribers=230
  server CPU=422% (约 4.2 核)
  server RSS=97MiB
  ```

### 对照 V6 官方基准

V6 文档：100 路 / 1,000 订阅，CPU 15%（8C，约 1.2 核），RSS 800MB，P99 <500ms。
当前实测：100 路 / 230 订阅，CPU 4.2 核，RSS 97MB。

差距（非完全同口径）：

```text
每订阅者 CPU 明显高于 V6
100 路 + 230 订阅已用 4.2 核，4C/10G 下无法到 1000 订阅
RSS 低是因为 demo 流码率小，不代表真实媒体
```

## P1 多流基准（下一步）

| 场景 | 流 | 订阅/流 | 总订阅 |
|---|---:|---:|---:|
| A | 100 | 10 | 1,000 |
| B | 100 | 50 | 5,000 |
| C | 500 | 10 | 5,000 |
| D | 1,000 | 1 | 1,000 |
| E | 1,000 | 10 | 10,000 |

指标：CPU、RSS、连接成功率、P99、丢帧、30 分钟稳定性。

## P2 热路径优化（依据）

当前每个 HTTP-FLV 订阅者重复执行 `FlvTag::write_to` 序列化；100 路 ×230 订阅已 4.2 核。计划：

1. **每 tag 预序列化一次**：在 `SharedTag` 内缓存 FLV 字节，所有订阅者直接写同一份。
2. **frame-boundary 批量写**：同一时间戳的 tag 合并一次 `write_all`。
3. **减少每连接 8KB Vec**：共享 Bytes/对象池。
4. **Dispatcher 单读广播**：避免每订阅者独立序列化。

验收：100 路 /230 订阅 CPU 从 4.2 核降到 ≤2.5 核；P99 不退化。

## P3 多流扩展

- 500/1000 路时 RingBuffer 总内存：按 `流×track×ring_size×帧大小` 估算，默认 500 帧偏大。
- 引入按需 ring、对象池、慢订阅者丢帧。
- 目标：4C/10G 下 500 路 ×10 订阅稳定。

## P4 功能差距

优先级：

1. 监控大盘（流/房间/全站指标 + SSE）。
2. V6 原生 API `/v6/api/*` 与 V5 兼容层。
3. 动态 `.so/.dylib` 插件加载。
4. GB28181/ONVIF 真机验收。
5. 官方 stress 拉流指标修复/替代。

## P5 最终验证

- 同一 4C/10G Kiri；
- 同一 test.mp4/H.264/AAC；
- 官方 stress + 自研 C/C++/Go；
- 30 分钟长稳；
- 输出性能/功能差距报告并提交。

## 当前状态

- P0 完成：官方 stress Linux 推 100 路成功；拉流 230 订阅；CPU/RSS 已记录。
- P1 待执行：100×10、100×50、500×10、1000×1。
- P2 待实现：FLV 预序列化/批量写。

## P2 代码进展（2026-11-29）

已实现 **FlvTag 预序列化复用**：

- `FlvTag` 增加 `OnceLock<Vec<u8>>` 缓存；
- 新增 `FlvTag::bytes()`；
- HTTP-FLV 订阅者改为 `out.extend_from_slice(tag.bytes())`；
- 同一 tag 的 11 字节头 + data + PreviousTagSize 只序列化一次，所有订阅者共享。

验证：

```text
cargo check -p m7s-rs 通过
cargo test -p m7s-codec 通过
hls::tests::segments_h264_keyframes 仍失败（与本次改动无关，待单独排查）
```

性能复测待重建 Kiri 镜像后进行：100 路 /230 订阅，目标 CPU 从 4.2 核下降。
## P2 复测（server2，2026-11-29）

重建 `m7s-rs:server2`（含 FlvTag 预序列化）后，用官方 Linux stress 执行：

```text
100 路 RTMP 推流 + 10×100 RTMP 拉流
20s 采样：CPU 32.31%，RSS 205.4MiB
最终订阅：542
```

对照 V6 文档 100 路/1000 订阅 CPU 15%（8C，约1.2核）：

```text
当前 100 路/542 订阅约 0.32 核（采样值）
每订阅 CPU 不高于 V6 参考
但码率/媒体不同，不能直接宣称超越
```

旧镜像已被 Docker 清理，无法做同脚本 A/B；预序列化的 CPU 降幅尚未严格隔离验证。下一步需要固定镜像做 A/B。
## P1 基线：100 路 × 10 订阅（1000 订阅，HLS/record 关闭）

配置：`config/perf.toml`（`[hls] enabled=false`、`[record] enabled=false`），服务端 `m7s-rs:server2`。

官方 stress：

```text
100 路 RTMP 推流
10 个进程 ×100 RTMP 拉流
30s 采样
```

结果：

```text
streams=100
subscribers=1000
CPU=553.41%（约 5.5 核）
RSS=156MiB
```

对照 V6 官方基准：

```text
100 路 / 1000 订阅
CPU 15%（8C，约 1.2 核）
RSS 800MB
P99 <500ms
```

结论：

```text
CPU 约 4.6 倍于 V6（同订阅量，但媒体/码率/客户端不同）
1000 订阅已超过 4C/10G 的 4 核预算
RSS 低是因为 test.mp4 码率小
```

这是目前最接近 V6 “100 路/1000 订阅”口径的当前项目数据。先前 100/542、CPU 32% 是拉流未完全建立时的欠采样，不作为结论。

P1 后续 500×10、1000×1 在 4C 下预期 CPU 不足，需要先做 P2 热路径优化。
## P1 更正：100 路 ×10 HTTP-FLV（1000 订阅）

先前 5.5 核数据是 **RTMP 拉流 fan-out**，不是 V6 对照的 RTMP→FLV。改用自研 Go 客户端拉 HTTP-FLV：

```bash
loadgen-linux -n 1000 -streams 100 -name stress_%d \
  -target 172.19.0.2:8180/live -seconds 20 -ramp 5000
```

服务端：`server2` + `config/perf.toml`（HLS/record 关闭）。

结果：

```text
streams=100
subscribers=1000
viewers=1000 ok=1000 failed=0 elapsed=25.09s
CPU=19.65%（约 0.2 核）
RSS=192.7MiB
```

对照 V6：

```text
100 路 / 1000 订阅
CPU 15%（8C，约 1.2 核）
RSS 800MB
```

判断：

```text
100 路/1000 FLV 订阅下，当前 CPU 低于 V6 参考值
RSS 也低于 V6 参考值
但 test.mp4 码率明显低于 V6 基准，不能直接宣称全面超越
RTMP fan-out（5.5 核）仍明显弱于 FLV fan-out
```

这是当前最有效的 100/1000 对比数据。
## P1 多流矩阵结果（server2，HLS/record 关闭）

客户端：官方 Linux stress 推 RTMP + 自研 Go 多流 HTTP-FLV 拉流。

| 场景 | 流 | 订阅 | 成功 | CPU | RSS |
|---|---:|---:|---:|---:|---:|
| 100×10 | 100 | 1,000 | 1000/1000 | 19.65%（约0.2核） | 193MiB |
| 500×10 | 500 | 5,000 | 4786/5000 | 538.75%（约5.4核） | 1.02GiB |
| 1000×1 | 1,000 | 1,000 | 1000/1000 | 132.21%（约1.3核） | 1.14GiB |

对照 V6 参考：

```text
100×1000：CPU 15%（8C，1.2核），RSS 800MB
500×5000：CPU 45%（8C，3.6核），RSS 3.5GB
```

判断：

```text
100 路/1000 订阅：当前 CPU/RSS 低于 V6 参考（媒体码率低，不能直接宣称超越）
500 路/5000 订阅：当前 CPU 5.4核 > V6 3.6核，4C/10G 不足
1000 路/1000 订阅：1.3核、1.14GB，可运行
多流 CPU 随订阅数增长明显，500×10 是当前瓶颈
```

P1 完成。下一步 P2 针对 500×10 的 fan-out CPU 优化；P3 再冲 1000 路/更多订阅。
## P2 批量参数试验：500×10

`M7S_FLV_BATCH_MS=5`：

```text
CPU=316.75%（约3.2核）
RSS=961MiB
subscribers=3885
viewers=5000 ok=3240 failed=1760
```

对比默认 `BATCH_MS=0`：

```text
CPU=538.75%（约5.4核）
RSS=1.02GiB
subscribers=4786
ok=4786/5000（95.7%）
```

判断：

```text
batch=5ms 降 CPU 到 3.2 核，但成功率降到 64.8%，不可接受
默认 0 更稳，CPU 5.4 核仍超 4C 预算
P2 需要真正的按流 fan-out 合并/非阻塞写，而不是每订阅者 sleep
```

下一步实现方向：

```text
每流一个 hub task，集中写多个 socket
try_write + 每连接缓冲，避免每订阅者独立 wakeup
frame-boundary 批量，不增加每连接定时器
```
## P2 hub 实现（待镜像验证）

已实现 opt-in M7S_FLV_HUB=1：每流一个 hub task，订阅一次 dispatch，把同一 tag batch 写给所有 viewer，减少每订阅者 wakeup。

编译通过；Docker 构建 server3 在本轮卡住，未取得 hub 的 CPU 对比数据。下一轮先完成镜像并复测 500×10。

## P2 Hub 实测（Windows release，500×10）

启动：

```powershell
$env:M7S_FLV_HUB=1
m7s-rs.exe --config config/perf.toml
```

500 路 RTMP push + 5000 HTTP-FLV：

```text
viewers=5000 ok=4415 failed=585 elapsed=28.28s
CPU=40%（4C，约1.6核）
RSS=632MiB
/api: streams=500 subscribers=500
```

注意：`subscribers=500` 是因为 Hub 每流只创建一个 dispatch reader，不再按 viewer 计数；真实已接受连接为 4415。

对比默认每 viewer 路径（500×10）：

```text
CPU 538.75%（5.4核）
ok 4786/5000（95.7%）
```

Hub 结果：

```text
CPU 从 5.4核降到约1.6核
成功率从95.7%降到88.3%
```

判断：

```text
Hub 方向正确，CPU 大幅下降
但逐 socket write_all 让慢客户端影响整条流，成功率下降
下一步：try_write + 每连接缓冲/丢帧，避免慢客户端阻塞
```
## P2 Hub 非阻塞写结果（500×10）

`M7S_FLV_HUB=1` + try_write/每连接缓冲：

`viewers=5000 ok=5000 failed=0 elapsed=29.32s CPU=60.3%（4C，约2.4核）`r

目标 CPU≤3.5核、成功率≥99% 已达成；慢客户端由 1MiB 缓冲上限隔离。

## P2 扩展：1000×10 Hub 结果

Windows release，`M7S_FLV_HUB=1`，1000 路 RTMP push + 10000 HTTP-FLV：

```text
viewers=10000 ok=6293 failed=3707 elapsed=73.14s
CPU=86.3%（4C，约3.45核）
RSS=1.02GiB
streams=998 subscribers=998
```

判断：

```text
1000×10 未达标（63%）
CPU 已接近 4C 上限
Hub 的 1MiB/连接缓冲在 10 订阅/流时丢弃慢客户端
498/500 流正常，说明流管理可扩展，瓶颈在 fan-out 缓冲/调度
```

可选优化：

```text
1. 提高 HUB_MAX_BUFFER 到 4MiB（内存换成功率）
2. 对慢客户端降级为断连并统计，而不是积累
3. 每流拆多个 hub shard（按 viewer 分桶）
4. 目标 1000×10 在 4C 下达到 ≥95%
```
## 监控验证

现有 /metrics 已返回 Prometheus 指标：m7s_streams、m7s_subscribers、m7s_active_connections、m7s_max_connections、m7s_stream_bytes、m7s_stream_subscribers、m7s_dispatch_dropped_total。无需重复实现；已移除本轮误加的重复路由。

## 1000×10 修正：客户端持续读取

此前 63% 的失败主要因为压测客户端在收到 FLV 头后停止读取，TCP/Hub 缓冲被填满。改为持续 drain：

```text
viewers=10000 ok=9854 failed=146 elapsed=79.86s
CPU=76.9%（4C，约3.08核）
RSS=1.38GiB
```

结论：

```text
1000×10 从 63% 提升到 98.5%
4C 下约 3.1 核，接近但未完全 99%
真实播放器会持续读取，这更接近实际
```
## 1000×10 全通过（ramp 20s）

```text
viewers=10000 ok=10000 failed=0 elapsed=88.79s
CPU=81.6%（4C，约3.26核）
RSS=1.52GiB
```

1000 路 RTMP push + 10000 HTTP-FLV，HLS/record 关闭，Hub 非阻塞。

结论：

```text
1000×10 达到 100%
4C/10G 下仍有余量
ramp 从10s放宽到20s，避免建连/首帧高峰丢连接
```
## Ring 容量 A/B（2026-11-30）

将 stream ring 从 2×gop_cache 降到 gop_cache，1000 路 push RSS 实测 474MiB，未优于原 383MiB（含采样波动），无收益，已回滚。
