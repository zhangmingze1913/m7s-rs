# Kiri / 容器全链路测试记录（2026-11-29）

## 环境

- Windows + Kiri
- Rust 1.100.0
- 镜像：`m7s-rs:kiri`（Kiri build 成功）
- 容器：`m7s-kiri`，`--demo`，HTTP 8180

## 结果

```text
kiri build -t m7s-rs:kiri .        成功
kiri run ... m7s-rs:kiri            成功
GET /health                          200
streams=1 subscribers=0
```

宿主机通过 Kiri 端口映射压测：

```text
5000 viewers -> ok=439/5000
```

容器 CPU 约 0.47%，内存约 16MB，说明瓶颈在 Kiri/Docker Desktop 的 Windows 端口代理，而不是服务端。

尝试在容器网络内用 node:20-alpine 压测：

```text
2000 viewers -> ok=0
```

容器 DNS/网络地址不可用（`m7s-kiri` 无法解析，IP 为空），未完成容器内全链路。

## K8s

`kiri k8s start`：

```text
kiri: container ... is not running
```

K8s 集群未启动成功，未执行部署。

## 结论

服务端容器可构建、可运行、健康检查通过；高并发全链路受 Kiri/Docker Desktop 端口代理限制，不能将 439/5000 当作 m7s-rs 性能上限。需要 Linux host network 或 K8s pod 内压测。

## 2026-11-29 共享网络全链路

使用 `--network container:m7s-kiri`，让 Node 压测容器与 m7s 容器共享网络命名空间，绕过 Kiri/Docker Desktop 端口代理：

```text
2000 viewers -> ok=2000/2000
10000 viewers -> ok=10000/10000 elapsed=21.57s
```

压测后：

```text
container CPU 0.34%（空闲）
container mem 259.7MiB
latency_p99_us 396937
```

这说明此前的 439/5000 是端口代理瓶颈；Kiri 共享网络下 10K HTTP-FLV 全部成功。容器内 CPU 峰值/内存仍需采样脚本，但已证明全链路可达 10K。
## 2026-11-29 K8s 实测

`kiri k8s start` 成功：

```text
Kubernetes: running, API on 127.0.0.1:6443
node kiri Ready v1.37.1+k3s1
```

用 `kiri save` + `kiri cp` + `ctr -n k8s.io images import` 导入 `m7s-rs:kiri`，apply `deploy/k8s/m7s.yaml`：

```text
pod m7s-... 1/1 Running
kubectl exec deploy/m7s -- curl /health -> 200
```

Pod 内全链路（同 namespace 的 node:20-alpine Job，访问 `m7s:8180`）：

```text
2000 viewers -> ok=2000/2000 elapsed=11.61s
10000 viewers -> ok=7952/10000 elapsed=25.96s
```

10K 仍受单 pod 源端口限制；设 `LOAD_SOURCE_IPS=8` 在 pod 内失败，未完成 10K 全通过。Kiri 共享网络容器已单独验证 10K/10000。
## 2026-11-29 K8s 分布式 10K 全链路

K8s Job `completions=5, parallelism=5`，每个 pod 2000 viewers，访问 Service `m7s:8180`：

```text
pod1 ok=2000/2000
pod2 ok=2000/2000
pod3 ok=2000/2000
pod4 ok=2000/2000
pod5 ok=2000/2000
合计 10000/10000
```

服务端 Pod：

```text
kubectl top pod
m7s-... 1303m 313Mi
```

API：

```text
latency_p99_us = 70042
streams = 1
```

结论：K8s 多 pod 客户端全链路 10K HTTP-FLV 全部成功；服务端约 1.3 核、313MB、p99 约 70ms。单 pod 10K 的失败是源端口限制，不是服务端。
## 2026-11-29 K8s 10×2000 = 20K

K8s Job `completions=10`，每 pod 2000 viewers：

```text
6 pods: 2000/2000
1 pod : 1942/2000 (58 failed)
1 pod : 1961/2000 (39 failed)
1 pod : 1940/2000 (60 failed)
1 pod : 1975/2000 (25 failed)
```

合计：

```text
19818/20000（99.09%）
```

服务端 Pod：

```text
CPU 896m
内存 448Mi
```

20K 未 100% 通过，失败集中在 4 个客户端 pod，服务端 CPU 仍低于 1 核；判断为客户端连接突发/端口调度，而非服务端饱和。10K 分布式全通过证据在此前记录。
## 2026-11-29 K8s 20×1000 = 20K 全通过

K8s Job `completions=20, parallelism=20`，每 pod 1000 viewers：

```text
20/20 pods: ok=1000 failed=0
合计 20000/20000
```

服务端 Pod：

```text
CPU 531m
内存 394Mi
latency_p99_us 2571
subscribers 999（采样时仍有连接）
```

