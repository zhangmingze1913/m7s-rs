# Release 构建与冒烟验证（2026-12-14，Windows）

## 构建

```text
cargo build --release --offline --workspace --bins
Finished `release` profile [optimized] target in 9m 28s
target/release/m7s-rs.exe: 29,481,984 bytes
```

- release profile：thin LTO、codegen-units=1、strip；
- 构建成功、无 warning。

## Release 二进制冒烟

```text
M7S_HTTP_BIND=127.0.0.1:18090
M7S_RTMP_BIND=127.0.0.1:11945
release_streams=2
release_pull=viewers=2 connected=2 failed=0 headers=2
              bytes=982126 read_errors=0 max_connect_ms=3
server_alive=True
```

- 2 路 RTMP 推流 → 2 路 HTTP-FLV；
- 读取 982 KB，0 错误；
- 最大建连 3 ms；
- 服务存活。

## 结论

- release 构建与优化配置可用；
- release 二进制推拉链路正常；
- 1.0 发布前只需在最终版本上重复该冒烟。
