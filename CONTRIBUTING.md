# Contributing to m7s-rs

Thanks for your interest. m7s-rs is an independent MIT-licensed Rust media server;
contributions should keep the public v5/v6 API behavior stable and the hot paths fast.

## Development setup

- Rust 1.94 (edition 2024); tested on Windows and Linux (Kiri/Alpine).
- Optional media tool: `ffmpeg` (system or `node_modules/ffmpeg-static/ffmpeg.exe`) for E2E tests.
- Build:

```bash
cargo build --release -p m7s-rs --bin m7s-rs
./target/release/m7s-rs --config config/server.toml
```

## Before opening a PR

Run the same checks as the release gate:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
powershell -NoProfile -ExecutionPolicy Bypass -File tools/release_check.ps1 -Version <version>
```

Guidelines:

- Keep changes focused; do not mix refactors with behavior changes in one PR.
- Preserve compatibility:
  - v5/Apifox routes under `/api/*` keep the `{code,message,data}` envelope;
  - v6 routes under `/v6/api/*` and `/config/*` follow the shapes in `docs/COMPATIBILITY.md`.
- Hot-path changes (`src/http_flv.rs`, `src/stream.rs`, `src/dispatcher.rs`,
  `src/ring.rs`) require before/after benchmark evidence (see `tools/fullchain_kiri.sh`,
  `tools/concurrency_kiri.sh`, `tools/head_to_head_v6_kiri.sh`).
- Do not hard-code recorded values in ports or tests; add regression tests for fixes.
- No new `unsafe` without a `SAFETY` comment and a clear justification.
- Update docs (`README.md`, `docs/README.md`, `CHANGELOG.md`, Release Notes) in the same PR.

## Commit style

Use imperative summaries, e.g. `fix(hls): ...`, `feat(v6): ...`, `docs: ...`.
Reference the affected protocol/API in the body when useful.

## Reporting bugs

Include:

- m7s-rs version / commit, OS, CPU/memory;
- minimal config (redact secrets), steps to reproduce;
- relevant logs and `GET /api/summary`, `/api/streams`, `/metrics`;
- whether it reproduces against the latest `main`.

## Security

See [SECURITY.md](SECURITY.md). Do not open public issues for auth bypass, path traversal,
or remote crash reports before coordinating.
