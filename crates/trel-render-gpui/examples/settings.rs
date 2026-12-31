//! Native GPUI account settings showcase.
//!
//! Full-window `Scaffold` shell with a sidebar, tabs, a profile form
//! (`Form`/`FormField`/`TextInput`/`Combobox`/`Textarea`), preference
//! switches, checkboxes, radios, a slider, notification channels, a banner and
//! a destructive action zone. The tree uses shadcn/ui Zinc tokens and is
//! deterministic.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example settings`
//!
//! Set `TREL_COLOR_SCHEME=dark` to preview the dark token set.

#[path = "support/showcase.rs"]
mod showcase_support;

fn main() {
    showcase_support::run_settings();
}
