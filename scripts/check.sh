#!/usr/bin/env sh
# Unified local check entry: mirrors the checks in .github/workflows/ci.yml.
set -eu

# examples/tasks contains generated code that must match `trel gen` byte-for-byte,
# so rustfmt is checked on the library/CLI crates only (same as CI).
cargo fmt \
  -p trel -p trel-core -p trel-theme -p trel-render-html -p trel-render-wgpu \
  -p trel-spec -p trel-codegen -p trel-store -p trel-store-sqlite \
  -p trel-runtime -p trel-test -p trel-proto \
  -p trel-macros -p trel-cli -p trel-platform-windows \
  -p trel-platform-macos -p trel-platform-linux \
  -p trel-contract-tests -p trel-bench -p dashboard-app -p erp-app -- --check

cargo clippy --workspace --all-targets --locked -- -D warnings
# --all-targets also builds integration tests and examples, including the
# cross-platform CLI e2e tests and the gallery example.
cargo test --workspace --locked --all-targets
# Fails on broken intra-doc links or malformed rustdoc (e.g. unescaped HTML in CLI help).
# Build libraries and the `trel` binary separately: the facade lib and CLI bin share the
# crate name `trel`, so documenting both into one target/doc directory races (cargo#6313).
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked --lib
RUSTDOCFLAGS="-D warnings" CARGO_TARGET_DIR=target/doc-cli cargo doc -p trel-cli --no-deps --locked --bin trel
cargo build -p trel-cli --locked

cd examples/tasks
../../target/debug/trel check
../../target/debug/trel test

cd ../tasks-sqlite
../../target/debug/trel check
../../target/debug/trel test
