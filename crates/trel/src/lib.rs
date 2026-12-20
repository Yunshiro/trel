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

/// Everything generated code and hand-written hooks need.
pub mod prelude {
    pub use trel_runtime::*;
}

/// Test harness namespace used by `#[trel::test]`: `trel::test::TestApp`.
pub mod test {
    pub use trel_test::TestApp;
}
