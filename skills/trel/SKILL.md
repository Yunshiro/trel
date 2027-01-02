---
name: trel
description: Build, modify, test, preview, or debug Rust apps and UIs with the Trel semantic-tree component library, CLI, code generator, HTML preview renderer, or native wgpu renderer. Use whenever a task mentions Trel, app.toml, the trel CLI, SemanticTree/Node/Role/NodeState/Action, trel-render-html, trel-render-wgpu, or asks to create a Rust UI app with Trel. Also use when the user pastes the Trel one-line agent prompt or wants Trel scaffolding, components, themes, interaction tests, previews, or native screenshots.
license: MIT
compatibility: Rust 1.85+ (1.89+ for trel-render-wgpu) and POSIX shell; the Trel library and CLI do not require Node.
---

# Trel

Trel is a semantic-tree Rust UI component library plus a deterministic headless
runtime, CLI, code generator, HTML preview renderer, and native wgpu renderer.
One `SemanticTree` drives HTML preview, native windows, accessibility, tests,
CLI observation, and agent interaction.

## Read project docs first

Determine whether the current workspace contains the Trel repository itself
(`crates/trel/Cargo.toml` exists).

- **Inside the Trel repository**, read before coding:
  - `README.md` — overview and quick start
  - `docs/guide/usage.md` — full usage guide
  - `AGENTS.md` and `REVIEW.md` — repository rules and high-risk paths
  - `examples/tasks/` — canonical generated `table + form` app
  - `crates/trel-core/src/semantic.rs` and `crates/trel-core/src/builders.rs` — exact `Role` and builder APIs
  - `crates/trel-render-wgpu/README.md` when native rendering is involved
- **Outside the Trel repository**, read the same docs from GitHub if network
  access is available:
  - https://raw.githubusercontent.com/Yunshiro/trel/main/README.md
  - https://raw.githubusercontent.com/Yunshiro/trel/main/docs/guide/usage.md
  - https://raw.githubusercontent.com/Yunshiro/trel/main/crates/trel-render-wgpu/README.md
  - If GitHub is unreachable, rely on this skill and inspect the local Trel
    checkout if the user has one; do not invent APIs.

Trel `0.1.0` is published on crates.io (`cargo install trel-cli`, `cargo add trel trel-render-wgpu`).
When developing against a local Trel checkout, you can also use a path dependency
(`trel = { path = ".../crates/trel" }`) or `trel new --trel-path ...`.

## Choose the right integration path

1. **Standard CRUD app (`table + form`)** — use the spec/codegen workflow.
   Best when the user wants a complete task/records app with filters, sorting,
   selection, inline edit, form dialog, intents, tests, CLI session, and HTML
   preview. `app.toml` declares facts; business logic goes in `src/rules.rs`.
2. **Custom UI or embedding in an existing Rust program** — construct
   `SemanticTree`/`Node` directly with `trel-core` builders, then render with
   `trel-render-html` or `trel-render-wgpu`. The host owns state updates and
   handles emitted `ActionEvent`s.

Do not force the generator beyond its scope: it currently supports one `table`
screen plus at most one `form` dialog. For arbitrary layouts, use direct
semantic trees.

## Workflow for generated apps

1. Locate or create a Trel project:
   ```sh
   cargo install trel-cli
   trel new my-app --dir my-app
   cd my-app
   ```
   Or against a local Trel checkout:
   ```sh
   cargo build -p trel-cli --locked          # inside Trel repo
   TREL="$PWD/target/debug/trel"
   "$TREL" new my-app --trel-path "$PWD/crates/trel" --dir /tmp/my-app
   cd /tmp/my-app
   ```
   If the user already has a project with `app.toml`, work there instead.
2. Edit `app.toml` for types, enums, screens, columns, dialogs, fields,
   intents, permissions, confirm/undo metadata, and hook names. Keep facts
   declarative — no conditions, loops, expressions, or side effects.
3. Implement business rules and hooks in `src/rules.rs`:
   ```rust
   use crate::generated::types::{Task, TaskDraft};
   use trel::prelude::*;

   pub fn seed_tasks(_cx: &mut Ctx) -> Vec<Task> { /* deterministic rows */ }

   pub fn clean_draft(draft: TaskDraft, _cx: &mut Ctx) -> Result<Task, UserError> {
       let title = draft.title.trim().to_owned();
       if title.is_empty() {
           return Err(UserError::field("title", "title cannot be empty"));
       }
       Ok(Task { title, ..draft.into() })
   }
   ```
4. Run `trel gen` after any spec/generator change. **Never hand-edit**
   `src/generated/**` or `tests/generated_*.rs` (`// @generated ... do not
   edit by hand`).
5. Validate and test:
   ```sh
   "$TREL" check    # spec validation, drift check, cargo check
   "$TREL" test     # generated + hand-written tests
   ```
   Add regression tests under `tests/` using `#[trel::test]` and `TestApp`:
   ```rust
   #[trel::test(screen = "Tasks", seed = 7)]
   fn creates_task(app: &mut TestApp) {
       app.act("screens.Tasks/toolbar/new", "click");
       app.act_with("dialog.TaskForm/title", "set-text", "Buy milk");
       app.act("dialog.TaskForm/primary", "click");
       app.expect_state(r#"tasks.items | any(.title == "Buy milk")"#);
   }
   ```
