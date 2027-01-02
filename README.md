<div align="center">

<img src="docs/assets/trel-logo.png" alt="Trel" width="160">

**Semantic Rust UI components with a deterministic headless runtime.**

[Get started](#get-started) · [Guide](docs/guide/README.md) · [Usage](docs/guide/usage.md) · [Native renderer](crates/trel-render-wgpu/README.md) · [Examples](examples/README.md)

</div>

<p align="center">
  <a href="README.md">English</a> |
  <a href="README.zh.md">简体中文</a>
</p>

> [!WARNING]
> Trel is `0.1.0` in active development and is **not yet published to crates.io**.
> APIs may change before 1.0. For now, use path dependencies or the local CLI.

Trel is a semantic-driven Rust UI component library and deterministic headless
runtime. One `SemanticTree` drives HTML previews, native GPU windows,
accessibility, tests, CLI automation and agent interaction.

- **One semantic tree.** UI, accessibility, tests, observation and interaction
  all describe the same tree: `Node { role, label, value, state, actions, style, children }`.
- **94 component roles.** Buttons, inputs, layouts, forms, tables, overlays,
  data display, rich text and safe placeholders for embedded media.
- **Deterministic runtime.** Virtual clock, intents, semantic actions,
  undo/redo, checkpoints, event log, observation diffs and virtual time.
- **Spec-driven code generation.** Declare facts in `app.toml`; `trel gen`
  produces readable Rust, capability manifests and tests. Business logic lives
  in plain Rust hooks in `src/rules.rs`.
- **Two renderers.** A self-contained HTML/CSS preview renderer and a native
  wgpu renderer (wgpu + Taffy + cosmic-text + winit + AccessKit) with real GPU
  offscreen PNG goldens.
- **Theme system.** Trel Zinc by default, custom TOML themes, dark
  overrides, custom CSS variables and component-level overrides.
- **Built for agents.** A natural-language CLI, structured JSON protocol,
  scoped test harness (`TestApp`, `#[trel::test]`) and a repository skill.

## Demo video

<p align="center">
  <video controls width="100%" src="https://raw.githubusercontent.com/Yunshiro/trel/main/docs/assets/trel-launch-1080p60.mp4"></video>
</p>

<p align="center">
  <a href="docs/assets/trel-launch-1080p60.mp4">▶ Download / open <code>trel-launch-1080p60.mp4</code> (1920×1080, 60 fps)</a>
</p>

An offscreen deterministic launch demo recorded by Trel's built-in recorder:
AI-style virtual cursor motion, hover/press feedback, typing, scrolling, theme
switching and real semantic actions, exported directly from the native example
apps without desktop capture.

## Screenshots

<table>
  <tr>
    <td width="50%">
      <a href="examples/erp/"><img src="docs/assets/screenshots/erp-overview.png" alt="Trel ERP Lite overview"></a><br>
      <sub><b>ERP Lite</b> · Overview</sub>
    </td>
    <td width="50%">
      <a href="examples/erp/"><img src="docs/assets/screenshots/erp-purchasing.png" alt="Trel ERP Lite purchasing"></a><br>
      <sub><b>ERP Lite</b> · Purchasing</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <a href="examples/dashboard/"><img src="docs/assets/screenshots/dashboard-overview.png" alt="Trel native dashboard overview"></a><br>
      <sub><b>Native Dashboard</b> · Overview</sub>
    </td>
    <td width="50%">
      <a href="examples/dashboard/"><img src="docs/assets/screenshots/dashboard-analytics.png" alt="Trel native dashboard analytics"></a><br>
      <sub><b>Native Dashboard</b> · Analytics</sub>
    </td>
  </tr>
</table>

All screenshots are real native wgpu renders generated from the examples with
`--snapshot` (no HTML/mock UI).

## Get started

Run these commands in a terminal:

```sh
git clone https://github.com/Yunshiro/trel && cd trel
cargo build -p trel-cli --locked
export PATH="$PWD/target/debug:$PATH"

trel new hello --trel-path "$PWD/crates/trel" --dir hello && cd hello
trel test
trel run --headless --detach --seed 7
trel preview --out preview.html --open
trel stop
```

Or paste this prompt into your coding agent:

```text
Set up Trel from https://github.com/Yunshiro/trel and read its skill.
```

| Platform | Requirements |
|---|---|
| macOS / Linux | Rust 1.85+ (`1.89+` for `trel-render-wgpu`), Cargo, POSIX shell |
| Windows | Rust 1.85+ (`1.89+` for `trel-render-wgpu`), Git Bash for repository scripts |

The workspace has no Node or frontend build chain. `scripts/check.sh` runs the
same gates as CI: rustfmt, clippy, workspace tests, rustdoc and example checks.

## Examples

### Build a CRUD app from `app.toml`

Declare types, a `table` screen, a `form` dialog and intents in `app.toml`:

```toml
schema = 1

[app]
name    = "Tasks"
theme   = "design/tokens.toml"
store   = "memory"
session = "tasks-app"
init    = "rules::seed_tasks"

[types.Task]
id       = "Uuid"
title    = "Text(1..=80)"
done     = "Bool"
priority = "Priority"
due      = "Date?"

[enums.Priority]
variants = ["Low", "Normal", "High"]

[screens.Tasks]
route   = "/tasks"
pattern = "table"
records = "Task"

[patterns.Tasks.table]
columns     = ["done", "title", "priority", "due"]
sortable    = ["title", "priority", "due"]
filterable  = ["done", "priority"]
selectable  = "multi"
bulk        = ["complete", "delete"]
inline_edit = true

[dialogs.TaskForm]
pattern   = "form"
records   = "Task"
fields    = ["title", "priority", "due"]
open_from = ["Tasks.create", "Tasks.edit"]
```

Put business rules in `src/rules.rs`:

```rust
use crate::generated::types::{Task, TaskDraft};
use trel::prelude::*;

pub fn seed_tasks(_cx: &mut Ctx) -> Vec<Task> {
    vec![Task {
        id: Uuid::from_u128(1),
        title: "Draft launch checklist".into(),
        done: false,
        priority: Priority::High,
        due: Date::parse("2026-12-24"),
    }]
}

pub fn clean_draft(draft: TaskDraft, _cx: &mut Ctx) -> Result<Task, UserError> {
    let title = draft.title.trim().to_owned();
    if title.is_empty() {
        return Err(UserError::field("title", "title cannot be empty"));
    }
    Ok(Task { title, ..draft.into() })
}
```

Then generate, validate and test:

```sh
trel gen
trel check
trel test
```

`src/generated/**` and `tests/generated_*.rs` are generated files; change
`app.toml` or `rules.rs` and regenerate instead of editing them by hand.

### Build a UI directly in Rust

Use the semantic-tree API for arbitrary layouts or embedding in an existing app:

```rust
use trel::prelude::{Action, Node, Role, SemanticTree};
use trel::render_html::{render_document, RenderOptions};

let tree = SemanticTree::new(
    Node::new("app", Role::Window, "Demo").child(
        Node::new("screen", Role::Screen, "Demo").child(
            Node::new("card", Role::Card, "Todo")
                .child(
                    Node::new("title", Role::TextInput, "Title")
                        .value("Buy milk")
                        .action(Action::SetText),
                )
                .child(
                    Node::new("save", Role::Button, "Save")
                        .variant("primary")
                        .action(Action::Click),
                ),
        ),
    ),
);

let html = render_document(&tree, &RenderOptions::default());
std::fs::write("demo.html", html)?;
```

Render the same tree in a native window:

```rust
use trel_render_wgpu::{run, RenderOptions};

run(tree, RenderOptions::default())?;
```

For dynamic UIs, use `trel_render_wgpu::run_dynamic`, handle emitted
`ActionEvent`s in the host runtime, and replace the tree with the updated one.
See the [usage guide](docs/guide/usage.md) for themes, layouts, builders,
testing, offscreen PNG rendering and the full CLI workflow.

### Native dashboard example

A complete interactive native dashboard (sidebar, KPI cards, area/donut/bar
charts, heatmap, project table with search/filters, and a settings page) lives
in [`examples/dashboard`](examples/dashboard/):

```sh
cargo run -p dashboard-app --locked
TREL_COLOR_SCHEME=dark cargo run -p dashboard-app --locked
cargo run -p dashboard-app --locked -- --snapshot target/dashboard.png
cargo run -p dashboard-app --locked -- --section analytics --snapshot target/analytics.png
cargo run -p dashboard-app --locked -- --control --descriptor .trel/session.json
```

### Agent control and deterministic demo recording

Native examples can expose a token-authenticated local control server compatible
with the existing `trel` CLI (`tree`, `act`, `locate`, ...), and can record
deterministic 60fps demo videos offscreen with a virtual cursor and choreography:

```sh
# Terminal 1: live native window with control server (.trel/session.json)
cargo run -p erp-app --locked -- --control

# Terminal 2: drive and inspect the live window
cargo run -p trel-cli --locked -- locate erp/nav/purchasing
cargo run -p trel-cli --locked -- act erp/nav/purchasing click

# Deterministic offscreen recording (MP4 via ffmpeg, PNG frames if unavailable)
cargo run -p trel-cli --locked -- demo play examples/erp/scripts/purchasing-demo.json
cargo run -p trel-cli --locked -- demo play examples/dashboard/scripts/product-tour.json
```

### Native ERP Lite example

A runtime-backed native ERP demo lives in [`examples/erp`](examples/erp/):
purchase orders with approval and receiving, inventory adjustments and restock,
invoices, suppliers, audit trail and settings. It implements `App` directly on
`Session` and drives the wgpu window through `run_dynamic`.

```sh
cargo run -p erp-app --locked
cargo run -p erp-app --locked -- --section inventory
TREL_COLOR_SCHEME=dark cargo run -p erp-app --locked
cargo run -p erp-app --locked -- --snapshot target/erp.png
cargo run -p erp-app --locked -- --section purchasing --dialog --snapshot target/erp-dialog.png
```

### Explore the component gallery

```sh
# Native interactive gallery (all 94 roles)
cargo run -p trel-render-wgpu --example gallery --locked

# HTML gallery
cargo run -p trel-render-html --example gallery --locked -- target/components.html

# Native window and offscreen fixtures
cargo run -p trel-render-wgpu --example showcase --locked
cargo run -p trel-render-wgpu --example render_fixtures --locked -- target/trel-wgpu-fixtures
cargo run -p trel-render-wgpu --example render_fixtures --locked -- target/trel-wgpu-roles --roles
```

## What's inside

| Crate | Purpose |
|---|---|
| `crates/trel` | Facade: `prelude`, `render_html`, `#[trel::test]`, runtime/store re-exports |
| `crates/trel-core` | Semantic tree, `Role`, `NodeState`, `Action`, builders, props schemas, styles |
| `crates/trel-theme` | TOML themes, Trel Zinc default, Geist compatibility tokens, CSS variables |
| `crates/trel-runtime` | `App` trait, deterministic `Session`, virtual clock, undo/redo, checkpoints, diffs |
| `crates/trel-render-html` | Semantic tree → self-contained HTML/CSS preview |
| `crates/trel-render-wgpu` | Native GPU renderer (wgpu, Taffy, cosmic-text, winit, AccessKit) |
| `crates/trel-spec` / `crates/trel-codegen` | `app.toml` validation and deterministic Rust code generation |
| `crates/trel-cli` | The `trel` command-line tool |
| `crates/trel-test` / `crates/trel-macros` | `TestApp` harness and `#[trel::test]` |
| `crates/trel-proto` | Local session protocol over Unix sockets / Windows loopback TCP |
| `crates/trel-store` / `crates/trel-store-sqlite` | Storage abstraction, in-memory store and SQLite backend |
| `crates/trel-platform-*` | macOS / Windows / Linux platform primitives |
| `examples/dashboard` | Native interactive dashboard example using `trel-render-wgpu` |
| `examples/erp` | Native ERP Lite example backed by the deterministic `Session` runtime |
| `examples/tasks` / `examples/tasks-sqlite` | Reference memory / SQLite apps |

## Repository

| Directory | Contents |
|---|---|
| [`crates/`](crates/) | Library and CLI crates |
| [`examples/`](examples/) | Reference apps: [native dashboard](examples/dashboard/), [memory Tasks](examples/tasks/), [SQLite Tasks](examples/tasks-sqlite/) |
| [`docs/guide/`](docs/guide/README.md) | User guide and documentation index |
| [`skills/trel/`](skills/trel/SKILL.md) | Instructions for coding agents |
| [`scripts/`](scripts/) | Local check entry points |
| [`.github/`](.github/) | CI, issue templates and PR template |

## Agent skill

The repository ships a portable skill at [`skills/trel/SKILL.md`](skills/trel/SKILL.md).
OpenCode discovers it through [`.opencode/opencode.json`](.opencode/opencode.json);
other agents can install it with [skills.sh](https://skills.sh):

```sh
npx skills use Yunshiro/trel@trel
# or install into the current project
npx skills add Yunshiro/trel
```

Or paste this prompt into your coding agent

```text
Set up Trel from https://github.com/Yunshiro/trel and read its skill.
```

The skill points the agent at this README, the usage guide, the example apps
and the native renderer documentation. It covers scaffolding, the generated
`table + form` workflow, direct semantic-tree construction, HTML/native
rendering, testing, and verification commands.

## Documentation

- [Guide index](docs/guide/README.md)
- [Usage guide](docs/guide/usage.md)
- [Native wgpu renderer](crates/trel-render-wgpu/README.md)
- [Platform crates](crates/trel-platform-macos/README.md): [macOS](crates/trel-platform-macos/README.md), [Windows](crates/trel-platform-windows/README.md), [Linux](crates/trel-platform-linux/README.md)
- [Changelog](CHANGELOG.md)
- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)
- [Agent guidelines](AGENTS.md) / [Review focus](REVIEW.md)
- [Chinese README](README.zh.md)

Generate Rust API docs locally:

```sh
cargo doc --workspace --no-deps --locked --open
```

## Current limitations

- The generator currently covers **one `table` screen plus at most one `form`
  dialog**. For other layouts, construct the semantic tree directly.
- `Map`, `WebView`, `Video` and `Canvas` are safe placeholders or limited
  implementations, not full browser/map/video engines.
- Connecting the native wgpu window to a generated app runtime currently
  requires the host to bridge actions through `run_dynamic`; `run(tree, options)`
  is for static trees.
- Full multi-cursor editing, automated real screen-reader/IME candidate QA and
  automatic OS media-query wiring remain follow-up work.
- Platform crates return structured `ErrorKind::Unsupported` off their target
  OS; some desktop interactions require a real desktop session or manual QA.
- Trel is `0.1.0` and not yet published to crates.io.

## Development

```sh
sh scripts/check.sh
```

This runs rustfmt, clippy, the full workspace test suite, rustdoc checks and
the example app gates. See [AGENTS.md](AGENTS.md), [REVIEW.md](REVIEW.md) and
[CONTRIBUTING.md](CONTRIBUTING.md) before sending changes.

## Issues and license

Bug reports and ideas are welcome in [issues](https://github.com/Yunshiro/trel/issues).
Please report security issues privately as described in [SECURITY.md](SECURITY.md).

Trel is [MIT licensed](LICENSE).
