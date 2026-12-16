# Release Gate 实测（2026-12-14，v0.8.11）

## 命令

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\release_check.ps1 -Version 0.8.11
```

## 结果

```text
release_check: version 0.8.11
...
test result: ok. 360 passed; 0 failed; ...
release_check: READY
```

## 覆盖

- Cargo.toml 版本匹配 0.8.11；
- `cargo fmt --all -- --check` 通过；
- `cargo clippy --workspace --all-targets -- -D warnings` 通过；
- `cargo test --workspace`：360 passed、0 failed；
- 工作区干净。

## 备注

- 测试日志中 WebRTC ICE 候选告警来自测试机器多网卡/虚拟网卡，不影响结果；
- `whep_h265` 等测试需要 ffmpeg（已存在于测试环境），通过。

## 结论

- 发布门禁脚本可用；
- 当前代码通过完整发布门禁；
- 1.0 发布时对最终版本重复该命令即可。
