# WSL2 Linux 官方 stress 性能测试（2026-12-11）

## 环境

| 项 | 值 |
|---|---|
| 宿主机 | Windows 10/11，4 vCPU（i5-4210M），约 9.7 GiB 可用 |
| WSL | Ubuntu 26.04 LTS，WSL2 内核 6.18.58.1 |
| Rust | 1.100.1，release profile |
| 二进制 | `/home/administrator/m7s-target/release/m7s-rs` |
| 配置 | `config/perf_stress.toml`（关闭 record，默认协议监听） |
| 压测工具 | 官方 `stress.exe`（Windows），经 WSL NAT 访问 `172.30.152.156` |
| 干净环境 | 旧 `m7s-rs`/`stress` 全部结束；WSL 服务端新进程；Windows 压测新进程 |

## 测试方法

1. WSL 内从源码构建 release：
   `CARGO_TARGET_DIR=/home/administrator/m7s-target cargo build --release -p m7s-rs`
2. 启动 WSL 服务端（HTTPS/RTMP 端口 0.0.0.0）；
3. Windows 官方 stress UI `:18887`，API 启动：
   - push 100：`rtmp://172.30.152.156:1935/live/wq_%d`
   - pull 100：`http://172.30.152.156:8180/flv/live/wq_0.flv`
4. 拉流 active 后，从 WSL `/proc/<pid>/stat` 取 utime+stime 5s 差值，`/proc/<pid>/status` 取 VmRSS。

## 结果（100 推 / 100 拉）

| 指标 | 值 |
|---|---|
| push active / failed | 100 / 0 |
| pull active / failed | 100 / 0 |
| push 码率 | 约 11.15 Mbps |
| pull 码率 | 约 10.89 Mbps |
| WSL 服务端 RSS | 52,116 KiB（约 51 MiB） |
| WSL 服务端 CPU（5s） | 310 ticks ≈ 3.10s |
| `/api/summary` | streams=100, subscribers=100 |
| 空闲基线 | 2 ticks / 5s |

## 观察与结论

- 功能正确性：100/100 推拉全部成功，Linux release 构建可运行。
- 该负载下 WSL 服务端 CPU 约 3.1s/5s（约 62% 单核），而此前 Windows 原生同规模采样约 0.16–0.45s/5s。差异可能来自：
  - Windows→WSL NAT/虚拟网卡路径的 TCP 处理开销；
  - WSL 的 CPU 计时/调度差异；
  - Linux 网络栈下 HTTP-FLV hub 的小包写放大。
- 本次属于**跨 VM 网络性能测试**，不能直接作为 Linux 原生上限；需要 Linux 宿主机网络（非 WSL NAT）复测后才能定位是否服务端热点。
- 建议下一步：在 WSL 内用 loopback 压测（需要 Linux 版 stress 或脚本客户端），或使用 Kiri/独立 Linux 主机，区分网络路径与服务端 CPU。

## 复现命令

```bash
# WSL 内构建
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
export CARGO_TARGET_DIR=/home/administrator/m7s-target
source /home/administrator/.cargo/env
cargo build --release -p m7s-rs
/home/administrator/m7s-target/release/m7s-rs --config config/perf_stress.toml --duration 180
```

Windows stress 使用 `tools/stress/stress.exe`，API 目标为 WSL IP。

## 5. WSL loopback 隔离测试（100 HTTP-FLV 拉流）

为区分 NAT 与服务端 CPU，使用 WSL 内 Python 客户端对 `127.0.0.1:8180` 建立 100 个 HTTP-FLV 连接：

```text
python3 tools/wsl_flv_pull.py http://127.0.0.1:8180/flv/live/src.flv 100 20
connected=100 failed=0 bytes=30180654
```

服务端采样（同一次运行）：

| 指标 | 值 |
|---|---|
| 源流 | 1 路 RTMP（Windows → WSL） |
| 拉流 | 100 HTTP-FLV（WSL loopback） |
| RSS | 16,096 KiB |
| CPU（5s） | 70 ticks ≈ 0.70s |
| `/api/summary` | streams=1, subscribers=100 |

