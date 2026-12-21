# Changelog

All notable changes to this project are documented in this file.

## [0.1.0] - Unreleased (public alpha)

### Added
- Workspace-wide CI: formatting, clippy, tests on Linux/macOS/Windows, MSRV
  check (Rust 1.85), example-app gate and `trel new` scaffold end-to-end check.
- crates.io metadata (descriptions, keywords, categories, repository) and
  versioned workspace dependencies.
- Per-process authentication token, same-origin `Host`/`Origin` checks,
  `Content-Type` enforcement, 256 KiB body limit and clickjacking headers for
  the interactive preview server (`trel preview --serve`).
- Bounded session history: the most recent 256 semantic-tree snapshots and
  10,000 log entries are retained to keep long-running sessions bounded.
- Bounded session protocol reads: 1 MiB line limit and 30 second idle timeout.
- Spec diagnostics for unsupported values: `TREL-SPEC-0013` (custom `app.theme`)
  and `TREL-SPEC-0014` (non-`memory` `app.store`).
- `route` is now exported in the generated `capabilities.json` manifest.
- `CHANGELOG.md`.

### Robustness (security & lifecycle)
- Session server handles each client connection on its own worker thread and
  serializes requests through the session thread, so a slow or idle client
  cannot block other clients.
- `trel run` now runs `cargo build --bin <session>` and spawns the executable
  directly instead of `cargo run`, records the real session pid, and cleans up
  stale descriptors/socket files left by crashed sessions.
- `trel stop` removes stale descriptor/socket files and falls back to
  `kill -TERM`/`kill -KILL` for the recorded pid when RPC shutdown is
  unreachable.
- Session RPC client applies 30 second read/write timeouts; the interactive
  preview server applies 10 second read/write timeouts.

### Changed
- `trel new` now pins the `trel` dependency to the CLI's release version by
  default (`trel = "0.1.0"`); use `--trel-path` for local development.
- Declared MSRV raised from 1.80 to 1.85 to match the locked dependency tree.
- CLI builds on Windows; session commands fail with a clear Unix-socket
  message instead of failing to compile.

### Fixed
- License metadata now consistently points to MIT (README, Cargo metadata,
  LICENSE).
- Windows: drift checks, semantic snapshots and spec tests now normalize
  CRLF/LF line endings; generated code is clippy-clean (derive `Default` on
  enums, `.unwrap_or_default()`, no `format!` around literals).
