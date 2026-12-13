# 依赖许可证审计（2026-12-13）

## 范围

- `cargo metadata` 中来源为 crates.io 的全部依赖；
- 共 **417** 个包；
- 工具：`tools/license_audit.mjs`。

## 结果

| 许可证 | 数量 |
|---|---:|
| MIT OR Apache-2.0 | 233 |
| MIT | 48 |
| Apache-2.0 OR MIT | 39 |
| MIT/Apache-2.0 | 28 |
| Unicode-3.0 | 18 |
| Unlicense OR MIT | 8 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 8 |
| BSD-3-Clause | 3 |
| ISC | 3 |
| Apache-2.0 | 3 |
| 其他宽松/双许可 | 26 |

- **缺失 license 字段：0**；
- 仅 GPL/AGPL/SSPL：**0**；
- 存在 `MIT OR Apache-2.0 OR LGPL-2.1-or-later` 双许可包，可按 MIT/Apache 使用；
- 存在 `CDLA-Permissive-2.0`、`Unicode-3.0` 等数据/Unicode 许可证，均为宽松许可。

## 结论

- 依赖树未发现强制 copyleft-only 许可；
- 可继续按 MIT/Apache-2.0 发布；
- 本报告为工程审计，不构成法律意见；正式发布前建议法务复核 `Unicode-3.0` 与 `CDLA-Permissive-2.0` 使用方式。

## 复现

```bash
cargo metadata --offline --format-version 1 > metadata.json
node tools/license_audit.mjs metadata.json
```
