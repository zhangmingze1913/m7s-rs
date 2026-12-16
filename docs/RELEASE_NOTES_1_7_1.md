# m7s-rs v1.7.1 Release Notes

发布日期：2026-12-16。

补丁版本：修复 HTTP 请求体长度解析的大小写/空白兼容问题，补齐浏览器端 v6 WHIP/WHEP 实机回归，
清理剩余死代码标记。

## 修复

### HTTP `Content-Length` 解析健壮性

- `src/http.rs`（主 HTTP 服务）：不再只匹配 `Content-Length: ` / `content-length: ` 两种精确写法，
  改为按 `:` 分割、大小写不敏感并容忍任意空白；
- 同步修复 `m7s-plugin-webrtc` 的 WHEP/WHIP、`m7s-plugin-onvif`、`src/license_server.rs` 的
  `Content-Length` 解析；
- 现象与影响：客户端（如 Chromium fetch）发送小写 `content-length` 或 `Content-Length:6035`
  （无空格）时，服务端可能把请求体截断，导致 SDP 末尾的 `a=candidate` 丢失、WHEP/WHIP ICE
  停留在 `connecting`。修复后请求体完整读取；
- 新增回归：`tests/webrtc_compat.rs` 使用**小写 `content-length` + 分两次写入**发送含候选的 SDP，
  断言上游收到完整 body 与 `a=candidate`/`a=end-of-candidates`。

### 死代码清理

- 移除仓库中全部 `#[allow(dead_code)]`：
  - `cluster::pull_quic`、RTSP `send_rtcp_tcp` 实际在用，去掉多余标记；
  - 删除 RTSP `UdpSetup` 未使用的 `rtcp`/`client_rtcp` 字段与赋值；
  - 删除客服状态中从未构造的 `Online` 变体。
- `src/` 与 `crates/*/src` 中 `allow(dead_code)` 数量为 0。

## 新增验证

- 新增 `tools/whep_v6_probe.html`、`tools/webrtc_v6_proxy_e2e_kiri.sh`：
  - **WHIP via 8180**：ffmpeg WHIP 经 `/webrtc/whip?app=live&stream=v6whip` 推流，
    `/v6/api/streams/live/v6whip` 出现流（代理转发到 8082 成功）；
  - **WHEP via 8180**：Chromium 经 `/webrtc/whep?app=live&stream=src0` 拉流，
    `whep_status=201`、`connectionState=connected`、`inbound_bytes=142893`、
    `inbound_packets=256`（约 17.9 s）；
- 同时验证 WHEP 直连 8081 正常，证明问题在请求体读取而非 ICE/编码链路。

## 验证结果

- 全量测试：**373 passed, 0 failed**；
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；
- `release_check.ps1 -Version 1.7.1` → READY；
- 性能数据面未改动（沿用 v1.7.0 对标结果）。

## 已知限制

同 v1.7.0：`tcpdump` 唯一 501；无 JT1078、官方 Admin/三级上报大盘、ZEGO/Agora；
v6 代理元数据为运行时注册表；配置为 TOML+Env+reload；GB28181/ONVIF 未真机联调。
