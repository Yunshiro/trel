//! `trel new`: scaffolds a new Trel app that compiles and runs with the MVP toolchain.

use std::fs;
use std::path::{Path, PathBuf};

fn pascal(s: &str) -> String {
    s.split(['-', '_'])
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => format!("{}{}", f.to_ascii_uppercase(), c.as_str()),
                None => String::new(),
            }
        })
        .collect()
}

fn title_words(s: &str) -> String {
    s.split(['-', '_'])
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => format!("{}{}", f.to_ascii_uppercase(), c.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn sub(template: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in pairs {
        out = out.replace(&format!("@{k}@"), v);
    }
    out
}

fn snake_upper_camel(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

pub fn scaffold(name: &str, dir: &Path, trel_path: Option<&str>) -> Result<Vec<PathBuf>, String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        || !name
            .chars()
            .next()
            .map(|c| c.is_ascii_lowercase())
            .unwrap_or(false)
    {
        return Err(format!(
            "invalid project name `{name}`: use lowercase letters, digits, `-` or `_` (must start with a letter)"
        ));
    }
    if dir.exists()
        && fs::read_dir(dir)
            .map(|mut d| d.next().is_some())
            .unwrap_or(false)
    {
        return Err(format!(
            "directory `{}` already exists and is not empty",
            dir.display()
        ));
    }

    let package = name.to_string();
    let ident = name.replace('-', "_");
    let screen = pascal(name);
    let snake = snake_upper_camel(&screen);
    let dialog = format!("{screen}Form");
    let dialog_snake = snake_upper_camel(&dialog);
    let app_struct = format!("{screen}App");
    let alias = format!("{screen}TestApp");
    let app_name = title_words(name);

    let mut written = Vec::new();
    let mut write = |rel: &str, content: String| -> Result<(), String> {
        let path: PathBuf = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        fs::write(&path, content).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        written.push(path);
        Ok(())
    };

    let trel_dep = match trel_path {
        Some(path) => format!("trel = {{ path = {path:?} }}"),
        None => format!("trel = \"{}\"", env!("CARGO_PKG_VERSION")),
    };
    write(
        "Cargo.toml",
        sub(
            r#"[package]
name = "@package@"
version = "0.1.0"
edition = "2021"

[dependencies]
@trel_dep@
serde = { version = "1", features = ["derive"] }
serde_json = "1"
"#,
            &[("package", &package), ("trel_dep", &trel_dep)],
        ),
    )?;

    write(
        "app.toml",
        sub(
            r#"schema = 1

[app]
name    = "@app_name@"
theme   = "design/tokens.toml"
store   = "memory"
session = "@package@"
init    = "rules::seed_items"

[types.Item]
id       = "Uuid"
title    = "Text(1..=80)"
done     = "Bool"
priority = "Priority"
due      = "Date?"

[enums.Priority]
variants = ["Low", "Normal", "High"]

[screens.@screen@]
route   = "/@snake@"
pattern = "table"
records = "Item"

[patterns.@screen@.table]
columns     = ["done", "title", "priority", "due"]
sortable    = ["title", "priority", "due"]
filterable  = ["done", "priority"]
selectable  = "multi"
bulk        = ["complete", "delete"]
inline_edit = true

[dialogs.@dialog@]
pattern   = "form"
records   = "Item"
fields    = ["title", "priority", "due"]
open_from = ["@screen@.create", "@screen@.edit"]

# Hooks live in src/rules.rs. Omit `handler` to use the generated default cleaner.
[patterns.@screen@.intents.create]
title    = "Create item"
risk     = "write"
confirm  = "never"
undoable = true

[patterns.@screen@.intents.edit]
title    = "Edit item"
risk     = "write"
confirm  = "never"
undoable = true

[patterns.@screen@.intents.complete]
title    = "Complete items"
risk     = "write"
confirm  = "never"
undoable = true

[patterns.@screen@.intents.delete]
title    = "Delete items"
risk     = "destructive"
confirm  = "always"
undoable = true
"#,
            &[
                ("app_name", &app_name),
                ("package", &package),
                ("screen", &screen),
                ("snake", &snake),
                ("dialog", &dialog),
            ],
        ),
    )?;

    write(
        "design/tokens.toml",
        r##"# Design tokens for the built-in Geist Light theme (Trel's monochrome 1px-grid design language).
# Loaded by crates/trel-theme and consumed by the HTML preview renderer (crates/trel-render-html).
# A standalone theme declares every required token; add `extends = "light"` at the top to make it a
# partial override over the built-in Light token set. Optional semantic tokens (color.accent_ink,
# color.video, extra shadows, [effect] values) fall back to built-in defaults, so older files stay valid.
# Dark mode shows the built-in Geist Dark tokens by default; add `[dark.color]`, `[dark.shadow]`,
# `[dark.effect]`, ... to override just the dark values this theme needs.
# Safe extensions: `[css] name = "value"` emits `--trel-<name>` custom properties; `[component.button]`
# (and other keys from `trel catalog theme`) applies whitelisted component-level overrides.

[color]
canvas     = "#FFFFFF"
subtle     = "#FAFAFA"
hover      = "#F5F5F5"
ink        = "#171717"
secondary  = "#666666"
muted      = "#8F8F8F"
hairline   = "#EAEAEA"
strong     = "#D4D4D4"
btn_bg     = "#171717"
btn_ink    = "#FFFFFF"
btn_hover  = "#383838"
accent_dot = "#0070F3"

[font]
display = "'Geist', 'Noto Sans SC', -apple-system, 'Helvetica Neue', 'PingFang SC', sans-serif"
body    = "'Geist', 'Noto Sans SC', -apple-system, 'Helvetica Neue', 'PingFang SC', sans-serif"
mono    = "'Geist Mono', ui-monospace, 'SF Mono', 'Menlo', 'Consolas', monospace"

[radius]
sm = 6
md = 8
lg = 12

[space]
xs = 4
sm = 8
md = 12
lg = 16
xl = 24

[shadow]
whisper    = "0 1px 2px rgba(0, 0, 0, 0.03)"
dialog     = "0 1px 2px rgba(0, 0, 0, 0.03), 0 16px 40px rgba(23, 23, 23, 0.08)"
focus_halo = "0 0 0 3px rgba(23, 23, 23, 0.08)"

[motion]
duration_fast    = 150
duration_base    = 220
spring_stiffness = 240
spring_damping   = 28
ease             = "cubic-bezier(0.2, 0.8, 0.2, 1)"

# Example custom dark override: these values match the built-in Geist Dark colors.
# Keep only the tokens you want to change; omitted dark tokens inherit built-in dark values.
[dark.color]
canvas     = "#0A0A0A"
subtle     = "#111111"
hover      = "#1C1C1C"
ink        = "#EDEDED"
secondary  = "#A1A1A1"
muted      = "#737373"
hairline   = "#262626"
strong     = "#3F3F3F"
btn_bg     = "#EDEDED"
btn_ink    = "#0A0A0A"
btn_hover  = "#D4D4D4"
accent_dot = "#3B9EFF"
"##
        .to_string(),
    )?;

    write(
        "src/lib.rs",
        sub(
            r#"pub mod generated;
pub mod rules;

pub use generated::@alias@;
"#,
            &[("alias", &alias)],
        ),
    )?;

    write(
        "src/rules.rs",
        sub(
            r#"//! Hand-written logic for @app_name@. This is the only place for business rules.

use crate::generated::types::{Item, Priority};
use trel::prelude::*;

/// Seeds the initial rows (wired via `app.init = "rules::seed_items"`).
/// Add `handler = "rules::clean_draft"` to the create/edit intents to customise validation.
pub fn seed_items(_cx: &mut Ctx) -> Vec<Item> {
    vec![
        Item {
            id: Uuid::from_u128(1),
            title: "Welcome to @app_name@".into(),
            done: false,
            priority: Priority::Normal,
            due: None,
        },
        Item {
            id: Uuid::from_u128(2),
            title: "Run `trel describe`".into(),
            done: true,
            priority: Priority::High,
            due: None,
        },
    ]
}
"#,
            &[("app_name", &app_name)],
        ),
    )?;

    write(
        "src/main.rs",
        sub(
            r#"//! Headless session host. Spawned by `trel run --headless --detach`.

fn main() {
    let args = trel::proto::SessionArgs::parse_or_exit();
    trel::proto::serve_session::<@ident@::generated::app::@app_struct@>(args);
}
"#,
            &[("ident", &ident), ("app_struct", &app_struct)],
        ),
    )?;

    write(
        "tests/example.rs",
        sub(
            r##"use serde_json::json;
use trel::test::TestApp;
use @ident@::@alias@;

#[trel::test(screen = "@screen@", seed = 7)]
fn creates_an_item_through_the_form(app: &mut TestApp) {
    app.act("screens.@screen@/toolbar/new", "click");
    app.act_with("dialog.@dialog@/title", "set-text", "Buy milk");
    app.act("dialog.@dialog@/primary", "click");
    app.expect_state("@snake@.items | any(.title == \"Buy milk\")");
}

#[trel::test(screen = "@screen@", seed = 7)]
fn creates_an_item_through_an_intent(app: &mut TestApp) {
    let created = app.invoke("@snake@_create", json!({ "title": "From intent" }));
    let id = created["id"].as_str().expect("create returns id").to_string();
    app.expect_state(&format!("@snake@.items | any(.id == \"{id}\")"));
}
"##,
            &[
                ("ident", &ident),
                ("alias", &alias),
                ("screen", &screen),
                ("dialog", &dialog),
                ("snake", &snake),
            ],
        ),
    )?;

    write(
        "AGENTS.md",
        sub(
            r#"# @app_name@ (Trel app)

Read this before editing. Specs declare facts; logic is plain Rust; the runtime is deterministic.

## Commands

- `trel gen` — regenerate `src/generated/` and `tests/generated_@snake@.rs` from `app.toml`
- `trel check` — validate spec, detect drift, run `cargo check`
- `trel test` — run generated and hand-written tests
- `trel bless` — update semantic snapshots under `tests/snapshots/`
- `trel run --headless --detach --seed 7 [--profile standard|light]` — start a deterministic session
- `trel describe` — compact state + available intents + rev
- `trel tree [--role R] [--label L] [--depth D] [--budget N]` — semantic nodes (flat, with depth)
- `trel invoke <intent> '<json>' [--confirm]` — call an intent (schema validated; `confirm = "always"` requires `--confirm`)
- `trel act <node> <action> [arg]` — semantic action on a node (`click`, `set-text`, `set-value`, `select`, `hover`, `resize`, `scroll`, `close`, `window-event`, `compose-text`, ...)
- `trel observe --since <rev>` — what changed since a revision
- `trel expect state '<query>'` / `trel expect node <id> --value V` — assertions
- `trel trace --last 5`, `trel wait`, `trel undo`, `trel redo`, `trel signal <name> '<json>'`, `trel checkpoint [--out FILE] [--compact]`, `trel restore FILE`, `trel stop`
- `trel preview [--out FILE] [--open] [--theme light|dark|auto] [--theme-file FILE]` — render the current semantic tree as a self-contained HTML preview (project theme tokens, built-in Geist Light, `--theme dark` or `auto`)
- `trel preview --serve [--port 4173] [--open] [--submit-on-enter]` — interactive preview on loopback; clicks and typing drive the live session (opt-in Enter submits the focused input's press/click action)
- `trel catalog [topic]`, `trel docs query <term>`, `trel explain <code>`

## Workflow

1. Change facts in `app.toml` or logic in `src/rules.rs`.
2. Run `trel gen`, then `trel check`, then `trel test`.
3. For a running app prefer `trel invoke` over `trel act`. After each mutation read `observation.delta` and the new `rev`.
4. Time is virtual: use `trel wait` (never sleep) to fire timers.

## Rules

- Never edit files under `src/generated/`; `trel check` reports drift (TREL-GEN-0001/0002).
- `app.toml` declares facts only: no conditions, loops, expressions or style values. Put logic in `src/rules.rs` hooks (`clean_draft(draft, cx) -> Result<Item, UserError>`, `seed_items(cx) -> Vec<Item>`).
- Row node ids use the record `id`: `screens.@screen@/table/row/<uuid>`.
- Read the current tree/describe before acting; controls can be disabled (modal open, empty selection).

## Project map

- `app.toml` — spec: screen `@screen@` (pattern `table`), dialog `@dialog@` (pattern `form`), declared intents `@snake@_create`, `@snake@_edit`, `@snake@_complete`, `@snake@_delete`
- `src/rules.rs` — hooks (`seed_items`)
- `src/generated/` — generated Rust: `types.rs`, `@snake@.rs`, `@dialog_snake@.rs`, `app.rs`, `capabilities.json`
- `tests/` — `example.rs` (hand-written) and `generated_@snake@.rs` (pattern defaults)
"#,
            &[
                ("app_name", &app_name),
                ("screen", &screen),
                ("dialog", &dialog),
                ("snake", &snake),
                ("dialog_snake", &dialog_snake),
            ],
        ),
    )?;

    write(".gitignore", "/target\n/.trel\n".to_string())?;

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::scaffold;

    #[test]
    fn default_dependency_pins_the_cli_version() {
        let dir = std::env::temp_dir().join(format!("trel-scaffold-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files = scaffold("demo", &dir, None).expect("scaffold demo");
        assert!(files.len() > 3);
        let cargo = std::fs::read_to_string(dir.join("Cargo.toml")).expect("read Cargo.toml");
        let expected = format!("trel = \"{}\"", env!("CARGO_PKG_VERSION"));
        assert!(cargo.contains(&expected), "Cargo.toml was:\n{cargo}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
