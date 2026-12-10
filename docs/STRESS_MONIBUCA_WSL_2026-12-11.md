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
