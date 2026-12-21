//! Static documentation surfaces: `trel explain`, `trel catalog`, `trel docs query`.

use serde_json::{json, Value};
use trel_spec::explain;

const RUNTIME_RULES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "intent/unknown",
        "Unknown intent",
        "The invoked intent is not in this app's capability manifest.",
        "Use one of the names returned by `trel describe` (field `intents`).",
        "trel invoke tasks_create '{\"title\":\"Buy milk\"}'",
    ),
    (
        "input/invalid",
        "Invalid invoke input",
        "Input failed JSON Schema validation or type conversion (details.pointer shows where).",
        "Fix the value at the pointer; check the schema with `trel catalog` or the message `expected`.",
        "trel invoke tasks_create '{\"title\":\"Buy milk\"}'",
    ),
    (
        "input/missing-arg",
        "Missing action argument",
        "`set-text`, `set-value`, `key` or `drag` requires an argument.",
        "Pass the argument after the action name.",
        "trel act dialog.TaskForm/title set-text \"Buy milk\"",
    ),
    (
        "node/unknown",
        "Unknown semantic node",
        "No node with that id exists in the current semantic tree.",
        "Call `trel tree --label ...` or `trel describe` and use an id from the current tree. Row ids use record primary keys.",
        "trel tree --role row",
    ),
    (
        "node/action-not-allowed",
        "Action not listed on node",
        "The node exists but its `actions` list does not include the requested action.",
        "Inspect the node's `actions` field in `trel tree`.",
        "trel tree --role button",
    ),
    (
        "node/disabled",
        "Node is disabled",
        "The control is currently disabled (for example background controls while a modal dialog is open, or bulk buttons with an empty selection).",
        "Satisfy the precondition first (close the dialog, select rows) and retry.",
        "trel act screens.Tasks/table/row/<id> select",
    ),
    (
        "validation/field",
        "Field validation failed",
        "A create/edit hook or the default cleaner rejected a field. For form submits the error is attached to the dialog field instead.",
        "Fix the field named in `field`; for direct `invoke` calls the whole operation is rolled back.",
        "trel invoke tasks_create '{\"title\":\"Buy milk\"}'",
    ),
    (
        "validation/invalid",
        "Invalid operation",
        "The operation is not meaningful in the current state, e.g. a bulk action with nothing selected.",
        "Select rows first or pass explicit `ids`.",
        "trel invoke tasks_delete '{\"ids\":[\"<uuid>\"]}'",
    ),
    (
        "not-found",
        "Record not found",
        "A referenced record id does not exist.",
        "Use ids from `trel tree --role row` or `trel observe`.",
        "trel tree --role row",
    ),
    (
        "expect/failed",
        "Expectation failed",
        "A state query or node check evaluated to false. The error details include the query or the mismatching field.",
        "Inspect state with `trel describe` / `trel tree`, then adjust the query or the app.",
        "trel expect state 'tasks.total == 3'",
    ),
    (
        "expect/query",
        "Malformed state query",
        "The state query has a syntax error or references a missing path.",
        "Use `path [| any|all(.field op literal)]` or `path op literal`; strings use double quotes.",
        "trel expect state 'tasks.items | any(.title == \"Buy milk\")'",
    ),
    (
        "undo/empty",
        "Nothing to undo",
        "The undo stack is empty.",
        "Undo only reverts undoable transitions (mutations); read-only calls are not recorded.",
        "trel undo",
    ),
    (
        "protocol/unauthorized",
        "Unauthorized session request",
        "The request token does not match the running session.",
        "Re-run `trel run --headless --detach` to refresh `.trel/session.json`.",
        "trel run --headless --detach --seed 7",
    ),
];

pub fn explain_json(code: &str) -> Option<Value> {
    if let Some(rule) = explain(code) {
        return Some(json!({
            "code": rule.code,
            "title": rule.title,
            "cause": rule.cause,
            "fix": rule.fix,
            "example": rule.example,
            "docs": format!("trel://diagnostics/{}", rule.code),
        }));
    }
    RUNTIME_RULES.iter().find(|(c, _, _, _, _)| *c == code).map(
        |(c, title, cause, fix, example)| {
            json!({
                "code": c,
                "title": title,
                "cause": cause,
                "fix": fix,
                "example": example,
                "docs": format!("trel://diagnostics/{c}"),
            })
        },
    )
}

