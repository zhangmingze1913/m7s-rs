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