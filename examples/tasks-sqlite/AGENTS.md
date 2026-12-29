# Tasks SQLite (persistent Trel example)

Read this before editing. This example mirrors `examples/tasks` but declares
`store = "sqlite"` and `store_path = "data/tasks.sqlite3"` so `trel gen` emits
`src/generated/store.rs` plus the `AppInit::store_config` / `App::load_from_store` /
`App::save_to_store` hooks.

## Commands

- `trel gen` — regenerate `src/generated/` and `tests/generated_tasks.rs`
- `trel check` — validate spec, detect drift, run `cargo check`
- `trel test` — run generated tests plus `tests/sqlite_store.rs` (round-trip across restarts)
- `trel run --headless --detach --seed 7` — start a deterministic session that persists rows in
  `data/tasks.sqlite3` (override with `TREL_STORE_PATH`)

## Rules

- Never edit files under `src/generated/` or `tests/generated_*.rs`; change `app.toml` or
  `src/rules.rs` and run `trel gen`.
- Persistent apps still keep filters/sort/selection/dialog/toast in transient state; only the
  record rows are stored (ordered collection `tasks`, JSON objects with stable `id`).
- `TestApp::new` stays in-memory; persistent tests use `TestApp::new_with_store` with a
  temporary `SqliteStore`. The checked-in `tests/sqlite_store.rs` proves form create/edit/delete,
  complete, undo/redo and id ordering survive a restart.
- `store_path` must stay inside the project (no absolute paths, `..` or escaping symlinks);
  never commit the local `data/` SQLite database.
