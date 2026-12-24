#!/usr/bin/env sh
# Unified local check entry: mirrors the checks in .github/workflows/ci.yml.
set -eu

# examples/tasks contains generated code that must match `trel gen` byte-for-byte,
# so rustfmt is checked on the library/CLI crates only (same as CI).
cargo fmt \
  -p trel -p trel-core -p trel-theme -p trel-render-html -p trel-spec \
  -p trel-codegen -p trel-runtime -p trel-test -p trel-proto -p trel-macros \
  -p trel-cli -- --check

cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build -p trel-cli --locked

cd examples/tasks
../../target/debug/trel check
../../target/debug/trel test