结论：

- HTTP-FLV hub 在 Linux loopback 下 100 订阅者约 **0.7s/5s（约 14% 单核）**、RSS 16 MiB；
- 此前跨 NAT 的 3.1s/5s 主要来自 **100 路 RTMP 推流跨 Windows→WSL 虚拟网络**，不是 HTTP-FLV 广播热点；
- 服务端代码在 Linux loopback 下无明显需要立即优化的热点；后续应在独立 Linux 主机做原生推流压测。
## 6. WSL loopback 100 路 RTMP 推流（原生 Linux 客户端）

为隔离 Windows→WSL NAT，新增 Rust 本地推流压测工具 `examples/rtmp_push_load.rs`，在 WSL 内直接向 `127.0.0.1:1935` 建立 100 路 RTMP 推流：

```bash
rtmp_push_load rtmp://127.0.0.1:1935/live/load_%d 100 25
```

服务端采样（WSL release）：

| 指标 | 值 |
|---|---|
| 推流 | 100 路 RTMP（WSL loopback） |
| RSS | 18,704 KiB |
| CPU（5s） | 44 ticks ≈ 0.44s（约 9% 单核） |
| `/api/summary` | streams=100 |

对比：

- WSL loopback 100 推：0.44s/5s；
- WSL loopback 100 拉 +1 推：0.70s/5s；
- Windows→WSL NAT 100 推 +100 拉：3.10s/5s。

结论：RTMP 推流与 HTTP-FLV 拉流在 Linux 本机路径下都只有个位数到 14% 单核开销，跨 VM NAT 才是上一轮 CPU 偏高的主因；服务端数据面无需针对该场景做紧急优化。
## 7. v0.6.59 性能回归（干净环境）

- 旧 `m7s-rs`/`stress`/`rtmp_push_load` 全部结束；
- WSL 服务端新进程，Windows 官方 stress 新进程；
- 结果：

| 场景 | 结果 |
|---|---|
| Windows→WSL 100 推 +100 拉 | 100/0，100/0；11.15 / 10.84 Mbps；RSS 51,440 KiB；CPU 322 ticks/5s |
| WSL loopback 100 RTMP 推流 | streams=100；RSS 19,072 KiB；CPU 36 ticks/5s |

对比 v0.6.54：跨 NAT 310→322 ticks（同一量级），loopback 推流 44→36 ticks，无性能回退。
## 8. v0.6.70 性能回归（干净环境）

- 重新构建 WSL release；
- 结束旧服务/压测进程后启动新服务；
- 结果：

| 场景 | 结果 |
|---|---|
| Windows→WSL 100 推 +100 拉 | 100/0，100/0；11.17 / 10.90 Mbps；RSS 51,980 KiB；CPU 315 ticks/5s |
| WSL loopback 100 RTMP 推流 | streams=100；RSS 20,868 KiB；CPU 43 ticks/5s |

对比 v0.6.59：跨 NAT 322→315 ticks，loopback 36→43 ticks，均在测量波动范围内，无性能回退。
## 9. v0.6.86 性能回归（干净环境，WSL loopback）

- 重新构建 WSL release（m7s-rs + rtmp_push_load）；
- 启动全新服务进程，测试结束后 kill；
- 场景：WSL 本机 loopback 100 路 RTMP 推流 × 5s。

| 指标 | 值 |
|---|---|
| 推流 | 100 路 RTMP（WSL loopback） |
| 客户端 | push_clients=100, elapsed=5.00s |
| RSS | 14,628 -> 19,236 KiB |
| CPU（5s） | 48 ticks ≈ 0.48s（约 10% 单核） |
| /api/streams | streams=100 保持在线 |

对比 v0.6.70：loopback 43 -> 48 ticks，属于测量波动范围，无数据面性能回退。

Python 拉流压测本轮未重复（数据面代码自 v0.6.70 未改动）；跨 VM NAT 基准仍受 Windows 10/WSL mirrored 限制。
## 10. v0.6.89 全链路压测与优化（干净环境）