pub fn catalog(topic: Option<&str>) -> Result<Value, String> {
    let full = json!({
        "schema": 1,
        "patterns": {
            "table": {
                "usage": "[screens.<Name>] pattern = \"table\" + [patterns.<Name>.table]",
                "options": {
                    "columns": "required, non-empty array of record fields; at most one Bool column (checkbox)",
                    "sortable": "subset of columns; Text, Enum, Date and Date? are sortable",
                    "filterable": "subset of columns; Bool and Enum are filterable",
                    "selectable": "\"multi\" (MVP value)",
                    "bulk": "subset of [\"complete\", \"delete\"]; each needs a matching intent",
                    "inline_edit": "bool; lets agents set-text/set-value directly on table cells"
                },
                "builtin_capabilities": ["<screen>_create", "<screen>_edit", "<screen>_complete", "<screen>_delete", "<screen>_toggle", "<screen>_set_filter", "<screen>_sort", "<screen>_select"],
                "actions": {
                    "toolbar/new": "click -> opens the form dialog in create mode",
                    "toolbar/<bulk>": "click -> runs the bulk intent on the current selection",
                    "toolbar/filter/<field>": "set-value -> All | Open/Done (Bool) | enum variant",
                    "table/header/<column>": "click -> sort by column (toggles direction)",
                    "table/row/<id>": "select -> toggle row selection",
                    "table/row/<id>/<bool column>": "click -> toggle checkbox",
                    "table/row/<id>/<column>": "set-text / set-value -> inline edit",
                    "table/row/<id>/edit": "click -> opens the form dialog in edit mode"
                }
            },
            "form": {
                "usage": "[dialogs.<Name>] pattern = \"form\" + fields + open_from",
                "fields": "non-empty array of record fields; id is not allowed; supported types: Text, Date, Date?, Bool, Enum",
                "open_from": "list of screen intents such as [\"Tasks.create\", \"Tasks.edit\"]",
                "actions": {
                    "dialog/<Name>/<field>": "set-text for Text/Date, set-value for Enum, click toggles Bool",
                    "dialog/<Name>/primary": "click -> validate via clean_draft hook and save",
                    "dialog/<Name>/cancel": "click -> close without saving"
                }
            }
        },
        "value_types": ["Uuid", "Bool", "Date", "Text", "Text(min..=max)", "Text(min..)", "Text(..=max)", "<Enum>", "<Type>?"],
        "actions": [
            {"name": "click", "arg": false, "used_on": ["button", "checkbox", "column_header", "toast"]},
            {"name": "set-text", "arg": true, "used_on": ["text_input", "editable cell"]},
            {"name": "set-value", "arg": true, "used_on": ["combobox"]},
            {"name": "select", "arg": false, "used_on": ["row"]}
        ],
        "roles": ["window", "screen", "toolbar", "heading", "text", "button", "icon_button", "text_input", "textarea", "combobox", "checkbox", "radio", "switch", "table", "column_header", "row", "cell", "tag", "avatar", "progress", "spinner", "skeleton", "scrollbar", "card", "banner", "tooltip", "dialog", "drawer", "status", "empty", "toast", "list", "list_item", "tab_list", "tab", "separator"],
        "components": {
            "preview_roles": {
                "button": "primary | secondary | small (description = \"small\") | disabled (enabled=false) | loading (busy=true)",
                "icon_button": "label = accessible name, value = icon (plus|x|search|more|check|chevron-down|chevron-right|pencil|trash|filter|sliders|download|refresh|external|menu|inbox); description tokens: primary | ghost | sm | lg; tooltip child switches from native title to hover/focus bubble; busy/disabled supported",
                "text_input": "label, value, description (hint/placeholder), required, enabled, invalid message",
                "textarea": "same as text_input with a multi-line box",
                "combobox": "select trigger with value + description options",
                "checkbox": "checked bool; standalone or in table rows",
                "radio": "checked bool; single choice, group with List",
                "switch": "checked bool toggle (40x24 track, ink when on)",
                "tag": "selected -> ink pill; description tone: ink | slate | low | live dot",
                "tooltip": "label = bubble text; description placement: top (default) | bottom | left | right; rendered static in galleries, as hover/focus bubble when a child of icon_button",
                "avatar": "initials from label; description size: sm | md | lg",
                "progress": "value = 0..100 percentage; omit value for indeterminate",
                "spinner": "description size: sm | md | lg",
                "skeleton": "description shape: line | title | circle | pill | block; value = css width",
                "scrollbar": "value = thumb position ratio 0..1; description \"horizontal\" switches orientation",
                "banner": "label + value text; description \"inverse\" for ink-on-white; busy=true swaps marker for spinner",
                "card": "hairline surface wrapper for galleries; description \"wide\" spans both columns",
                "dialog": "modal overlay (scrim + panel); fields and primary/secondary buttons",
                "drawer": "side sheet overlay; label = title, description \"left\" anchors left (default right), children = body content",
                "empty": "empty state: label = title, description = supporting copy, optional action children",
                "tab_list + tab": "tab selected = ink underline, enabled=false = disabled",
                "separator": "1px hairline rule"
            }
        },
        "hooks": {
            "app.init": "fn(cx: &mut Ctx) -> Vec<Record>; seeds initial rows",
            "intents.create/edit.handler": "fn(draft: RecordDraft, cx: &mut Ctx) -> Result<Record, UserError>; omit for the default text-trimming cleaner"
        },
        "example_spec": "[types.Task]\nid = \"Uuid\"\ntitle = \"Text(1..=80)\"\ndone = \"Bool\"\npriority = \"Priority\"\ndue = \"Date?\""
    });
    match topic {
        None => Ok(full),
        Some(topic) => {
            let key = topic.to_ascii_lowercase();
            if let Some(value) = full.get(&key) {
                return Ok(json!({ "topic": topic, "value": value.clone() }));
            }
            for section in ["patterns", "value_types", "hooks", "components"] {
                if let Some(value) = full.get(section).and_then(|v| v.get(&key)) {
                    return Ok(json!({ "topic": topic, "value": value.clone() }));
                }
            }
            Err(format!(
                "unknown catalog topic `{topic}`; try one of: patterns, table, form, actions, roles, components, preview_roles, value_types, hooks, example_spec"
            ))
        }
    }
}

