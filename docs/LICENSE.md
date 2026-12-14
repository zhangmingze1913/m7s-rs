# 授权与版本（License / Editions）

## Token 格式

```text
base64url(payload).base64url(HMAC-SHA256(payload))
```

Payload：

```json
{"edition":"pro","expires":2000000000,"seats":10,"customer":"demo"}
```

签名密钥：`M7S_LICENSE_SECRET`。

## 版本限制

| edition | 同时连接上限 | 高级协议（WHEP/WHIP/SRT/WebTransport/ONVIF） | QUIC 集群 |
|---|---:|---|---|
| free / community | 50 | 否 | 否 |
| pro | 1000 | 是 | 否 |
| enterprise | 无限制 | 是 | 是 |

- `seats`：pro/enterprise 的推流/流席位上限；
- `M7S_ENFORCE_LICENSE=1` 时，无有效 pro/enterprise token 的高级协议监听不启动；
- 连接硬上限：`M7S_MAX_CONNECTIONS=N`（HTTP/RTMP/RTSP/gRPC/QUIC/WebTransport/WHEP/WHIP/ONVIF/SRT）；
- `GET /api/license` 返回 `edition/valid/expires/seats/reason/enforced/seats_used`。

## 激活 / 吊销

```text
GET /api/license/activate?token=...
GET /api/license/activate-remote?server=http://license-host/activate&token=...
GET /api/license/revoke
```

- 激活 token 写入 `M7S_LICENSE_FILE`（默认 `data/license.token`）；
- 吊销删除文件与环境变量；
- 内置授权服务：`cargo run --bin license-server`，监听 `M7S_LICENSE_BIND`（默认 `0.0.0.0:8090`）：
  - `POST /activate` 验签返回 token；
  - `POST /revoke` 加入进程内吊销表，吊销后 `activate` 返回 403；
  - `M7S_LICENSE_MAX_ACTIVATIONS=N` 限制成功激活次数，超出返回 429；
  - 吊销表持久化到 `M7S_LICENSE_REVOKED`（默认 `data/license-revoked.json`）。

## 测试

```text
license::edition_tests::official_limits
tests/license_enforcement.rs
tests/license_activate.rs
tests/license_remote.rs
tests/license_server.rs
tests/connection_limit.rs
```

## 限制

- 在线激活/吊销为自建 license-server，未对接第三方计费；
- 多租户隔离/计费未实现；
- 连接硬限制为进程级，不是每租户。
