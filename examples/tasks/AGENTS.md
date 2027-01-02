# Tasks (Trel example app)

Read this before editing. Specs declare facts; logic is plain Rust; the runtime is deterministic.

## Commands

- `trel gen` — regenerate `src/generated/` and `tests/generated_tasks.rs` from `app.toml`
- `trel check` — validate spec, detect drift, run `cargo check`
- `trel test` — run generated and hand-written tests
- `trel bless` — update semantic snapshots under `tests/snapshots/`
- `trel run --headless --detach --seed 7` — start a deterministic session
- `trel describe` — compact state + available intents + rev
- `trel tree [--role R] [--label L] [--depth D] [--budget N]` — semantic nodes (flat, with depth)
- `trel invoke <intent> '<json>' [--confirm]` — call an intent (schema validated; `confirm = "always"` requires `--confirm`)
- `trel act <node> <action> [arg]` — semantic action on a node (`click`, `set-text`, `set-value`, `select`)
- `trel observe --since <rev>` — what changed since a revision
- `trel expect state '<query>'` / `trel expect node <id> --value V` — assertions
- `trel trace --last 5`, `trel wait`, `trel undo`, `trel redo`, `trel signal <name> '<json>'`, `trel checkpoint [--out FILE] [--compact]`, `trel restore FILE`, `trel stop`

Checkpoint notes: compact only omits older tree snapshots (it still keeps the bounded log and undo/redo stacks); `trel restore FILE` automatically uploads in token-protected chunks (`restore_begin`/`restore_chunk`/`restore_commit`, ≤64 MiB) so large files work, while restore never adopts the file's principal/actor (the receiving session keeps its current identity) and merges existing taint with checkpoint and restored undo/redo frame taint (union, deduplicated) so restore or later undo/redo cannot clear existing taint.
- `trel preview [--out FILE] [--open] [--theme light|dark|auto|zinc|geist-light|geist-dark] [--theme-file FILE]` — render the current semantic tree as a self-contained HTML preview using `app.theme` tokens (default: Trel Zinc; `--theme-file` overrides `app.theme`; `--theme dark` switches to the theme's dark tokens; `--theme auto` follows `prefers-color-scheme`; buttons, inputs, table, dialog, toast)
- `trel preview --serve [--port 4173] [--open] [--theme light|dark|auto] [--theme-file FILE]` — interactive preview on loopback: clicks, typing, sorting and inline edits drive the live session through `/action` (POST `{node, action, arg?}` → `act`)
- `trel catalog [topic]`, `trel docs query <term>`, `trel explain <code>`

## Workflow

1. Change facts in `app.toml` or logic in `src/rules.rs`.
2. Run `trel gen`, then `trel check`, then `trel test`.
3. For a running app prefer `trel invoke` over `trel act`. After each mutation read `observation.delta` and the new `rev`.
4. Time is virtual: use `trel wait` (never sleep) to fire timers (the delete toast clears after 5000 ms).

## Intents (capabilities)

| intent | input | notes |
|---|---|---|
| `tasks_create` | `{title (1..80), priority?, due?}` | calls `rules::clean_draft` |
| `tasks_edit` | `{id, title?, priority?, due?}` | `due: null` clears the date |
| `tasks_complete` | `{ids?: [uuid]}` | defaults to current selection |
| `tasks_delete` | `{ids?: [uuid]}` | schedules toast + 5000 ms timer, undoable |
| `tasks_toggle` | `{id}` | flips the `done` checkbox |
| `tasks_set_filter` | `{done?: bool\|null, priority?: enum\|null}` | omitted keeps, null clears |
| `tasks_sort` | `{column, direction?}` | omit direction to toggle |
| `tasks_select` | `{ids: [uuid]}` | replaces selection |

## Semantic node ids

- Toolbar: `screens.Tasks/toolbar/new`, `.../complete`, `.../delete`, `.../filter/done`, `.../filter/priority`
- Table headers: `screens.Tasks/table/header/<column>` (click to sort)
- Rows: `screens.Tasks/table/row/<uuid>` (select), `.../done` (click), `.../title|priority|due` (inline edit), `.../edit` (click)
- Toast: `screens.Tasks/toast` (click dismisses)
- Dialog: `dialog.TaskForm/title`, `.../priority`, `.../due`, `.../primary`, `.../cancel`

## Rules

- Never edit files under `src/generated/`; `trel check` reports drift (TREL-GEN-0001/0002).
- `app.toml` declares facts only: no conditions, loops, expressions or style values. Put logic in `src/rules.rs` hooks (`clean_draft(draft, cx) -> Result<Task, UserError>`, `seed_tasks(cx) -> Vec<Task>`).
- Background controls are disabled while the TaskForm dialog is open; close it first (`dialog.TaskForm/cancel` or save).
- Intents with `confirm = "always"` (such as `tasks_delete`) are blocked at runtime with `confirm/required` until invoked with `--confirm` / `confirmed: true` (`TestApp::invoke_confirmed`). Render a `confirm_dialog` node for the UI confirmation step.

## Project map

- `app.toml` — spec: screen `Tasks` (pattern `table`), dialog `TaskForm` (pattern `form`), intents `create`, `edit`, `complete`, `delete`
- `src/rules.rs` — hooks (`seed_tasks`, `clean_draft`)
- `src/generated/` — generated Rust: `types.rs`, `tasks.rs`, `task_form.rs`, `app.rs`, `capabilities.json`
- `tests/` — `tasks.rs` (hand-written) and `generated_tasks.rs` (pattern defaults)
