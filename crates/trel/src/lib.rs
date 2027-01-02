//! `trel`: the facade crate that generated code, hooks, applications and tests depend on.
//!
//! It re-exports the core semantic model and builders, the deterministic runtime,
//! the HTML preview renderer, the theme system, storage helpers, the test harness
//! and `#[trel::test]`.
//!
//! ```ignore
//! use trel::prelude::*;
//! ```
//!
//! # Overview
//!
//! Trel drives HTML previews, native rendering, accessibility and headless tests
//! from one [`trel_core::SemanticTree`]. Most applications either:
//!
//! 1. generate a `table` + `form` app from `app.toml` with the `trel` CLI and put
//!    business logic in `src/rules.rs`, or
//! 2. build the semantic tree directly with [`trel_core::props`] /
//!    [`trel_core::builders`] and render it with `trel-render-html` or
//!    `trel-render-wgpu`.
//!
//! Generated code and hooks normally import only this facade:
//!
//! ```ignore
//! use trel::prelude::*;
//! ```
//!
//! See the repository `README.md` and `docs/guide/usage.md` for workflows, CLI
//! commands, themes, rendering options and current limitations.

pub use trel_core;
pub use trel_macros::test;
pub use trel_proto as proto;
pub use trel_render_html as render_html;
pub use trel_runtime;
pub use trel_runtime as runtime;
pub use trel_test::TestApp;
pub use trel_theme as theme;

/// Component schemas, description parsing and node validation.
pub mod props {
    pub use trel_core::props::*;
}

/// Typed component builders backed by the component schemas.
pub mod components {
    pub use trel_core::builders::*;
}

/// Everything generated code and hand-written hooks need, including typed component
/// builders and prop-schema validation helpers.
pub mod prelude {
    pub use trel_core::builders::*;
    pub use trel_core::props::*;
    pub use trel_runtime::*;
}

/// Test harness namespace used by `#[trel::test]`: `trel::test::TestApp`.
pub mod test {
    pub use trel_test::TestApp;
}

/// Persistent storage abstraction (`trel_store`) plus the bundled SQLite backend
/// (`trel_store_sqlite`). Generated apps with `app.store = "sqlite"` use these hooks.
pub mod store {
    pub use trel_store::*;
    pub use trel_store_sqlite::*;
}