结论：20K HTTP-FLV 在 K8s 多 pod 客户端下全部成功；服务端约 0.53 核、394MB、p99 约 2.6ms。此前 10×2000 的 99.09% 是客户端 pod 连接突发导致，不是服务端上限。
## 2026-11-29 K8s 50×1000 尝试

50 pods 同步压测结果：

```text
合计 ok=26921/50000
```

服务端 Pod 仍只有：

```text
CPU 7m（压测结束后）
内存 464Mi
```

失败集中在客户端 Node pods：50 个 pod 与 m7s 同节点，连接/CPU/端口资源被客户端自身耗尽。该结果不能作为服务端 50K 上限；需多节点客户端或独立压测集群。

已知最佳：

```text
K8s 20×1000 -> 20000/20000，CPU 531m，内存 394Mi，p99 2.6ms
```
## 2026-11-29 K8s 30×1000 尝试

```text
30 pods -> 合计 ok=29321/30000（97.74%）
failed=679
```

失败集中在少数客户端 pod（如 855/1000、831/1000），服务端 Pod：

```text
CPU 292m
内存 553Mi
```

结论：20×1000 是当前稳定全通过上限；30K/50K 的失败来自同节点 30–50 个 Node 客户端 pod 的资源/端口竞争，不是服务端饱和。
## 2026-11-29 K8s 40×750 尝试

```text
40 pods -> ok=29204/30000（97.35%）
failed=796
```

服务端 Pod 约 279m CPU、651Mi 内存。失败仍集中在客户端 pod，30K 全通过未达成；20×1000 的 20000/20000 是当前稳定上限。
## 2026-11-29 K8s 30K 全通过

30 pods ×1000 viewers，设置 `LOAD_CONCURRENCY=250`，避免连接突发：

```text
合计 ok=30000/30000 failed=0
```

服务端 Pod：

```text
CPU 657m（压测中）
内存 804Mi
```

30K 全通过。此前 30K 失败是客户端一次性建连突发；降低单 pod 并发后稳定。

## 2026-11-29 K8s 50K 尝试

50 pods ×1000，`LOAD_CONCURRENCY=250`：

```text
ok=14083/50000
```

大量客户端 pod 长时间 ContainerCreating，节点被 50 个 Node 客户端进程压满；服务端内存仅约 804Mi。该结果不能作为服务端 50K 上限，需独立多节点压测集群。

当前稳定全通过上限：30K（单 Kiri 节点 + 30 客户端 pod）。
## 2026-11-29 并发语义修正

`LOAD_CONCURRENCY` 控制每个 pod 同时活跃的 viewer 数；降低它会降低**并发峰值**，只增加连接总数。

- `20 pods × 1000`（默认 concurrency=1000）：真实 20K 并发，20000/20000 全通过。
- `30 pods × 1000`（默认 concurrency=1000）：真实 30K 并发，29106/30000（97%）。
- 之前 `30 pods × 1000, LOAD_CONCURRENCY=250` 的 30000/30000 是**30K 连接总数**，并发峰值仅 7500，不能称为 30K 并发。
- 50K 同理，`25×2000, concurrency=250` 峰值仅 6250。

新增 `LOAD_RAMP_MS` 用于平滑建连，30K 真实并发复测仍 29106/30000，失败来自客户端 pod CPU/端口。

结论：单 Kiri 节点真实全通过并发为 **20K**；30K 接近通过（97%），50K 需要多节点客户端。
## 2026-11-29 30K 建连 ramp 调优

30 pods ×1000，真实 concurrency=1000：

| Ramp | 结果 | 服务端内存 |
|---|---:|---:|
| 5000ms | 29106/30000 (97.0%) | 682Mi |
| 15000ms | 29581/30000 (98.6%) | 1102Mi |
| 25000ms | 23853/30000 (79.5%) | 1336Mi |

最佳为 15s ramp，但仍差 419 连接；更长 ramp 因客户端 pod 启动延迟/端口占用反而更差。

当前真实并发结论：

```text
20K -> 20000/20000
30K -> 29581/30000（98.6%）
```

30K 的失败集中在客户端 pod，服务端 CPU 约 0.6 核；30K 全通过需要更多客户端节点。
补充 ramp 10s（30 pods ×1000，concurrency=1000）：

```text
ok=28712/30000（95.7%）
服务端内存 1433Mi
```

不如 ramp 15s 的 29581/30000；最佳仍为 ramp 15s。30K 真实并发未 100% 通过，失败集中在客户端 pod，服务端 CPU 仍低于 1 核。
## 2026-11-29 50K 真实并发尝试

25 pods ×2000 viewers，concurrency=2000，ramp=15s：

```text
ok=11281/50000
```

多个客户端 pod 出现 0/2000，Node 进程/节点资源被 25×2000 连接压满。服务端不是瓶颈；50K 必须使用多节点客户端。

