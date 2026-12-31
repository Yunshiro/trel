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
        r##"# Design tokens for the default shadcn/ui New York + Zinc baseline.
# Loaded by crates/trel-theme and consumed by HTML and GPUI renderers.
# This file intentionally mirrors the built-in `shadcn-zinc` theme; edit values or
# add `[css]` / `[component.<key>]` sections to customize a project.
extends = "light"

[color]
canvas = "#FFFFFF"
subtle = "#F4F4F5"
hover = "#F4F4F5"
ink = "#09090B"
secondary = "#52525B"
muted = "#71717A"
hairline = "#E4E4E7"
strong = "#D4D4D8"
btn_bg = "#18181B"
btn_ink = "#FAFAFA"
btn_hover = "#27272A"
accent_dot = "#18181B"
accent_ink = "#FAFAFA"

[surface]
canvas = "#FFFFFF"
subtle = "#F4F4F5"
sunken = "#F4F4F5"
raised = "#FFFFFF"
overlay = "#FFFFFF"
hover = "#F4F4F5"
active = "#E4E4E7"
selected = "#F4F4F5"

[text]
primary = "#09090B"
secondary = "#52525B"
tertiary = "#71717A"
muted = "#A1A1AA"
inverse = "#FAFAFA"
accent = "#18181B"
link = "#2563EB"

[border]
default = "#E4E4E7"
focus = "#A1A1AA"

[status.info]
bg = "#EFF6FF"
fg = "#1D4ED8"
border = "#BFDBFE"
solid = "#2563EB"
on_solid = "#FFFFFF"

[status.success]
bg = "#F0FDF4"
fg = "#15803D"
border = "#BBF7D0"
solid = "#16A34A"
on_solid = "#FFFFFF"

[status.warning]
bg = "#FFFBEB"
fg = "#B45309"
border = "#FDE68A"
solid = "#D97706"
on_solid = "#FFFFFF"

[status.danger]
bg = "#FEF2F2"
fg = "#B91C1C"
border = "#FECACA"
solid = "#EF4444"
on_solid = "#FAFAFA"

[accent]
default = "#18181B"
soft = "#F4F4F5"
hover = "#27272A"
ink = "#FAFAFA"

[chart]
"1" = "#E76E50"
"2" = "#2A9D90"
"3" = "#274754"
"4" = "#E8C468"
"5" = "#F4A261"

[sidebar]
bg = "#FAFAFA"
fg = "#09090B"
primary = "#18181B"
primary_fg = "#FAFAFA"
accent = "#F4F4F5"
accent_fg = "#09090B"
border = "#E4E4E7"
ring = "#A1A1AA"

[syntax]
bg = "#FAFAFA"
line_number = "#A1A1AA"
keyword = "#7C3AED"
string = "#16A34A"
comment = "#71717A"
diff_add = "#16A34A"
diff_del = "#DC2626"

[chat]
user_bubble_bg = "#18181B"
user_bubble_fg = "#FAFAFA"
assistant_surface = "#FFFFFF"
reasoning_bg = "#F4F4F5"
tool_card_bg = "#FAFAFA"
status_running = "#2563EB"
status_done = "#16A34A"
status_error = "#DC2626"

[effect]
accent_halo = "rgba(24, 24, 27, 0.12)"
accent_soft = "rgba(24, 24, 27, 0.08)"
focus_ring = "rgba(161, 161, 170, 0.5)"
scrim = "rgba(0, 0, 0, 0.5)"
inverse_muted = "rgba(250, 250, 250, 0.72)"
spinner_track = "rgba(24, 24, 27, 0.16)"
spinner_inverse = "rgba(255, 255, 255, 0.24)"
ink_soft = "rgba(24, 24, 27, 0.06)"

[elevation]
"0" = "0 0 0 0 rgba(0, 0, 0, 0)"
"1" = "0 1px 2px 0 rgba(0, 0, 0, 0.05)"
"2" = "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)"
"3" = "0 2px 4px 0 rgba(0, 0, 0, 0.05), 0 12px 32px 0 rgba(0, 0, 0, 0.12)"

[shadow]
whisper = "0 1px 2px 0 rgba(0, 0, 0, 0.05)"
dialog = "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)"
focus_halo = "0 0 0 3px rgba(161, 161, 170, 0.5)"
toast = "0 2px 4px 0 rgba(0, 0, 0, 0.05), 0 12px 32px 0 rgba(0, 0, 0, 0.12)"
tooltip = "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)"
float = "0 1px 2px 0 rgba(0, 0, 0, 0.05), 0 4px 12px 0 rgba(0, 0, 0, 0.08)"

