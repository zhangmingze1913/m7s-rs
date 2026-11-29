# 三语言压测客户端状态

## Go

- 文件：`scripts/loadgen.go`
- 构建：`CGO_ENABLED=0 GOOS=linux GOARCH=amd64 go build -o loadgen-linux scripts/loadgen.go`
- 镜像：`scripts/loadgen.Dockerfile`
- 已实测：70K/100K 结果见 `KIRI_CONTAINER_TEST.md`。

## C

- 文件：`scripts/loadgen.c`
- 设计：epoll 非阻塞 connect/read、`TCP_NODELAY`、ramp、定时关闭。
- 镜像：`scripts/loadgen-c.Dockerfile`（gcc:13-bookworm 静态编译）。
- 状态：源码完成；Kiri 引擎掉线后未能构建/实测。

## C++

- 计划：epoll + `std::vector` 状态机，与 C 版本同拓扑。
- 状态：尚未实现/实测。

## 客户端优化方向

```text
系统：epoll、非阻塞 fd、ulimit、SO_REUSEADDR
硬件：多进程分散 CPU，避免单事件循环
网络：TCP_NODELAY、合理 SO_SNDBUF、多源 IP
应用：ramp 建连、批量状态机、避免每连接线程
```

## 当前阻塞

`kiri daemon/build` 报 Docker API `npipe:////./pipe/kiri` 不存在；Kiri 引擎未启动，无法构建 C/C++ 镜像，也无法在 Kiri 中完成三语言压测。

## 2026-11-29 C 镜像构建

`m7s-loadgen-c:local` 构建成功（528kB）。但 Kiri Docker 网络无法访问 Windows 宿主 m7s：`host.docker.internal`、WLAN IP、WSL 网关均连接失败；K8s 未创建、服务端镜像不在 containerd。C 客户端未取得有效压测结果。

## 2026-11-29 三语言容器实测

Kiri Docker 网络 bench，服务端 `m7s-server`：

| 客户端 | 并发 | 结果 |
|---|---:|---:|
| C epoll | 10000 | 10000/10000，13.65s |
| C++ epoll | 10000 | 10000/10000，14.00s |
| Go | 10000 | 10000/10000，13.06s |

服务端 10K 内存约 577MiB；C++ 与 Go 同时各 10K（合计 20K）也全部成功，内存约 828MiB。

C 客户端并发运行测试时多次无 stdout 输出（exit 0），单独 10K 曾成功；该并发异常仍需排查，因此不宣称三语言同时 30K 全通过。

客户端优化：

```text
C/C++：epoll 非阻塞、TCP_NODELAY、ramp、连接/HOLD 状态机
Go：goroutine + ramp + buffered reader
系统：独立容器、多进程分散
网络：TCP_NODELAY、每容器 10K 端口上限内
应用：批量状态机、避免每连接线程
```
## 2026-11-29 100K C 多容器尝试

10 个 C 容器 ×10K 同时启动后客户端长时间无输出/未退出，仅 1 个容器在 9 分钟后有输出；无法得到有效 100K 聚合结果。百万连接在单 Kiri 节点上受端口、fd、内存和客户端进程限制，不能在本机验证。

## 2026-11-29 修复后三语言结果

- C：10000/10000，13.66s
- C++：10000/10000，13.64s
- Go：10000/10000，13.06s
- C++ + Go 同时 20K：20000/20000，内存约 870MiB

C 与 C++ 同时再叠加 Go 时，C 容器多次无 stdout 输出（其余两语言 20K 全通过）；C 单跑正常。该并发异常仍需排查，因此不宣称三语言同时 30K 全通过。

C/C++ 增加硬超时/未关闭连接清理，避免客户端无限挂起。
## 2026-11-29 C 双容器复测

服务端确认运行后，两个 C 容器各 10K：一个输出 9933/10000，另一个无 stdout；C 客户端并发仍不稳定。三语言同时 30K 不能宣称通过。

## 2026-11-29 C++ 100K 多容器尝试

10 个 C++ 容器 ×10K：合计 ok=27297 failed=73097，服务端内存 645MiB。单节点客户端端口/容器调度仍是瓶颈，100K 未通过；1M 更不可在单节点验证。

## 2026-11-29 50K/100K Docker bridge 结果

Docker bridge 下多容器：C++ 5×10K -> 17590/50000；Go 5×10K -> 22303/50000；C++ 10×10K -> 27297/100000。单容器 10K 正常，多容器受 Docker Desktop/Kiri bridge conntrack 限制；50K 只有 K8s pod 网络曾全通过。
