# m7s-rs 1.0 发布流程

## 1. 发布前检查

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools/release_check.ps1 -Version 1.0.0
```

脚本执行：

- Cargo.toml 版本匹配；
- `cargo fmt --check`；
- clippy `-D warnings`；
- 全量测试（360+）；
- 工作区干净。

## 2. 外部验证

- 24 h soak 完成，`soak_health.mjs` 返回 `ok: true`；
- 浏览器 E2E：WHEP/WHIP/BatchV2/FLV/HLS；
- 1K/5K/10K 并发达标；
- HLS/RTSP/SRT 协议测试；
- 故障注入记录；
- 已知限制文档已更新。

## 3. 版本与提交

```bash
# Cargo.toml / README 状态改为 1.0.0
git add -A
git commit -m "release: v1.0.0"
git tag -a v1.0.0 -m "m7s-rs v1.0.0"
git push origin main
git push origin v1.0.0
```

## 4. Release Notes

- 使用 `docs/RELEASE_NOTES_1_0_DRAFT.md` 定稿；
- 明确：
  - gop_cache 默认 256；
  - idle_timeout 默认 30 s；
  - 7 个 501 接口；
  - GB28181 真实设备未验证；
  - Kiri 环境性能波动。

## 5. 回滚

- 保留上一 tag 的二进制/镜像；
- 配置向后兼容；回滚只需替换二进制并重启；
- 若已改 `gop_cache`/`idle_timeout`，确认与旧版本行为一致。

## 6. 发布后

- 观察 RSS/fd/streams 24 h；
- 收集 5xx/501；
- 如有问题发 1.0.1。