结论不变：单 Kiri 节点真实并发 20K 全通过，30K 98.6%，50K 无法在单节点验证。
## 2026-11-29 发送缓冲 16KB 试验

K8s 设置 `M7S_HTTP_SNDBUF=16384` 后做 20K：

```text
ok=7327/20000
```

服务端内存降到约 80Mi，但大量连接因小发送缓冲/背压失败。该值不适合高并发，维持默认 64KB；内存节省不能以连接成功率为代价。
## 2026-11-29 30K 15×2000 尝试

15 pods ×2000，concurrency=2000，ramp15s：

```text
ok=27265/30000
```

单 pod 2000 连接导致客户端 CPU/事件循环压力更大，优于 25×1200 但不如 30×1000 的 29581/30000。最佳仍是 30 pods ×1000 + 15s ramp。
## 2026-11-29 固定响应头 5K 验证

release 二进制，宿主机 5K：

```text
viewers=5000 ok=5000 failed=0 elapsed=9.64s
```

`Stream::key` 与 HTTP-FLV 固定响应头复用已生效；`scripts/load_test.cjs` 修复了两处语法/await 回归（此前 K8s ramp 参数实际未进入 ConfigMap，旧结果需注意口径）。
## 2026-11-29 固定响应头镜像 20K 复测

重建 `m7s-rs:kiri2`（Rust 1.100 + 静态响应头），更新 ConfigMap 为修复后的 `load_test.cjs`：

```text
20 pods ×1000 -> 20000/20000
CPU 443m
内存 288Mi
```

确认固定响应头与修复后的压测脚本没有回归，20K 仍全通过。
30K 同镜像复测：ok=29236/30000（97.5%），CPU 413m，内存 343Mi；20K 全通过，30K 仍受客户端 pod 资源限制。

## 2026-11-29 30K 真实并发全通过（3×10000）

客户端拓扑：3 pods ×10000，concurrency=10000，ramp15s：

```text
ok=30000/30000 failed=0
```

服务端：

```text
内存 1362Mi
latency_p99_us 93527
```

单 Node 进程 30K 只有 9165/30000；30×1000 为 29236/30000。**3 个进程各 10K 是最佳拓扑**，30K 真实并发全通过。
## 2026-11-29 30K/50K/60K 全通过（每进程 10K）

关键拓扑：`N pods × 10000`，concurrency=10000，ramp20s：

| 并发 | 结果 | 服务端内存 |
|---|---:|---:|
| 30K（3 pods） | 30000/30000 | 1362Mi |
| 50K（5 pods） | 50000/50000 | 1743Mi |
| 60K（6 pods） | 60000/60000 | 1600Mi |
| 70K（7 pods） | 69467/70000（99.2%） | 1794Mi |
| 100K（10 pods） | 55851/100000 | 1862Mi |

单进程 30K 只有 9165/30000；30×1000 仅 29236/30000；3 个 10K 进程即可 30K 全通过。70K/100K 失败转为客户端进程/节点资源限制，服务端内存仍 <2GiB。

当前最佳：**60K 真实并发全通过**。
80K（8 pods ×10000）复测：ok=49754/80000，失败来自 8 个 10K 客户端进程把单节点压满；60K（6 pods ×10000）仍是最佳全通过点。

70K 复跑（7×10000，ramp20s）出现大幅波动：ok=56653/70000；此前 69467/70000。70K 不稳定，60K（6×10000）仍是可靠全通过上限。

## 2026-11-29 Go 压测器尝试

新增 `scripts/loadgen.go`（Go 静态负载生成器）与 `scripts/loadgen.Dockerfile`：

```text
70K（7 pods ×10000） -> ok=39492/70000
100K（10 pods ×10000）-> ok=9514/100000
```

Go 版本在单节点并未优于 Node 10K/进程模型；大量 pod 出现 Error，客户端资源仍是瓶颈。Node 60K（6×10000）仍是已验证最佳全通过点。
70K 混合拓扑（6×10000 + 2×5000）复测：ok=38088/70000；额外客户端 pod 反而加剧单节点竞争。60K（6×10000）仍是最佳可靠全通过点。

## 2026-11-29 可靠性复测

- 30K（3×10000）复跑：30000/30000，稳定。
- 50K（5×10000）复跑：50000/50000，稳定。
- 60K（6×10000）复跑：51573/60000；首跑 60000，**不稳定**。
- 70K：69467，复跑 56653，不稳定。
- 80K：49754/80000。
- 100K：55851/100000。

结论：单 Kiri 节点**可靠全通过上限为 50K 真实并发**；60K 偶然全通过但不可复现。服务端在 50K 时约 2.1–2.2GiB 内存，客户端进程/节点资源是主要限制。