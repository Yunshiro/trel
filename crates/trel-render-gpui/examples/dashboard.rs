//! Native GPUI analytics dashboard showcase.
//!
//! Full-window `Scaffold` shell with an app bar, navigation rail, statistic
//! cards, bar and line charts, a contribution heatmap, a progress goal, an
//! activity timeline and an open-task list. The tree uses shadcn/ui Zinc
//! tokens and is deterministic.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example dashboard`
//!
//! Set `TREL_COLOR_SCHEME=dark` to preview the dark token set.

#[path = "support/showcase.rs"]
mod showcase_support;

fn main() {
    showcase_support::run_dashboard();
}
