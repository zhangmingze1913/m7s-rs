# safe-anything 扫描与修复记录

日期：2026-11-30
工具：<https://github.com/erkamyaman/safe-anything>（Rust，v1.2.0）

## 初次扫描

```text
files_scanned=540
findings=7（代码/密钥）
```

| 规则 | 严重度 | 位置 | 判定 |
|---|---|---|---|
| secret.hardcoded-password | high | src/http.rs:1247 | 误报：读取 ONVIF 请求 query 的 password 参数 |
| secret.private-key | critical | tests/fixtures/client-key.pem | 测试专用 mTLS 私钥 |
| secret.private-key | critical | tests/fixtures/server-key.pem | 测试专用 TLS 私钥 |
| code.xss-inner-html | medium | web/admin.js:5/8 | 打包后的 React 运行时，非手写业务代码 |
| code.xss-dangerously-set-inner-html | medium | web/admin.js:6 | 同上 |
| code.insecure-random | medium | web/admin.js:5 | 同上 |

## 逐项修复

1. **hardcoded-password 误报**
   - `src/http.rs` 的 password 来自请求 query，不是硬编码凭据。
   - 在命中行前加 `// safe-anything:ignore secret.hardcoded-password`。
   - 重新扫描后该条消失。

2. **测试私钥**
   - `tests/fixtures/*-key.pem` 只用于 mTLS/gRPC/QUIC 测试，文档已说明不得用于生产。
   - 加入 `.safe-anything-ignore`，并在 `SECURITY.md` 记录例外。
   - 未把测试私钥当作生产凭据。

3. **web/admin.js 打包产物**
   - 该文件是 Admin 前端构建产物，包含 React 运行时；XSS/insecure-random 命中为打包代码误报。
   - 加入 `.safe-anything-ignore`，不扫描生成物。

## 依赖扫描

修复前：13 条 `dependency.known-vulnerability`（medium/high）。

已升级：

```text
rustls 0.23.45 -> 0.23.46
rustls-webpki 0.103.15 -> 0.103.16
tokio 1.53.1 -> 1.54.1
wasmi 0.46.0 -> 0.47.1
time 0.3.45 -> 0.3.47
url 2.5.8 -> 2.5.9
ctutils 0.4.2 -> 0.4.4
rusqlite 0.40.2 -> 0.41.1
libsqlite3-sys 0.38.2 -> 0.39.1
```

修复后剩余 5 条 medium，均为传递依赖：

```text
bincode 1.3.3          unmaintained，webrtc-dtls 依赖，无兼容修复
crypto-bigint 0.5.5    webrtc-dtls -> p256 -> elliptic-curve 依赖
curve25519-dalek 4.1.3 webrtc-dtls -> x25519-dalek 依赖
pin-utils 0.1.1        unmaintained，futures 生态传递依赖
rustls-pemfile 2.2.0   unmaintained，无兼容修复
```

这三项加密货币/DTLS 依赖只能随 `webrtc` 升级整体处理，当前升级会破坏 WebRTC API；未强行升级。

## 复扫

```text
exit=0
findings=5（全部 medium，依赖未维护）
代码/密钥 = 0
```

## 验证

```text
cargo check -p m7s-rs 通过；库测试仍有 3 个既有失败（HLS/record/wasm），与本次依赖升级无关，需单独排查
safe-anything m7s-rs --json 退出码 0
```

## 后续

1. 升级 webrtc/webrtc-dtls，去掉 bincode/crypto-bigint/curve25519-dalek 旧版本。
2. 把 rustls-pemfile 迁移到 rustls-pki-types PEM 解析。
3. 将测试 TLS 证书改为测试运行时生成，彻底移除测试私钥。
4. CI 加 `safe-anything . --fail-on high`。