const DOCS: &[(&str, &str, &str, &str)] = &[
    (
        "workflow",
        "Agent workflow",
        "workflow gen check test run describe invoke act observe expect trace undo",
        "1. Edit app.toml (facts) or src/rules.rs (logic). 2. `trel gen` rewrites src/generated and tests/generated_<screen>.rs. 3. `trel check` validates the spec, detects drift and runs cargo check. 4. `trel test` runs generated + hand-written tests. 5. `trel run --headless --detach --seed 7` starts a deterministic session. 6. Operate with `trel describe`, `trel tree`, `trel invoke`, `trel act`, `trel expect`, `trel trace`.",
    ),
    (
        "intents",
        "Prefer intents over semantic actions",
        "intent capability invoke risk confirm undoable prefer",
        "Layer 1 (default): `trel invoke <intent> '<json>'`. Inputs are validated against the JSON Schema from the capability manifest before the state machine runs. Layer 2 (fallback): `trel act <node> <action> [arg]` on a semantic node. Snapshot tests (screenshots) are out of scope for the headless MVP.",
    ),
    (
        "expect",
        "State query syntax",
        "expect state query any all contains == != predicate assertion",
        "Grammar: `path op literal` or `path | any(.field op literal)` / `path | all(.field op literal)`. Operators: == != < <= > >= contains. Literals: \"string\", number, true, false, null. Examples: `tasks.total == 3`, `tasks.items | any(.title == \"Buy milk\")`, `tasks.items | all(.done == false)`, `dialog.name == \"TaskForm\"`, `dialog.errors.title contains \"empty\"`.",
    ),
    (
        "observations",
        "Observation and revisions",
        "observe rev delta since changed added removed rows_added",
        "Every successful transition increments `rev` and records the semantic tree. `trel observe --since <rev>` returns `added`, `removed` and `changed` node ids since that revision (the most recent 256 revisions are retained; older revs fail with `validation/invalid`). `invoke`/`act` responses include `observation.delta` with tree changes merged with domain deltas such as `rows_added`, `rows_updated`, `rows_removed`.",
    ),
    (
        "table",
        "Table pattern",
        "table columns sortable filterable selectable bulk inline_edit row",
        "Declare `[screens.Tasks] pattern = \"table\"` and `[patterns.Tasks.table]`. Columns reference record fields; at most one Bool column is rendered as a checkbox. Sortable accepts Text/Enum/Date; filterable accepts Bool/Enum. Selection is multi. Bulk actions `complete` and `delete` need intents of the same name. Rows use the record primary key in their node id: `screens.Tasks/table/row/<uuid>`.",
    ),
    (
        "form",
        "Form dialog pattern",
        "form dialog fields open_from submit validation errors primary cancel",
        "Declare `[dialogs.TaskForm] pattern = \"form\" fields = [...] open_from = [\"Tasks.create\", \"Tasks.edit\"]`. Opening create/edit from the table fills a typed draft. Clicking `dialog.TaskForm/primary` validates date text, calls the intent's `handler` (or the default cleaner) and shows field errors on the dialog without closing it. Cancel discards the draft.",
    ),
    (
        "hooks",
        "Hand-written hooks",
        "handler hook rules clean_draft init Ctx UserError seed",
        "Specs only declare facts. Put logic in src/rules.rs. `handler = \"rules::clean_draft\"` on create/edit receives `(draft: RecordDraft, cx: &mut Ctx) -> Result<Record, UserError>`; return `UserError::field(\"title\", \"...\")` to attach an error to a form field. `app.init = \"rules::seed_notes\"` receives `(cx: &mut Ctx) -> Vec<Record>`. Handlers must be pure: ids and time come from `cx`.",
    ),
    (
        "determinism",
        "Determinism, virtual clock and undo",
        "determinism seed clock timer effect undo wait replay",
        "Ids come from a seeded RNG (`cx.new_uuid()`). Timer effects are scheduled on a virtual clock and only fire when `trel wait` (or `TestApp::wait`) advances it. No real time, network or randomness is used by the headless runtime. Undoable intents snapshot the app; `trel undo` restores the snapshot and pending timers. Replaying the same seed and operations yields the same state hash and semantic tree.",
    ),
    (
        "origin",
        "Provenance on semantic nodes",
        "origin trust chrome app_data user_content agent_output provenance source",
        "Every semantic node carries `origin { trust, source, author }`. Static labels and controls are `chrome`; record-backed values such as table cells are `app_data` with source `store:<collection>`. Use `user_content` / `agent_output` constructors in custom components for untrusted text.",
    ),
    (
        "forbidden",
        "Things not to do",
        "forbidden do not edit generated drift bypass tokens rules",
        "Do not edit files under src/generated (trel check reports drift; change app.toml or rules.rs and run `trel gen`). Do not put conditions, loops, expressions or style values in app.toml. Do not bypass intents by writing side effects in hooks. Do not sleep or poll for timers; use `trel wait` / `TestApp::wait`.",
    ),
    (
        "errors",
        "Diagnostics and error codes",
        "error diagnostic code explain drift invalid node disabled expect",
        "Run `trel explain <code>` for any code. Spec diagnostics look like TREL-SPEC-0142 and include a JSON Pointer location and an `expected` hint. Drift diagnostics are TREL-GEN-0001/0002/0003. Runtime errors (node/disabled, expect/failed, ...) are returned as `{\"ok\":false,\"error\":{...}}` with a structured `code`.",
    ),
    (
        "preview",
        "Visual HTML preview",
        "preview html visual design screenshot theme geist button input table dialog toast switch radio tag progress spinner skeleton avatar tabs banner card icon drawer tooltip scrollbar empty",
        "`trel preview [--out FILE] [--open]` snapshots the running session's semantic tree and renders it as a self-contained HTML page styled with the built-in Geist Light design tokens (trel-theme + trel-render-html). Components: buttons (primary/secondary/small/disabled/loading), icon buttons (primary/ghost/sm/lg/busy + hover tooltips), text inputs, textarea, selects, checkboxes, radios, switches, tags, avatars, progress, spinners, skeletons, scrollbars, tabs, banners, tooltips, cards, empty state, table (sortable headers, badges, inline edit, empty state), dialog, drawer and toast. `trel preview --serve [--port 4173] [--open]` (Unix only) starts a loopback HTTP server with an interactive page: clicking buttons, icon buttons, rows, checkboxes, sortable headers, filter/enum comboboxes, inline-editing cells, typing in dialog fields and dismissing the toast all send semantic actions to the running session (POST /action -> act -> fresh semantic tree -> HTML morph) using a per-process token, same-origin checks and a request size limit, so the browser is a real client of the same state machine. `cargo run -p trel-render-html --example gallery -- <out.html>` renders the full component gallery; add `--drawer <out.html>` for a Tasks screen with the drawer open. The GPU renderer and PNG golden images are not part of this MVP.",
    ),
];

pub fn docs_query(term: &str) -> Value {
    let needle = term.to_lowercase();
    let mut scored: Vec<(i32, usize)> = Vec::new();
    for (i, (anchor, title, keywords, body)) in DOCS.iter().enumerate() {
        let mut score = 0;
        if title.to_lowercase().contains(&needle) {
            score += 3;
        }
        if anchor.to_lowercase().contains(&needle) {
            score += 3;
        }
        if keywords.to_lowercase().contains(&needle) {
            score += 2;
        }
        if body.to_lowercase().contains(&needle) {
            score += 1;
        }
        if score > 0 {
            scored.push((score, i));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let results: Vec<Value> = scored
        .into_iter()
        .take(3)
        .map(|(score, i)| {
            let (anchor, title, _, body) = DOCS[i];
            json!({
                "anchor": format!("trel://docs/{anchor}"),
                "title": title,
                "score": score,
                "snippet": body,
            })
        })
        .collect();
    json!({ "query": term, "results": results })
}
