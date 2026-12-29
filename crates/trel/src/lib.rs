//! `trel`: the facade crate that generated code, hooks and tests depend on.
//!
//! ```ignore
//! use trel::prelude::*;
//! ```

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
