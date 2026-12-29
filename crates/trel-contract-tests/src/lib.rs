//! Cross-crate contract consistency tests for Trel.
//!
//! This crate intentionally has no runtime code: all checks live in
//! `tests/contract_consistency.rs` and assert that the semantic schema, the
//! HTML preview renderer and the native GPUI renderer agree on roles and
//! theme tokens.
