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
