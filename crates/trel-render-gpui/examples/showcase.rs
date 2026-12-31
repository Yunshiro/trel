//! Launcher for the native GPUI showcase pages.
//!
//! Mirrors the HTML showcase pages (`dashboard`, `settings`, `tasks`,
//! `assistant`) and adds the `chat` recipe workspace. Without an argument it
//! opens the dashboard.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example showcase -- [dashboard|settings|tasks|chat|assistant]`
//!
//! Set `TREL_COLOR_SCHEME=dark` to preview the dark token set.

#[path = "support/showcase.rs"]
mod showcase_support;

const USAGE: &str = "\
usage: cargo run -p trel-render-gpui --example showcase -- <page>

pages:
  dashboard   Analytics overview with metrics, charts, heatmap, timeline and tasks
  settings    Profile form, preferences, notification channels and danger zone
  tasks       Toolbar, filters and task table with checkboxes and badges
  chat        Full-window chat recipe workspace
  assistant   AI assistant page with conversations, thread and composer

environment:
  TREL_COLOR_SCHEME=dark   Preview the shadcn/ui Zinc dark token set";

fn main() {
    let page = std::env::args()
        .skip(1)
        .find(|arg| arg != "--")
        .unwrap_or_else(|| "dashboard".to_string());
    match page.as_str() {
        "dashboard" => showcase_support::run_dashboard(),
        "settings" => showcase_support::run_settings(),
        "tasks" => showcase_support::run_tasks(),
        "chat" => showcase_support::run_chat(),
        "assistant" => showcase_support::run_assistant(),
        "-h" | "--help" | "help" => println!("{USAGE}"),
        other => {
            eprintln!("showcase: unknown page `{other}`\n\n{USAGE}");
            std::process::exit(2);
        }
    }
}
