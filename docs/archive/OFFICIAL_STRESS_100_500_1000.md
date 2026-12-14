# Monibuca v6 官方 stress：100/500/1000 路复现

日期：2026-11-30

## 工具

- Monibuca v6 官方 `stress` Windows amd64（Beta）
- 媒体：`test.mp4`（H.264/AAC，3s）
- 服务端：当前项目 release，`config/perf.toml`（HLS/record 关闭）
- 推流 URL：`rtmp://127.0.0.1:1935/live/stress_%d`

## 命令

```powershell
stress.exe --push N `
  --push-url rtmp://127.0.0.1:1935/live/stress_%d `
  --push-file test.mp4 --duration 20 --no-serve
```

## 结果

| 路数 | `/api/streams` | 服务端 CPU 秒 | RSS |
|---:|---:|---:|---:|
| 100 | **100** | 0.47s | 59MiB |
| 500 | **500** | 4.98s | 243MiB |
| 1000 | **1000** | 5.47s | 383MiB |

三个规模均成功创建对应路数，官方 stress 推流复现完成。

## 结论

```text
Monibuca v6 官方 stress 可稳定推 100/500/1000 路 RTMP
当前项目可接收 100/500/1000 路并正确注册
1000 路推流服务端 RSS 约 383MiB
```

拉流侧说明：

```text
官方 stress 的 HTTP-FLV 拉流驱动在本机未真正 spawn，
此前拉流使用自研 Go 多流 FLV 客户端；
本次仅验证官方 stress 推流 100/500/1000 路。
```
