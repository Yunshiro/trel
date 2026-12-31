//! Native GPUI task table showcase.
//!
//! Full-window `Scaffold` shell with a sidebar, toolbar filters, a schema-valid
//! `Table` using `ColumnHeader`/`Row`/`Cell` roles, selection checkboxes,
//! priority badges, row actions, a footer status and pagination. The tree uses
//! shadcn/ui Zinc tokens and is deterministic.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example tasks`
//!
//! Set `TREL_COLOR_SCHEME=dark` to preview the dark token set.

#[path = "support/showcase.rs"]
mod showcase_support;

fn main() {
    showcase_support::run_tasks();
}