6. Preview/drive the running app:
   ```sh
   "$TREL" run --headless --detach --seed 7
   "$TREL" describe
   "$TREL" tree --role Button
   "$TREL" act screens.Tasks/toolbar/new click
   "$TREL" invoke tasks_create '{"title":"Buy milk"}'
   "$TREL" observe
   "$TREL" preview --serve --open --port 4173
   "$TREL" stop
   ```
   `trel bless` updates semantic snapshots; review diffs first.

## Workflow for direct semantic trees

```rust
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_html::{render_document, RenderOptions};

let tree = SemanticTree::new(
    Node::new("app", Role::Window, "Demo")
        .child(
            Node::new("screen", Role::Screen, "Demo")
                .child(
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
```

Typed builders live in `trel_core::builders` (available via
`use trel::prelude::*;`):

```rust
use trel_core::builders::{ButtonBuilder, TextInputBuilder};

let input = TextInputBuilder::new("title", "Title")
    .value("Buy milk")
    .on_change()
    .build();
let button = ButtonBuilder::new("save", "Save").on_click().build();
```

Native rendering:

```rust
use trel_render_wgpu::{run, RenderOptions};
run(tree, RenderOptions::default())?; // static tree, emits ActionEvent via on_action

// Dynamic host: update *tree after handling event.action / event.node_id
use trel_render_wgpu::run_dynamic;
run_dynamic(tree, options, move |tree, event| {
    // dispatch event to your state machine, then rebuild *tree
})?;
```

Layout/styling uses `trel_core::NodeStyle` (width/height/padding/gap/grid/
flex/background/border/radius...) and theme tokens. Default theme is
`Theme::zinc()`; custom themes are TOML (`Theme::from_toml`) with
`[dark.*]`, `[css]` and `[component.<key>]` overrides. Prefer theme tokens and
semantic `variant`/`size`/`Role` defaults over hard-coded colors/sizes.

## Rules that prevent broken Trel work

- Treat `SemanticTree` as the source of truth. Components are `Role`s, not
  separate widget structs. Stable node ids (for example `screens.Tasks/table/row/<id>`)
  are part of the public interaction contract.
- Declare the actions a node supports via `.action(Action::...)`; do not expect
  interactions without declared actions.
- Keep business logic in `rules.rs` hooks or the host event loop. Do not hide
  side effects inside helpers that bypass intents/actions.
- Run `trel gen && trel check && trel test` after spec changes. Inside the Trel
  repository run `sh scripts/check.sh` before claiming completion (fmt, clippy,
  tests, rustdoc, example gates).
- Do not edit generated files or `examples/tasks/previews/**` by hand. Do not
  update golden PNGs without reviewing the diff (`UPDATE_SNAPSHOTS=1` in
  `crates/trel-render-wgpu`).
- When adding UI, check `Role::ALL` / `trel catalog` and `validate_tree_props` /
  `RenderOptions { strict_props: true, .. }` to avoid schema mistakes.
- Known boundaries: generator supports one `table` screen + one `form` dialog;
  `Map`/`WebView`/`Video`/`Canvas` are placeholders or limited; native shell
  does not auto-bind to a runtime session; see `crates/trel-render-wgpu/README.md`
  for renderer limits.

## Verification checklist

Before finishing a task:

1. State which integration path and files were changed.
2. Run the narrowest relevant tests, then the project gate:
   - inside Trel repo: `sh scripts/check.sh`
   - generated app: `trel gen`, `trel check`, `trel test`
   - HTML preview: `trel preview --out ...` or `cargo run -p trel-render-html --example gallery -- ...`
   - native renderer: targeted `cargo test -p trel-render-wgpu` tests and/or
     `cargo run -p trel-render-wgpu --example render_fixtures -- ...`
3. Report actual commands/results. If a toolchain or GPU adapter is unavailable,
   say exactly what could not run.

## Reference map

| Need | Location |
|---|---|
| Overview / quick start | `README.md` |
| Full usage guide | `docs/guide/usage.md` |
| Roles, `Node`, `NodeState`, `Action` | `crates/trel-core/src/semantic.rs`, `crates/trel-core/src/action.rs` |
| Typed builders | `crates/trel-core/src/builders.rs` |
| Props schema / validation | `crates/trel-core/src/props.rs` |
| Theme | `crates/trel-theme/src/` |
| Runtime / Session / checkpoints | `crates/trel-runtime/src/` |
| CLI help | `trel --help`, `trel <command> --help`, `trel catalog`, `trel docs query` |
| Generated example apps | `examples/tasks/`, `examples/tasks-sqlite/` |
| Native dashboard example | `examples/dashboard/` (`run_dynamic` + wgpu renderer) |
| Native ERP example | `examples/erp/` (`App` + `Session` runtime + wgpu renderer) |
| HTML renderer | `crates/trel-render-html/src/lib.rs` |
| Native renderer | `crates/trel-render-wgpu/README.md`, `crates/trel-render-wgpu/src/lib.rs` |
| Role parity status | `crates/trel-render-wgpu/src/role_matrix.rs`, `.opencode/docs/WGPU_94_ROLE_PARITY_PLAN.md` |
| Platform primitives | `crates/trel-platform-{macos,windows,linux}/README.md` |
