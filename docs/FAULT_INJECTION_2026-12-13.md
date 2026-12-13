# 故障注入与恢复验证（2026-12-13）

## 1. HTTP 畸形请求

脚本/测试：`tests/http_faults.rs`

- 非法方法 `BAD` → 405；
- 部分请求后 EOF；
- 错误 API body；
- 随后 `/api/summary` 仍返回 200。

结论：HTTP 连接错误不会拖垮监听器。

## 2. publisher 断开清理

Windows 本地服务 + 2 路 RTMP 推流：

```text
during=2
after30s=0        # 修复后
server_alive=True
[INFO m7s_rs] removed 2 idle stream(s)
```

- `server.idle_timeout` 默认 30 s；
- 无订阅者且 30 s 无新帧的流被清理。

修复前：kill publisher 后流一直保留（after35=2）。

## 3. 活跃观众保护

1 路推流 + 1 个 FLV 观众：

```text
before=1
publisher 断开后 35 s，viewer_alive=True → after_pub_gone_35=1
viewer 断开后 35 s → after_viewer_gone_35=0
server_alive=True
```

结论：idle 清理不会删除仍有观众的流；观众离开后按超时清理。

## 4. 服务存活

所有场景结束后服务进程保持运行，无 panic/ERROR。

## 5. 边界保护（v0.8.2）

- paused 流不会被 idle 清理（避免 resume 时流已不存在）；
- 删除流时同步删除指向它的 alias，避免悬空别名。

## 6. 存储失败（v0.8.4）

- 配置 `M7S_RECORD_DIR=Z:\nonexistent-record-dir`，开启录像；
- 推流后服务记录 WARN `record dir ... os error 3`；
- API 仍返回 200，服务保持存活。

## 7. 上游网络失败（v0.8.4）

- 启动一个指向 `rtsp://127.0.0.1:1/none` 的 pull proxy；
- 返回 id=1、进入重试，服务存活，API 正常；
- streams=0，无崩溃。

## 8. 尚未覆盖

- 物理断网/网络分区；
- 磁盘满；
- 进程崩溃恢复；
- 上游平台/数据库断连。