场景：100 路 RTMP 推流（4 KB/帧 × 40 ms，约 0.8 Mbps/路，合计约 80 Mbps）
+ 100 路 HTTP-FLV 拉流，20 s；WSL loopback，release 构建。

| 指标 | 优化前 v0.6.88 | 优化后 v0.6.89 |
|---|---|---|
| CPU | 428 ticks / 20 s | 280 ticks / 20 s（-34.6%） |
| FLV 拉流输出 | 117.5 MB / 12 s | 118.1 MB / 12 s |
| RSS 峰值 | 214 MB | 216 MB |
| 推流在线 | 100/100 | 100/100 |
| 拉流连接 | 100/100 | 100/100 |
| /api/streams | 1.7–2.4 ms | 1.8–2.4 ms |

场景拆分（优化后）：

| 场景 | CPU / 20 s |
|---|---|
| 100 路推流 | 175–233 ticks |
| 1 路推流 + 100 路拉流 | 94–128 ticks |
| 100 路推流 + 100 路拉流 | 280–306 ticks |

优化：

1. RTMP 读路径增加 64 KiB BufReader，消除逐字节 socket 读；
2. GOP ring 从 2×gop_cache 降为 1×（快照最多只读 gop_cache 个 tag）；
3. tmp_push_load 增加帧大小/帧间隔参数，支持真实码率全链路压测；
4. 新增脚本：	ools/fullchain_real_wsl.sh、	ools/bench_scenarios_wsl.sh、	ools/thread_profile_wsl.sh。

说明：RSS 216 MB 为 100 个流 GOP 缓存与分配器高水位，约 2.1 MB/流；ring 1× 已限制长时运行保留上限。
warnings=100 为默认录像目录复用告警，非数据面错误。
## 11. v0.6.90 全链路压测（关闭录像、干净环境）

压测环境：WSL2 loopback，release；M7S_RECORD_ENABLED=0（避免默认录像干扰数据面），
每次启动全新服务进程，结束立即 kill。

### 场景 A：100 路推 + 100 路拉（每路各拉自己）

- 推流：100 × 4 KB/40 ms ≈ 80 Mbps；
- 拉流：100 个 HTTP-FLV，每流 1 个观众；
- 20 s。

| 指标 | v0.6.89 | v0.6.90 |
|---|---|---|
| CPU | 467 ticks / 20 s | **283 ticks / 20 s（-39.4%）** |
| 拉流输出 | 127.7 MB | 127.6 MB |
| 拉流连接 | 100/100 | 100/100 |
| RSS 峰值 | 259 MB | 258 MB |
| /api/streams | 1.5–1.7 ms | 1.4–1.5 ms |

### 场景 B：60 s 持续压测（100 推 + 100 拉 40 s）

| 指标 | v0.6.89 | v0.6.90 |
|---|---|---|
| CPU | 2464 ticks / 60 s | **1433 ticks / 60 s（-41.8%）** |
| RSS 峰值 | 347 MB | 343 MB |
| 推流/拉流 | 100/100、100/100 | 100/100、100/100 |

时间线（v0.6.90）：RSS 在 5 s 内升至约 105 MB，20–35 s 稳定约 237 MB，
拉流断开后升至高水位约 343 MB 并保持稳定，无持续增长；CPU 无累积上涨。

### 优化项（v0.6.90）

1. **HTTP-FLV 不再缓存每条 tag 的序列化字节**：直接 write_to(&mut out) 写入合并缓冲，
   去掉 ring 内 tag 的约 2× 内存与首次序列化分配；单观众场景 CPU 降约 39%；
2. RTMP 读 64 KiB 缓冲（v0.6.89）继续生效；
3. GOP ring 1× 容量（v0.6.89）限制长时运行保留上限；
4. 压测脚本支持按流拉取（%d）与逐 5 s RSS/CPU 时间线。

### 1.0 判断

见 docs/RELEASE_1_0_ASSESSMENT.md：单机中小规模直播达到 **1.0.0-rc1**；
100 路场景 RSS 约 3.4 MB/流，1K/5K/10K 需独立 Linux 硬件复测后再定 1.0 正式版。