[radius]
base = 10
sm = 6
md = 8
lg = 10
xl = 14

[dark.color]
canvas = "#09090B"
subtle = "#18181B"
hover = "#27272A"
ink = "#FAFAFA"
secondary = "#D4D4D8"
muted = "#71717A"
hairline = "#27272A"
strong = "#3F3F46"
btn_bg = "#FAFAFA"
btn_ink = "#18181B"
btn_hover = "#D4D4D8"
accent_dot = "#FAFAFA"
accent_ink = "#18181B"

[dark.surface]
canvas = "#09090B"
subtle = "#18181B"
sunken = "#09090B"
raised = "#09090B"
overlay = "#09090B"
hover = "#27272A"
active = "#3F3F46"
selected = "#27272A"

[dark.text]
primary = "#FAFAFA"
secondary = "#D4D4D8"
tertiary = "#A1A1AA"
muted = "#71717A"
inverse = "#09090B"
accent = "#FAFAFA"
link = "#60A5FA"

[dark.border]
default = "#27272A"
focus = "#D4D4D8"

[dark.status.info]
bg = "#172554"
fg = "#93C5FD"
border = "#1E40AF"
solid = "#3B82F6"
on_solid = "#FFFFFF"

[dark.status.success]
bg = "#052E16"
fg = "#86EFAC"
border = "#166534"
solid = "#22C55E"
on_solid = "#052E16"

[dark.status.warning]
bg = "#451A03"
fg = "#FCD34D"
border = "#92400E"
solid = "#F59E0B"
on_solid = "#1C1404"

[dark.status.danger]
bg = "#450A0A"
fg = "#FCA5A5"
border = "#991B1B"
solid = "#EF4444"
on_solid = "#FAFAFA"

[dark.accent]
default = "#FAFAFA"
soft = "#27272A"
hover = "#3F3F46"
ink = "#18181B"

[dark.chart]
"1" = "#60A5FA"
"2" = "#34D399"
"3" = "#FBBF24"
"4" = "#F87171"
"5" = "#A78BFA"

[dark.sidebar]
bg = "#09090B"
fg = "#FAFAFA"
primary = "#FAFAFA"
primary_fg = "#18181B"
accent = "#27272A"
accent_fg = "#FAFAFA"
border = "#27272A"
ring = "#D4D4D8"

[dark.syntax]
bg = "#09090B"
line_number = "#52525B"
keyword = "#C084FC"
string = "#4ADE80"
comment = "#71717A"
diff_add = "#22C55E"
diff_del = "#F87171"

[dark.effect]
accent_halo = "rgba(250, 250, 250, 0.12)"
accent_soft = "rgba(250, 250, 250, 0.08)"
focus_ring = "rgba(212, 212, 216, 0.4)"
scrim = "rgba(0, 0, 0, 0.6)"
inverse_muted = "rgba(9, 9, 11, 0.72)"
spinner_track = "rgba(250, 250, 250, 0.18)"
spinner_inverse = "rgba(24, 24, 27, 0.24)"
ink_soft = "rgba(250, 250, 250, 0.08)"

[dark.chat]
user_bubble_bg = "#FAFAFA"
user_bubble_fg = "#18181B"
assistant_surface = "#09090B"
reasoning_bg = "#18181B"
tool_card_bg = "#18181B"
status_running = "#60A5FA"
status_done = "#4ADE80"
status_error = "#F87171"

[dark.elevation]
"0" = "0 0 0 0 rgba(0, 0, 0, 0)"
"1" = "0 1px 2px 0 rgba(0, 0, 0, 0.3)"
"2" = "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)"
"3" = "0 2px 4px 0 rgba(0, 0, 0, 0.35), 0 12px 32px 0 rgba(0, 0, 0, 0.5)"

[dark.shadow]
whisper = "0 1px 2px 0 rgba(0, 0, 0, 0.3)"
dialog = "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)"
focus_halo = "0 0 0 3px rgba(212, 212, 216, 0.35)"
toast = "0 2px 4px 0 rgba(0, 0, 0, 0.35), 0 12px 32px 0 rgba(0, 0, 0, 0.5)"
tooltip = "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)"
float = "0 1px 2px 0 rgba(0, 0, 0, 0.3), 0 4px 12px 0 rgba(0, 0, 0, 0.4)"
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
- `trel preview [--out FILE] [--open] [--theme light|dark|auto] [--theme-file FILE]` — render the current semantic tree as a self-contained HTML preview (project theme tokens, built-in shadcn/ui Zinc, `--theme dark` or `auto`)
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
