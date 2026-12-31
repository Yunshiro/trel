//! Static documentation surfaces: `trel explain`, `trel catalog`, `trel docs query`.

use serde_json::{json, Value};
use trel_core::Role;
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
        "`set-text`, `set-value`, `key`, `drag`, `resize`, `scroll`, `window-event` or `compose-text` requires an argument.",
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
        "trel invoke tasks_delete '{\"ids\":[\"<uuid>\"]}' --confirm",
    ),
    (
        "confirm/required",
        "Confirmation required",
        "The intent declares `confirm = \"always\"`, or `confirm = \"when_tainted\"` while the session or call input is tainted, and was invoked without explicit confirmation.",
        "Re-run with `trel invoke <intent> '<json>' --confirm`, or pass `confirmed: true` over RPC / `TestApp::invoke_confirmed`.",
        "trel invoke tasks_delete '{\"ids\":[\"<uuid>\"]}' --confirm",
    ),
    (
        "forbidden",
        "Capability not granted",
        "The session principal does not hold the capability required by the intent (explicit `IntentSpec.capability` or the intent name).",
        "Start the session with a principal that holds the capability (`Session::launch_with_principal` / `Session::set_principal`).",
        "Principal::new(\"editor\", [\"tasks_create\"])",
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
        "redo/empty",
        "Nothing to redo",
        "The redo stack is empty, or a new undoable operation cleared it.",
        "Redo only re-applies an operation that was just undone and not superseded by a new undoable operation.",
        "trel redo",
    ),
    (
        "runtime/signal-loop",
        "Signal feedback loop",
        "One command caused more than 64 chained host-signal deliveries (`Effect::Signal` -> `HostEvent::Signal` -> `Effect::Signal` ...). The whole command chain was rolled back, including logs and revisions.",
        "Break the cycle: handle the signal without emitting the same signal again, or emit it from an explicit user action instead of from `on_event`.",
        "trel signal ping '{\"n\":1}'",
    ),
    (
        "runtime/timer-loop",
        "Timer cascade loop",
        "One `trel wait` / `TestApp::wait` call fired more than 1000 pending timers without becoming idle (timer handlers kept scheduling new timers). The whole wait was rolled back atomically, restoring the clock, timer queue, app state, revisions, log and undo/redo stacks.",
        "Stop rescheduling the same timer from a timer handler (`HostEvent::TimerFired`), or reduce the cascade so it settles below 1000 steps; failing `wait()` leaves pending timers in place so it can be retried after fixing the handler.",
        "trel wait",
    ),
    (
        "checkpoint/invalid",
        "Invalid session checkpoint",
        "The checkpoint JSON is malformed, structurally inconsistent, or its app snapshot/state hash/semantic tree/capabilities do not match the running application. Undo/redo frame labels, timer orders, snapshot/log contiguity, log timestamps, effect ids/statuses and frame snapshot restorability are validated too. Identity is bound to the receiving session: the checkpoint's declared actor/principal are never adopted (the session keeps its own identity), while checkpoint taint and restored undo/redo frame taint are merged (union, deduplicated) into the session's existing taint, so restore and subsequent undo/redo can never clear existing taint.",
        "Export the checkpoint from the same app with `Session::export_checkpoint` / `trel checkpoint` and restore it before changing the app code; check `state_hash` and `version`. Use `from_checkpoint_with_principal` (or `from_checkpoint_as`) for an explicit caller identity; plain `from_checkpoint` uses the capability-less safe default.",
        "trel checkpoint --out .trel/checkpoint.json",
    ),
    (
        "checkpoint/version",
        "Unsupported checkpoint version",
        "The checkpoint was written by a different checkpoint format version.",
        "Re-export the checkpoint with the current runtime; restore is atomic and leaves the session unchanged on version mismatch.",
        "trel restore .trel/checkpoint.json",
    ),
    (
        "checkpoint/io",
        "Checkpoint file error",
        "The checkpoint file could not be read, written or serialized.",
        "Check the path, permissions and free space; use `--out` with a writable directory.",
        "trel checkpoint --out .trel/checkpoint.json",
    ),
    (
        "checkpoint/too-large",
        "Checkpoint file too large",
        "`trel restore FILE` refused a checkpoint file larger than the 64 MiB restore limit before contacting the session.",
        "Export a smaller checkpoint (for example `trel checkpoint --compact --out FILE`); the transport limit is 64 MiB.",
        "trel checkpoint --compact --out .trel/checkpoint.json",
    ),
    (
        "protocol/request-too-large",
        "Protocol request or restore upload too large",
        "A request line exceeds the 1 MiB line limit, or a chunked restore exceeds 64 MiB total, 128 KiB per chunk or its declared `total_bytes`.",
        "Keep request lines under 1 MiB and split checkpoint uploads into chunks of at most 128 KiB (`trel restore FILE` does this automatically); the total checkpoint limit is 64 MiB.",
        "trel restore .trel/checkpoint.json",
    ),
    (
        "protocol/upload-not-found",
        "Chunked restore upload not found",
        "The `upload_id` is unknown, expired after 60 seconds of inactivity, was aborted, was replaced by a newer `restore_begin`, or was already committed (successfully or with an error).",
        "Call `restore_begin { total_bytes }` again and resend the chunks before committing; `trel restore FILE` starts a fresh upload each invocation.",
        "restore_begin { \"total_bytes\": 12345 }",
    ),
    (
        "protocol/unauthorized",
        "Unauthorized session request",
        "The request token does not match the running session.",
        "Re-run `trel run --headless --detach` to refresh `.trel/session.json`.",
        "trel run --headless --detach --seed 7",
    ),
    (
        "protocol/bad-request",
        "Malformed session protocol request",
        "A request line was not valid JSON or did not decode as a protocol request object.",
        "Send one JSON request object per line (or use `trel` CLI / the client API); restart the session with the matching CLI version if the protocol changed.",
        "{\"id\":1,\"token\":\"<token>\",\"method\":\"describe\",\"params\":{}}",
    ),
    (
        "protocol/unknown-method",
        "Unknown session protocol method",
        "The request `method` is not implemented by the running session.",
        "Use a supported method name (describe, tree, invoke, act, observe, trace, wait, undo, redo, signal, checkpoint, restore, ...) and restart the session with the matching `trel` CLI version after upgrading.",
        "trel describe",
    ),
    (
        "protocol/invalid-response",
        "Invalid session protocol response",
        "The session returned a response that violates the line protocol schema, for example `restore_begin` succeeded without returning `upload_id`.",
        "Restart the session with the same `trel` CLI version (`trel stop` then `trel run --headless --detach`) and retry; do not mix CLI and session binaries from different versions.",
        "trel restore .trel/checkpoint.json",
    ),
    (
        "protocol/error",
        "Unknown session protocol error",
        "The session rejected a request without a structured error object, so the client fell back to a generic protocol error.",
        "Restart the session with the matching `trel` CLI version and retry; if it persists, re-run `trel run --headless --detach` to refresh the session descriptor.",
        "trel describe",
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

fn schema_value(role: Role) -> Value {
    let schema = role.schema();
    let mut value = serde_json::to_value(schema).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        // Surface the most queried description fields at the top level as well as under
        // `description` for ergonomic CLI/JSON consumption.
        if let Some(description) = object.get("description").cloned() {
            if let Some(description) = description.as_object() {
                for key in ["mode", "flags", "props"] {
                    if let Some(field) = description.get(key) {
                        object.insert(key.to_string(), field.clone());
                    }
                }
            }
        }
    }
    value
}

const SCHEMA_PREFIXES: [&str; 6] = [
    "schema:",
    "schema/",
    "component:",
    "components:",
    "role:",
    "role/",
];

fn resolve_schema_role(topic: &str) -> Option<Role> {
    let key = topic.to_ascii_lowercase();
    let name = SCHEMA_PREFIXES
        .iter()
        .find_map(|prefix| key.strip_prefix(prefix))?;
    Role::parse(&name.replace('-', "_"))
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
            {"name": "set-value", "arg": true, "used_on": ["combobox", "slider", "date_picker", "rating"]},
            {"name": "select", "arg": false, "used_on": ["row", "list_item", "tab"]},
            {"name": "press", "arg": false, "used_on": [], "note": "reserved semantic press gesture; no role schema declares it yet"},
            {"name": "focus", "arg": false, "used_on": ["interactive controls"]},
            {"name": "scroll-into-view", "arg": false, "used_on": ["list", "scroll", "scrollbar"]},
            {"name": "key", "arg": true, "used_on": ["text_input", "menu"]},
            {"name": "drag", "arg": true, "used_on": ["upload", "scrollbar", "row", "list_item", "card", "column_header", "tab"], "note": "single-string argument on Action::Drag; structured DragPayload (source/target ids, indices, columns, coordinates, string payload) travels via HostEvent::Drag / Session::act_drag / RPC drag / trel drag"},
            {"name": "hover", "arg": false, "used_on": ["button", "row", "list_item", "card", "tab", "chip", "column_header"]},
            {"name": "resize", "arg": true, "used_on": ["window", "column_header"]},
            {"name": "scroll", "arg": true, "used_on": ["list", "scroll", "tree_view", "scrollbar"]},
            {"name": "close", "arg": false, "used_on": ["dialog", "drawer", "bottom_sheet", "confirm_dialog", "toast", "menu", "popover", "window"]},
            {"name": "window-event", "arg": true, "used_on": ["window"]},
            {"name": "compose-text", "arg": true, "used_on": ["text_input", "textarea", "search", "tag_input", "masked_input", "otp_input", "editable cell"]}
        ],
        "host_events": {
            "drag": "DragPhase start|over|drop|cancel + DragPayload { source_id, source_parent_id?, source_index?, source_column?, target_id?, target_parent_id?, target_index?, target_column?, x?, y?, payload, selected_ids? }; Session::act_drag(phase, payload) / Session::drag_drop(payload) / RPC drag { phase, payload } / trel drag",
            "window": "WindowEvent { kind, window_id?, width?, height?, x?, y?, scale_factor?, payload? }; Session::window_event / RPC window_event / trel window-event; kinds include focus, blur, resize, moved, close-request, scale-factor-changed and theme-changed",
            "text_composition": "TextCompositionEvent { node, phase: start|update|commit|cancel, text?, cursor? }; Session::text_composition / RPC text_composition / trel text-composition; cursor counts Unicode scalar values",
            "generic": "Session::host_event(HostEvent) / RPC host_event; Signal delegates to Session::signal (existing log shape), TimerFired is delivered by wait(); Drag/Window/TextComposition are logged as CommandRecord::HostEvent and are non-undoable (redo preserved)",
            "validation": "Drag source must exist, be enabled and declare Action::Drag; target (when present) must exist; coordinates must be finite; text composition node must exist and be enabled; cursor must be <= character length; window kind must be non-empty (<=128 chars) and geometry finite"
        },
        "roles": ["window", "screen", "toolbar", "heading", "text", "button", "icon_button", "text_input", "textarea", "combobox", "checkbox", "radio", "switch", "table", "column_header", "row", "cell", "tag", "avatar", "progress", "spinner", "skeleton", "scrollbar", "card", "banner", "tooltip", "dialog", "drawer", "status", "empty", "toast", "list", "list_item", "tab_list", "tab", "separator", "stack", "positioned", "grid", "wrap", "padding", "spacer", "scroll", "icon", "image", "badge", "slider", "number_input", "search", "multi_select", "segmented_button", "date_picker", "time_picker", "popup_menu", "bottom_sheet", "loading_overlay", "confirm_dialog", "form", "form_field", "pagination", "expansion_tile", "breadcrumb", "tree_view", "stepper", "chip", "upload", "color_picker", "rating", "tag_input", "masked_input", "otp_input", "timeline", "carousel", "calendar", "statistic", "chart", "heatmap", "code_viewer", "rich_text", "tab_panel", "popover", "hover_card", "command_palette", "context_menu", "refresh_indicator", "app_bar", "navigation_bar", "navigation_rail", "navigation_drawer", "scaffold", "map", "web_view", "video", "canvas"],
        "components": {
            "preview_roles": {
                "button": "primary | secondary | small (description = \"small\") | disabled (enabled=false) | loading (busy=true)",
                "icon_button": "label = accessible name, value = icon (plus|x|search|more|check|chevron-down|chevron-right|chevron-left|chevron-up|pencil|trash|filter|sliders|download|upload|refresh|external|menu|inbox|home|user|calendar|clock|star|info|warning|lock|arrow-right); description tokens: primary | ghost | sm | lg; tooltip child switches from native title to hover/focus bubble; busy/disabled supported",
                "text_input": "label, value, description (hint/placeholder plus option tokens: password | clear | mono | counter | maxlength=N | prefix=TEXT | suffix=TEXT), required, enabled, invalid message",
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
                "separator": "1px hairline rule; description \"vertical\" renders a vertical separator",
                "stack": "overlay children in the same grid cell; description alignment: top-left (default) | top-right | bottom-left | bottom-right | center | top | bottom | left | right | stretch",
                "positioned": "stack child wrapper; description alignment: top-left | top-right | bottom-left | bottom-right | center | top | bottom | left | right",
                "grid": "CSS grid container; description tokens: cols=N (1..=12, default 2) | gap=N; value numeric fallback for cols",
                "wrap": "flex wrap container; description tokens: gap=N | start | end",
                "padding": "description tokens: p=N | px=N | py=N | pt/pr/pb/pl=N (px, 0..=256); value numeric fallback for p",
                "spacer": "flexible spacer for row/list layouts",
                "scroll": "scrollable container; description tokens: horizontal | max-h=N | max-w=N; value numeric fallback for the max size",
                "icon": "label = accessible name (empty -> decorative aria-hidden), value = icon name, description tokens: sm | lg | muted | accent",
                "image": "label = alt text, value = src (http/https/relative/data:image png|jpeg|gif|webp|avif|svg+xml), description tokens: sm | md | lg | rounded | circle | contain | w=N | h=N; unsafe schemes render fallback",
                "badge": "standalone badge or wrapper around children; label = accessible name, value = badge text, description tokens: dot | accent | muted",
                "slider": "value = current value, description tokens: min=N | max=N | step=N | suffix=UNIT; emits set-value on change",
                "number_input": "value = numeric text, description tokens: min=N | max=N | step=N | prefix=TEXT | suffix=TEXT; emits set-value on change",
                "search": "label = accessible label, value = query, description = placeholder/hint; optional children render as a results panel (buttons/list) below the input; emits set-text on change",
                "multi_select": "label = field label, description = hint, children = checkbox option nodes; each option toggles via its own action",
                "segmented_button": "label = group name; children = button/tab options with selected state; each segment clicks its child node",
                "date_picker": "label = accessible name, value = selected YYYY-MM-DD (or description month=YYYY-MM); renders a month grid; day and month navigation emit set-value on the date_picker node",
                "time_picker": "label, value = HH:MM, description token step=SECONDS; native time input emits set-value on change",
                "popup_menu": "label = menu accessible name, children = Button/ListItem menu items; expanded=false hides the menu; Button items emit click on their own node",
                "bottom_sheet": "bottom-anchored modal sheet rendered as a document overlay; label = title, description = subtitle, children = sheet body; expanded=false hides it",
                "loading_overlay": "status surface with spinner; label = primary text, description = secondary text",
                "confirm_dialog": "compact modal alertdialog overlay; label = title, description = message, children = action buttons (e.g. Cancel / Delete); expanded=false hides it",
                "toast": "label = message; optional action children (buttons) render inline; multiple toasts stack in the document overlay",
                "table": "description tokens: sticky | virtual | dense | striped | page=N | page-size=N; ColumnHeader description tokens: w=N | pin=left|right | hidden; Row description token depth=N renders tree indentation; Row state expanded=true renders a detail row",
                "form": "form container (role=form) grouping form_field/inputs/actions",
                "form_field": "field wrapper: label = field label, description = hint, children = control node, invalid state renders field-error",
                "pagination": "value = current page (1-based), description token pages=N; prev/next/page buttons emit set-value on the pagination node",
                "expansion_tile": "label = title, description = subtitle, state expanded=true shows children; header click emits click on the node",
                "breadcrumb": "children = crumb items; last crumb renders aria-current=page; button children click their own node",
                "tree_view": "children = tree items (ListItem) recursively nested; state expanded=false hides children; description is metadata",
                "stepper": "children = step items; first selected child is current, earlier steps render done, later upcoming",
                "chip": "description tokens: filter | choice | input | action | dismissible; selected = ink state; Click actions and input remove button emit actions",
                "upload": "dashed drop zone: label = title, description = hint, children = action buttons",
                "color_picker": "label + value hex color; input[type=color] emits set-value on change",
                "rating": "value = 0..max, description token max=N (default 5); star buttons emit set-value on the rating node",
                "tag_input": "label + value comma-separated tags + text input (description = placeholder) emitting set-text",
                "masked_input": "label + value, description = mask placeholder e.g. (XXX) XXX-XXXX; emits set-text",
                "otp_input": "label + value, description token length=N; emits set-text",
                "timeline": "ordered list; children = timeline items rendered with dot and connector line",
                "carousel": "value = active slide index; children = slides; prev/next/dots emit set-value on the carousel node",
                "calendar": "same month grid as date_picker (standalone calendar)",
                "statistic": "label + value + description (delta/caption) KPI card",
                "chart": "value = comma-separated numbers rendered as a bar chart; label = accessible name",
                "heatmap": "value = comma-separated levels 0..4, description token cols=N; renders intensity cells",
                "code_viewer": "label = accessible name, value = code text, description tokens: lang=NAME | diff (prefix +/- lines highlighted)",
                "rich_text": "value (or label) = structured Markdown: # headings (1-6), paragraphs, nested ordered/unordered lists, > blockquotes, fenced code blocks with optional language (approximate syntax highlighting for rust/json/js/ts/python/bash/toml/html/xml/css/diff plus copy button in interactive preview), aligned pipe tables, horizontal rules, **bold**, *italic*, ~~strikethrough~~, `code`, safe [links](url); chat fence extensions reasoning/thinking, tool_call/tool and file_patch/patch render as escaped <details> folds with optional status=running|done|error, open and kind-specific title/name/id/path attributes; HTML is escaped; streaming MarkdownStream/MarkdownDelta/diff/patch APIs live in trel_render_html::markdown",
                "tab_panel": "selected=true shows children; otherwise hidden; role=tabpanel",
                "popover": "label = title, description = body; panel with dialog semantics",
                "hover_card": "hover_card variant of popover with stronger border",
                "command_palette": "label = accessible name, description = input placeholder, Button children render as command items in a menu list",
                "context_menu": "popup_menu styled as a right-click context menu",
                "refresh_indicator": "inline spinner + label status",
                "app_bar": "header banner with title (label) and action children",
                "navigation_bar": "bottom navigation: children = Button/Tab items with value icon name and selected state",
                "navigation_rail": "vertical navigation rail: same children contract as navigation_bar",
                "navigation_drawer": "inline navigation panel with title (label) and children",
                "scaffold": "page scaffold container wrapping children",
                "map": "static map placeholder: label + value coordinates (lat,lng)",
                "web_view": "iframe for http(s) URLs (sandboxed, no-referrer); non-http(s) or missing URL renders fallback",
                "video": "HTML5 video for http(s)/relative/data:video URLs; unsafe URL renders fallback",
                "canvas": "canvas element; label = accessible name, description tokens w=N h=N"
            }
        },
        "hooks": {
            "app.init": "fn(cx: &mut Ctx) -> Vec<Record>; seeds initial rows",
            "intents.create/edit.handler": "fn(draft: RecordDraft, cx: &mut Ctx) -> Result<Record, UserError>; omit for the default text-trimming cleaner"
        },
        "example_spec": "[types.Task]\nid = \"Uuid\"\ntitle = \"Text(1..=80)\"\ndone = \"Bool\"\npriority = \"Priority\"\ndue = \"Date?\"",
        "theme": {
            "file": "built-in theme name (`light`, `geist-light`, `dark`, `geist-dark`, `shadcn-zinc`) or project-relative `.toml` path for both `app.theme` and `trel preview --theme-file <path>` (resolved inside the project directory); absolute paths, drive/scheme prefixes, backslashes, `.`/`..` components, non-`.toml` names and symlink escapes are rejected",
            "sections": {
                "color": "canvas, subtle, hover, ink, secondary, muted, hairline, strong, btn_bg, btn_ink, btn_hover, accent_dot required hex; accent_ink and video optional hex",
                "font": "display | body | mono CSS font stacks; optional size_xs..size_2xl pixels, weight_regular..weight_bold numbers and line_height_tight/normal/relaxed values",
                "radius": "sm | md | lg non-negative integer pixels; optional base (default 10) and xl (default 14)",
                "space": "xs | sm | md | lg | xl required non-negative integer pixels; optional xxs (default 2), 2xl (default 32) and 3xl (default 48) inherit built-in defaults",
                "shadow": "whisper | dialog | focus_halo required CSS shadows; toast | tooltip | float | drawer | drawer_left | sheet | knob optional",
                "motion": "duration_fast | duration_base ms integers; spring_stiffness | spring_damping numbers; ease CSS easing",
                "effect": "accent_halo | accent_soft | focus_ring | scrim | inverse_muted | spinner_track | spinner_inverse | ink_soft optional safe CSS values",
                "surface": "canvas | subtle | sunken | raised | overlay | hover | active | selected optional semantic hex colors",
                "text": "primary | secondary | tertiary | muted | inverse | accent | link optional semantic hex colors",
                "border": "default | focus optional hex; hairline/strong alias legacy color.hairline/color.strong",
                "status": "info/success/warning/danger nested tables with bg | fg | border | solid | on_solid hex colors",
                "accent": "default | soft | hover | ink optional hex colors",
                "chart": "1..5 optional hex colors",
                "sidebar": "bg | fg | primary | primary_fg | accent | accent_fg | border | ring optional hex colors",
                "elevation": "0..3 CSS shadow values",
                "syntax": "bg | line_number | keyword | string | comment | diff_add | diff_del optional hex colors",
                "chat": "user_bubble_bg | user_bubble_fg | assistant_surface | reasoning_bg | tool_card_bg | status_running | status_done | status_error optional hex colors",
                "token": "custom/derived tokens: `[token] name = \"reference\"`, `mix(a, b, pct)` or `alpha(a, pct)`; custom names emit --trel-token-<name>, built-in names override the built-in token; cycles/unknown references are diagnosed"
            },
            "mode": "standalone (no extends) requires every required light token; `extends = \"light\"` makes omitted light tokens inherit the built-in legacy Geist Light set; optional spacing steps and semantic tokens always default when omitted; built-in `shadcn-zinc` is the default UI baseline and provides the shadcn/ui Zinc light/dark theme",
            "dark": "[dark.color], [dark.font], [dark.radius], [dark.space], [dark.shadow], [dark.motion], [dark.effect], [dark.surface], [dark.text], [dark.border], [dark.status], [dark.accent], [dark.chart], [dark.sidebar], [dark.elevation], [dark.syntax], [dark.chat] and [dark.token] override the built-in Geist Dark token set; omitted dark tokens keep built-in dark values; [dark.css] and [dark.component.<key>] scope overrides to dark mode",
            "css": "[css] name = \"value\" declares safe custom properties emitted as --trel-<name> on :root (name: ASCII letter/_ then letters/digits/-/_); values reject resource-loading functions (url(), image-set(), -webkit-image-set(), cross-fade(), image(), src(), expression()), @import, remote/protocol-relative URLs (:// or //), javascript:/vbscript:/data: schemes, comments, markup, `;`, `{}` and backslashes",
            "component": "[component.<key>] property = \"value\" emits safe component CSS overrides using the same safe-value rules as [css]; keys: page, topbar, button, icon_button, input, checkbox, radio, switch, table, badge, tag, chip, card, banner, tooltip, dialog, drawer, sheet, toast, tabs, empty, scrollbar, statistic, chart, code_viewer, popover, menu, confirm, form; properties: background, color, border_color, border_radius, border_width, shadow, padding, gap, font, font_size, font_weight, letter_spacing; [dark.component.<key>] overrides apply in dark mode",
            "preview": "trel preview --theme light|dark|auto|shadcn-zinc|geist-light|geist-dark; light is default, dark sets body.trel--dark, auto emits both sets behind @media (prefers-color-scheme: dark) and color-scheme: light dark; built-in theme names select their token set (shadcn-zinc uses light mode, geist-dark uses dark mode)",
            "precedence": "trel preview --theme-file <path> > app.theme > built-in shadcn/ui Zinc default; dark tokens always come from the selected theme (custom [dark.*] overrides or built-in dark fallback)",
            "example": "extends = \"light\"\n[color]\ncanvas = \"#F7F1E3\"\n[dark.color]\ncanvas = \"#0B0B0C\"\n[css]\nbrand = \"#B45309\"\n[component.button]\nborder_radius = \"10px\"\n[dark.component.button]\nbackground = \"#B45309\""
        },
        "store": {
            "backends": "memory (default) | sqlite",
            "path": "optional project-relative `.sqlite3`, `.sqlite` or `.db` path for `store = \"sqlite\"` (default `.trel/store.sqlite3`); absolute paths, drive/scheme prefixes, backslashes, `.`/`..` components and escaping symlinks are rejected; `TREL_STORE_PATH` overrides the path at runtime (host-controlled, may be absolute)",
            "hooks": "generated sqlite apps emit `src/generated/store.rs` and implement `AppInit::store_config` plus `App::load_from_store` / `App::save_to_store`; runtime loads/seeds at session launch and saves ordered rows after every committed mutation (including undo/redo/checkpoint restore)",
            "tests": "`TestApp::new` stays in-memory; `TestApp::new_with_store` attaches an explicit store; generated sqlite projects also emit a restart round-trip test",
            "limits": "generator still supports one table screen plus at most one form dialog; only record rows are persisted (filters/sort/selection/dialog state are transient); each save replaces the whole collection in a transaction (no row-level diff or schema migration)"
        }
    });
    match topic {
        None => Ok(full),
        Some(topic) => {
            let key = topic.to_ascii_lowercase();
            let has_schema_prefix = SCHEMA_PREFIXES.iter().any(|prefix| key.starts_with(prefix));
            if has_schema_prefix {
                return resolve_schema_role(&key)
                    .map(|role| {
                        json!({
                            "topic": topic,
                            "role": role.as_str(),
                            "value": schema_value(role),
                        })
                    })
                    .ok_or_else(|| {
                        format!(
                            "unknown component role `{topic}`; use `trel catalog roles` for all 94 role names"
                        )
                    });
            }
            if key == "schemas" || key == "component_schemas" {
                let schemas: Vec<Value> =
                    Role::ALL.iter().map(|role| schema_value(*role)).collect();
                return Ok(json!({
                    "topic": topic,
                    "count": schemas.len(),
                    "schemas": schemas,
                }));
            }
            if let Some(value) = full.get(&key) {
                return Ok(json!({ "topic": topic, "value": value.clone() }));
            }
            for section in ["patterns", "value_types", "hooks", "components"] {
                if let Some(value) = full.get(section).and_then(|v| v.get(&key)) {
                    return Ok(json!({ "topic": topic, "value": value.clone() }));
                }
            }
            if let Some(role) = Role::parse(&key.replace('-', "_")) {
                return Ok(json!({
                    "topic": topic,
                    "role": role.as_str(),
                    "value": schema_value(role),
                }));
            }
            Err(format!(
                "unknown catalog topic `{topic}`; try one of: patterns, table, form, actions, host_events, roles, components, preview_roles, value_types, hooks, example_spec, theme, store, schemas, schema:<role>, <role>"
            ))
        }
    }
}

const DOCS: &[(&str, &str, &str, &str)] = &[
    (
        "workflow",
        "Agent workflow",
        "workflow gen check test run describe invoke act observe expect trace undo redo signal checkpoint restore",
        "1. Edit app.toml (facts) or src/rules.rs (logic). 2. `trel gen` rewrites src/generated and tests/generated_<screen>.rs. 3. `trel check` validates the spec, detects drift and runs cargo check. 4. `trel test` runs generated + hand-written tests. 5. `trel run --headless --detach --seed 7` starts a deterministic session. 6. Operate with `trel describe`, `trel tree`, `trel invoke`, `trel act`, `trel expect`, `trel trace`.",
    ),
    (
        "intents",
        "Prefer intents over semantic actions",
        "intent capability invoke risk confirm undoable prefer",
        "Layer 1 (default): `trel invoke <intent> '<json>'`. Inputs are validated against the JSON Schema from the capability manifest before the state machine runs. The session principal must hold the intent's required capability (default: the intent name) or the call fails with `forbidden`. Intents with `confirm = \"always\"` return `confirm/required` until the caller passes `trel invoke ... --confirm` (or RPC `confirmed: true`, or `TestApp::invoke_confirmed`); `confirm = \"when_tainted\"` only asks for confirmation when untrusted content is present. Layer 2 (fallback): `trel act <node> <action> [arg]` on a semantic node,e.g. buttons inside a ConfirmDialog. Snapshot tests (screenshots) are out of scope for the headless MVP.",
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
        "Every successful transition increments `rev` and records the semantic tree. `trel observe --since <rev>` returns `added`, `removed` and `changed` node ids since that revision (the most recent 256 revisions are retained; older revs fail with `validation/invalid`). `invoke`/`act` responses include `observation.delta` with tree changes merged with domain deltas such as `rows_added`, `rows_updated`, `rows_removed`; a signal chain merges every hop's handler delta (same-name arrays append in hop order, other values take the later hop, and application deltas can never overwrite the tree-owned `added`/`removed`/`changed` keys).",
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
        "Determinism, virtual clock, undo and redo",
        "determinism seed clock timer effect undo redo wait replay checkpoint signal host signal",
        "Ids come from a seeded RNG (`cx.new_uuid()`). Timer and host-signal effects run deterministically: timers fire only when `trel wait` (or `TestApp::wait`) advances the virtual clock; `wait()` is atomic: if a timer handler fails, a signal chain loops or the cascade exceeds 1000 steps, the clock, timer queue, app state, revisions, log and undo/redo stacks are restored to their pre-`wait` values and the original error is returned. `Effect::Signal { name, payload }` is relayed back as `HostEvent::Signal` within a bounded chain (at most 64 hops per command, otherwise `runtime/signal-loop` rolls the whole chain back). Hosts can also inject signals with `Session::signal` / `trel signal <name> '<json>'`, or batch up to 256 events atomically with `Session::signal_batch` / RPC `signal_batch` (one revision, tree diff, snapshot, hash and log entry; feedback cap 64 per batch; errors roll back the whole batch). Trel is a synchronous deterministic view/interaction runtime: async I/O and background tasks stay with the host and feed results in via signals/batches. `SessionConfig` tunes history limits (`default()` matches historical 256 snapshots / 10,000 log entries / 64 undo frames; `lightweight()` uses 8 / 256 / 16; `without_history`/`without_log`/`without_undo` disable them). Undoable intents snapshot the app; `trel undo` restores the snapshot, pending timers and taint, and records the discarded state on the redo stack; `trel redo` re-applies it until a new undoable operation clears redo. Apps can opt into `App::transitions_are_atomic()` so non-undoable transitions on non-store sessions skip full snapshots, `App::state_hash()` can provide an exact hash fast path, and state hashes are computed lazily when logging is disabled. Structured host events (`HostEvent::Drag`/`Window`/`TextComposition`) are ingested via `Session::act_drag`/`drag_drop`/`window_event`/`text_composition`/`host_event`, logged as `CommandRecord::HostEvent`, and are non-undoable (they preserve redo). `Session::export_checkpoint`/`restore_checkpoint`/`from_checkpoint` (and `save_checkpoint`/`from_checkpoint_file`, `trel checkpoint`/`restore`) capture the complete deterministic state: seed, RNG, rev/clock, app snapshot, timers, undo/redo, taint, log, capabilities, tree snapshots and active history config are restored atomically; the receiving session keeps its own principal/actor and trims history to its own config, and existing taint is merged (union, deduplicated) with checkpoint and restored frame taint. `App::view_shared()` can supply a cached/incremental shared tree instead of rebuilding `view()`, and `App::view_patch()` can return a `TreePatch` from the previous tree; generated apps use `ViewCache` by default (unchanged view state shares the tree `Arc`, hot-path changes emit targeted patches, and rejected/mismatched patches or `restore` safely fall back to the full `view()`). Replaying the same seed and operations, or continuing from a restored checkpoint, yields the same state hash, semantic tree and log as an uninterrupted session.",
    ),
    (
        "checkpoint",
        "Session checkpoints and restore",
        "checkpoint restore save load export import persistence snapshot deterministic replay host signal",
        "`Session::export_checkpoint()` returns a serializable `SessionCheckpoint` (version 1) with seed, RNG state, actor, principal, app snapshot, rev, virtual clock, bounded log, pending timers and timer/effect counters, undo/redo stacks, taint sources, capabilities, retained tree snapshots and (when non-default) the `SessionConfig` history limits. `export_checkpoint_compact()` omits older tree snapshots (future behavior is identical; only `observe --since` for old revs is unavailable); it still includes the bounded log and undo/redo stacks, so use chunked restore for large checkpoints. `Session::restore_checkpoint` is atomic and security-bound: it preserves the receiving session's actor/principal/config (ignoring the checkpoint's declared identity), validates checkpoint history against the checkpoint's own config and global ceilings, trims retained snapshots/log/undo/redo to the receiver's bounds, merges (union, deduplicated) existing taint with checkpoint taint and restored frame taint so restore or later undo/redo cannot clear taint, validates log/timer/snapshot/frame shapes and requires every undo/redo frame snapshot to be restorable by the app. `Session::from_checkpoint` / `from_checkpoint_file` use a safe default identity (`Actor::agent()` plus a capability-less `checkpoint` principal); use `from_checkpoint_with_principal` / `from_checkpoint_as` (and the `from_checkpoint_file_*` variants) for an explicit identity, or `from_checkpoint_with_principal_and_config` for a custom `SessionConfig`. RPC methods: `checkpoint { history?: bool }`, inline `restore { checkpoint }` for small checkpoints (1 MiB line limit), and token-protected chunked restore `restore_begin { total_bytes }` / `restore_chunk { upload_id, data }` / `restore_commit { upload_id }` / `restore_abort { upload_id }` (64 MiB total, 128 KiB per chunk, one active upload per session, idle expiry after 60s). CLI: `trel checkpoint [--out FILE] [--compact]`, `trel restore FILE` (automatic chunked upload, 64 MiB limit), `trel run --headless --detach --profile standard|light`. Invalid JSON/structure/snapshot/hash/tree/capabilities/config -> `checkpoint/invalid`; unsupported version -> `checkpoint/version`; file errors -> `checkpoint/io`; oversized file -> `checkpoint/too-large`.",
    ),
    (
        "signals",
        "Host signals and redo",
        "signal host_event effect signal redo undo history taint timer",
        "`Effect::Signal { name, payload }` lets a transition emit a named host signal; the runtime logs it (status `dispatched`), feeds it back as `HostEvent::Signal { name, payload }` in the same command chain (each hop gets its own rev, log entry and delta), and caps the chain at 64 hops per command (`MAX_SIGNAL_HOPS`, exceeding it fails with `runtime/signal-loop` and rolls back the chain). The returned `OpReport.delta` merges every handler's domain delta from the chain: same-name arrays append in hop order, other same-name values use the later hop, and tree-owned `added`/`removed`/`changed` keys are never overwritten. External hosts call `Session::signal(name, payload)` / RPC `signal { name, payload? }` / `trel signal <name> '<json>'`; names must be 1..=128 non-whitespace characters (`input/invalid` otherwise). For streaming events use `Session::signal_batch(events)` / RPC `signal_batch { events: [{ name, payload? }] }`: 1..=256 events apply in order with one revision/view/tree-diff/snapshot/hash commit and one `SignalBatch` log entry (`signal_batch:<N>`, result `{\"applied\": N}`); feedback signals share a 64-hop batch cap, failures roll back the whole batch atomically, batches are not undoable and keep redo, and merged domain deltas follow the same rules/reserved keys as signal chains. Signal, batch, timer and structured host-event transitions are not undoable. Structured drag (`Session::act_drag(phase, DragPayload)` / `Session::drag_drop` / RPC `drag` / `trel drag`), window (`Session::window_event(WindowEvent)` / RPC `window_event` / `trel window-event`) and IME composition (`Session::text_composition(TextCompositionEvent)` / RPC `text_composition` / `trel text-composition`) entries validate their payloads (source exists/enabled/declares `Action::Drag`, target exists, finite coordinates, existing enabled composition node, cursor bounds, valid window kind/geometry), dispatch `HostEvent` through `App::on_event`, and log one `CommandRecord::HostEvent` entry per transition. `Session::host_event` accepts any `HostEvent`: signals delegate to `Session::signal` (keeping the legacy log shape), `TimerFired` is rejected (timers are delivered by `wait()`), and the payload follows the same bounded feedback-signal chain semantics. `Session::redo` / `TestApp::redo` / RPC `redo` / `trel redo` re-applies the last undone operation (`redo/empty` when none) with its own log entry `CommandRecord::Redo`; a new undoable operation clears the redo stack.",
    ),
    (
        "events",
        "Structured drag, window and IME composition host events",
        "drag drop DragPayload DragPhase window window_event WindowEvent text composition TextCompositionEvent CompositionPhase host_event act_drag host events",
        "`HostEvent` keeps legacy `timer_fired`/`signal` JSON unchanged and adds `HostEvent::Drag` (`DragPhase` start|over|drop|cancel + `DragPayload` with source/target ids, parent ids, indices, source/target columns, x/y logical coordinates and the compatible string payload), `window` (`WindowEvent` kind/window_id/width/height/x/y/scale_factor/payload for focus, blur, resize, moved, close-request, scale-factor-changed, theme-changed, ...) and `text_composition` (`TextCompositionEvent` node/phase start|update|commit|cancel/text/cursor in Unicode scalar values). The closed `Action` enum stays `Copy` and unchanged; `Action::Drag` keeps its single string argument and `ComponentSchema::supports_structured_drag()` reports whether a role opts into structured drag (same roles declaring `Action::Drag`). Runtime entries: `Session::act_drag(phase, payload)`, `Session::drag_drop(payload)`, `Session::window_event(event)`, `Session::text_composition(event)` and generic `Session::host_event(event)`; RPC methods `drag { phase, payload }`, `window_event { kind, ... }`, `text_composition { node, phase, text?, cursor? }` and `host_event { event }`; CLI `trel drag <phase> <source> [payload] [--target ID] ...`, `trel window-event <kind> [...]`, `trel text-composition <node> <phase> [text] [--cursor N]`. Validation rejects empty/non-finite fields, unknown/disabled/undeclaring drag sources, missing targets or composition nodes and out-of-range cursors without touching rev/state/log; accepted events commit one non-undoable revision logged as `CommandRecord::HostEvent` (redo preserved) and deliver `HostEvent` to `App::on_event` with the usual signal feedback chain and deterministic rollback rules. `HostEvent::Signal` through `host_event` delegates to the existing `Signal` command/log shape; `TimerFired` is owned by `wait()` and rejected with `input/invalid`. The generated app treats unknown host events as a no-op, declares `App::transitions_are_atomic()`, and uses `trel_runtime::ViewCache` for default `view_shared()`/`view_patch()` incremental views (hot-path edits/rows/filters/form fields emit targeted patches or share an unchanged tree `Arc`; restore/checkpoint/rollback invalidates the cache and falls back to a full view once).",
    ),
    (
        "origin",
        "Provenance on semantic nodes",
        "origin trust chrome app_data user_content agent_output provenance source",
        "Every semantic node carries `origin { trust, source, author }`. Static labels and controls are `chrome`; record-backed values such as table cells are `app_data` with source `store:<collection>`. Use `user_content` / `agent_output` constructors in custom components for untrusted text; nodes with either trust taint the session for `confirm = \"when_tainted\"` policies.",
    ),
    (
        "permissions",
        "Principals, capabilities and taint",
        "permission principal capability forbidden invoke confirm when_tainted taint trust",
        "A `Session` runs with a `Principal` (`Session::launch`/`launch_as` default to admin; use `Session::launch_with_principal` or `Session::set_principal` for restricted callers; `SessionConfig` constructors do not change the identity defaults). Every intent requires `IntentSpec::required_capability()`: its optional `capability` override (also settable in `app.toml`/`IntentSpec::capability`) or the intent name itself. Missing grants fail with code `forbidden` before confirmation, with `capability`, `intent` and `principal` in details. Taint comes from `Session::mark_tainted`, untrusted input passed via `Session::invoke_with_trust` (`user_content`/`agent_output`), or semantic-tree nodes whose origin trust is `user_content`/`agent_output`; `confirm = \"when_tainted\"` rejects unconfirmed calls with `confirm/required` (details `confirm: \"when_tainted\"`, `tainted: true`, `taint_sources`) and passes once confirmed. Explicit taint is restored by undo and redo; checkpoints preserve actor, principal, taint and capabilities on export, but restore never adopts checkpoint identity: `restore_checkpoint` keeps the receiving session's principal/actor and merges existing taint with checkpoint and frame taint (union, deduplicated), while `from_checkpoint`/`from_checkpoint_file` default to a capability-less `checkpoint` principal with `Actor::agent()` (use `from_checkpoint_with_principal`/`from_checkpoint_as` for explicit identity). Signal batches run with the receiving session's principal/actor in `Ctx` and cannot grant capabilities. All session RPC methods (including `checkpoint`, `restore`, `restore_begin`, `restore_chunk`, `restore_commit`, `restore_abort`, `signal`, `signal_batch`, `drag`, `window_event`, `text_composition`, `host_event` and `redo`) require the per-session token.",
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
        "theme",
        "Theme tokens, dark mode and extension points",
        "theme tokens dark light auto custom css component variables theme-file prefers-color-scheme preview",
        "Themes are TOML files referenced by `app.theme` or `trel preview --theme-file <path>`; both accept only project-relative `.toml` paths inside the project directory (no absolute paths, drive/scheme prefixes, backslashes, `.`/`..` components or symlink escapes). `[color]`, `[font]`, `[radius]`, `[space]`, `[shadow]`, `[motion]` and `[effect]` define light tokens; a standalone theme requires every required token while `extends = \"light\"` allows partial overrides. Optional spacing steps (`space.xxs` = 2, `space.2xl` = 32, `space.3xl` = 48) and optional semantic tokens (`accent_ink`, `video`, extra shadows, all `[effect]` values) default to built-in values so older theme files keep working. `[dark.color]`, `[dark.font]`, `[dark.radius]`, `[dark.space]`, `[dark.shadow]`, `[dark.motion]` and `[dark.effect]` override the built-in dark token set for that theme; omitted dark tokens inherit Geist Dark, and `Theme::get_dark` reads them. `[css] name = \"value\"` adds safe custom properties emitted as `--trel-<name>` on `:root` (`[dark.css]` for dark mode). `[component.<key>] property = \"value\"` emits whitelisted component-level CSS overrides (keys such as button, icon_button, input, checkbox, switch, table, badge, card, banner, dialog, drawer, toast, tabs, ...; properties background/color/border_color/border_radius/border_width/shadow/padding/gap/font/font_size/font_weight/letter_spacing); `[dark.component.<key>]` applies under `body.trel--dark` and the auto media query. All custom values reject `;`, `{}`, markup, comments, `@import`, resource-loading functions (`url()`, `image-set()`, `-webkit-image-set()`, `cross-fade()`, `image()`, `src()`, `expression()`) and remote/protocol-relative URLs (`://`, `//`) or `javascript:`/`vbscript:`/`data:` schemes, and generated theme CSS is sanitized before embedding. Built-in stylesheet gaps, padding and margins use the `--space-*` tokens. `trel preview --theme light|dark|auto|shadcn-zinc|geist-light|geist-dark` selects explicit dark, default light, or auto: both token sets with `@media (prefers-color-scheme: dark)` and `<meta name=\"color-scheme\" content=\"light dark\">`. Run `trel catalog theme` for the structured schema and `trel explain TREL-SPEC-0013` for diagnostic details.",
    ),
    (
        "storage",
        "Persistent storage (memory and SQLite)",
        "store storage persistence sqlite memory database save load restart new_with_store TREL_STORE_PATH transaction",
        "`app.store` accepts `memory` (default) or `sqlite`. With `store = \"sqlite\"`, optional `app.store_path` is a project-relative `.sqlite3`, `.sqlite` or `.db` path inside the project (no absolute paths, drive/scheme prefixes, backslashes, `.`/`..` components or symlink escapes; default `.trel/store.sqlite3`); `TREL_STORE_PATH` overrides the path at runtime for hosts and CI. `trel gen` emits `src/generated/store.rs` plus `AppInit::store_config` and `App::load_from_store` / `App::save_to_store` hooks only for sqlite specs (memory specs generate no store hooks; both modes emit the default incremental-view cache/patch code). The runtime loads persisted rows at store-backed session launch (`serve_session` / `trel run`, `Session::launch_with_store`, `TestApp::new_with_store`), seeds a fresh store from `app.init`, and persists the ordered row collection in a transaction after every committed mutation, including undo, redo and checkpoint restore; a failed save rolls back the in-memory transition. Each row is a JSON object with a unique string `id`; order is preserved across restarts and ids are allocated collision-free (`fresh_id`). `TestApp::new` stays memory-only for deterministic tests. Limits: only record rows persist (filters/sort/selection/dialog/toast state is transient), writes replace the whole collection, and the generator still supports one table screen plus at most one form dialog.",
    ),
    (
        "components",
        "Component schemas, props and builders",
        "component components schema props flags actions state aria role builder validate strict catalog transient hovered pressed dragging drop_target",
        "Every Role has a ComponentSchema (Role::schema() / trel_core::props::schema): description mode with declared flags and constrained key=value props, value kind and meaning, supported NodeState fields, Action list and ARIA mapping. NodeState includes durable state (enabled/focused/selected/checked/expanded/required/read_only/busy/invalid) and opt-in transient pointer/drag mirrors (hovered/pressed/dragging/drop_target): renderers may keep hover/press purely local, while tests/hosts that set the fields get schema validation and JSON omits them when false. Action is a closed, Copy, single-string-argument enum (click, set-text, set-value, select, press, focus, scroll-into-view, key, drag, hover, resize, scroll, close, window-event, compose-text); structured drag payloads are additive via DragPayload/HostEvent::Drag/Session::act_drag and ComponentSchema::supports_structured_drag without changing Action. Query one role with `trel catalog schema:<role>` (or `trel catalog <role>` for roles that are not already catalog topics) and all 94 with `trel catalog schemas`. Validate nodes with `Node::validate_props` / `validate_tree_props`; typed builders live in `trel::components` (plus generic `Role::builder(id, label) -> ComponentBuilder`), and every builder implements Into<Node> with build()/try_build(). RenderOptions.strict_props (or render_document_checked) rejects invalid props with structured PropIssue diagnostics.",
    ),
    (
        "preview",
        "Visual HTML preview",
        "preview html visual design screenshot theme geist button input table dialog toast switch radio tag progress spinner skeleton avatar tabs banner card icon drawer tooltip scrollbar empty",
        "`trel preview [--out FILE] [--open] [--theme light|dark|auto] [--theme-file FILE] [--rtl] [--lang xx] [--submit-on-enter]` snapshots the running session's semantic tree and renders it as a self-contained HTML page (no remote font links by default) styled with the project's `app.theme` tokens, `--theme-file` override (both must be project-relative `.toml` paths inside the project directory), or the built-in shadcn/ui Zinc tokens (legacy Geist Light remains available as `--theme geist-light`). `--theme dark` activates the theme's dark token set (custom `[dark.*]` overrides or built-in dark fallback) on `body.trel--dark`; `--theme auto` emits both sets with a `prefers-color-scheme: dark` media query (trel-theme + trel-render-html). Components: buttons, icon buttons, inputs (with password/clear/counter/mono/prefix/suffix options), textarea, selects, checkboxes, radios, switches, tags, chips, avatars (image/status), progress (linear/circular), spinners, skeletons, scrollbars (real scroll container), tabs + tab panels, banners, tooltips (rich), cards, empty state, table (sortable headers, sticky/virtual/dense/striped, column width/pin/hide, tree rows, row expand, page slicing), dialog, confirm dialog, drawer, bottom sheet, toast stack, slider, number input, search with result list, multi-select, segmented button, date/time picker, calendar, popup/context menu, command palette, popover/hover card, pagination, breadcrumb, expansion tile, tree view, stepper, form/form field, upload, color picker, rating, tag/masked/OTP inputs, timeline, carousel, statistic, chart, heatmap, code viewer, rich text, loading overlay, refresh indicator, app bar, navigation bar/rail/drawer, scaffold, map/webview/video/canvas placeholders, layout primitives and media components. `trel preview --serve [--port 4173] [--open]` starts a loopback HTTP server on Unix and Windows with an interactive page: clicking buttons, icon buttons, rows, checkboxes, sortable headers, filter/enum comboboxes, inline-editing cells, typing in dialog fields and dismissing the toast all send semantic actions to the running session (POST /action -> act -> fresh semantic tree -> HTML morph) using a per-process token, same-origin checks and a request size limit, so the browser is a real client of the same state machine. `--submit-on-enter` opts into Enter-to-submit in interactive previews: single-line editable inputs submit their preferred press/click action while keeping focus, and textareas submit on plain Enter or Cmd/Ctrl+Enter while Shift+Enter inserts a newline (IME composition is respected). `cargo run -p trel-render-html --example gallery -- <out.html>` renders the full component gallery; add `--drawer <out.html>` for a Tasks screen with the drawer open. The experimental native GPUI renderer lives in the separate `trel-render-gpui` crate (see docs/NATIVE_RENDERER_GUIDE.md).",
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

#[cfg(test)]
mod tests {
    use super::{catalog, docs_query, explain_json};
    use serde_json::json;
    use trel_core::Action;

    #[test]
    fn runtime_and_protocol_error_codes_have_explain_entries() {
        let required = [
            "runtime/signal-loop",
            "runtime/timer-loop",
            "protocol/bad-request",
            "protocol/unknown-method",
            "protocol/unauthorized",
            "protocol/request-too-large",
            "protocol/upload-not-found",
            "protocol/invalid-response",
            "protocol/error",
            "checkpoint/invalid",
            "checkpoint/version",
            "checkpoint/io",
            "checkpoint/too-large",
            "undo/empty",
            "redo/empty",
            "forbidden",
            "input/invalid",
            "input/missing-arg",
            "intent/unknown",
            "node/unknown",
            "node/action-not-allowed",
            "node/disabled",
            "validation/field",
            "validation/invalid",
            "confirm/required",
            "not-found",
            "expect/failed",
            "expect/query",
        ];
        for code in required {
            let rule = explain_json(code).unwrap_or_else(|| {
                panic!("missing explain rule for runtime/protocol code `{code}`")
            });
            assert_eq!(rule["code"], code);
            for field in ["title", "cause", "fix", "example", "docs"] {
                assert!(
                    rule[field]
                        .as_str()
                        .is_some_and(|text| !text.trim().is_empty()),
                    "explain rule `{code}` has empty `{field}`"
                );
            }
            assert_eq!(rule["docs"], format!("trel://diagnostics/{code}"));
        }
        assert!(explain_json("no-such-runtime-code").is_none());
    }

    #[test]
    fn checkpoint_explain_rule_describes_taint_merge_semantics() {
        let rule = explain_json("checkpoint/invalid").unwrap();
        let cause = rule["cause"].as_str().unwrap();
        assert!(cause.contains("actor/principal are never adopted"));
        assert!(cause.contains("taint are merged (union, deduplicated)"));
        assert!(cause.contains("restore and subsequent undo/redo can never clear existing taint"));
    }

    #[test]
    fn catalog_exposes_theme_schema_and_topics() {
        let full = catalog(None).unwrap();
        assert!(full.get("theme").is_some());
        let theme = catalog(Some("theme")).unwrap();
        assert_eq!(theme["topic"], "theme");
        let value = &theme["value"];
        assert_eq!(value["precedence"], "trel preview --theme-file <path> > app.theme > built-in shadcn/ui Zinc default; dark tokens always come from the selected theme (custom [dark.*] overrides or built-in dark fallback)");
        assert!(value["file"]
            .as_str()
            .unwrap()
            .contains("both `app.theme` and `trel preview --theme-file"));
        assert!(value["file"].as_str().unwrap().contains("absolute paths"));
        assert!(value["sections"]["space"].as_str().unwrap().contains("2xl"));
        assert!(value["sections"]["effect"]
            .as_str()
            .unwrap()
            .contains("scrim"));
        assert!(value["dark"].as_str().unwrap().contains("[dark.color]"));
        assert!(value["css"].as_str().unwrap().contains("--trel-"));
        assert!(value["css"].as_str().unwrap().contains("image-set()"));
        assert!(value["component"]
            .as_str()
            .unwrap()
            .contains("[dark.component.<key>]"));
        assert!(value["preview"].as_str().unwrap().contains("auto"));
        let store = catalog(Some("store")).unwrap();
        assert!(store["value"]["backends"]
            .as_str()
            .unwrap()
            .contains("sqlite"));
        assert!(store["value"]["path"]
            .as_str()
            .unwrap()
            .contains("TREL_STORE_PATH"));
        let host = catalog(Some("host_events")).unwrap();
        assert!(host["value"]["drag"]
            .as_str()
            .unwrap()
            .contains("DragPayload"));
        assert!(host["value"]["generic"]
            .as_str()
            .unwrap()
            .contains("CommandRecord::HostEvent"));
        let unknown = catalog(Some("not-a-topic")).unwrap_err();
        assert!(unknown.contains("theme"));
        assert!(unknown.contains("store"));
    }

    #[test]
    fn docs_query_finds_theme_schema() {
        let result = docs_query("dark.component");
        let results = result["results"].as_array().unwrap();
        assert!(!results.is_empty());
        assert!(results.iter().any(|item| {
            item["anchor"] == "trel://docs/theme"
                && item["snippet"]
                    .as_str()
                    .unwrap()
                    .contains("[dark.component.<key>]")
        }));
    }

    #[test]
    fn catalog_queries_component_schemas_by_role() {
        let button = catalog(Some("button")).unwrap();
        assert_eq!(button["role"], "button");
        assert_eq!(button["value"]["role"], "button");
        assert_eq!(button["value"]["aria_role"], "button");
        assert_eq!(button["value"]["mode"], "mixed");
        assert_eq!(
            button["value"]["actions"],
            json!(["click", "focus", "key", "hover"])
        );
        assert!(button["value"]["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|flag| flag["name"] == "small"));
        assert_eq!(
            button["value"]["description"]["props"],
            button["value"]["props"]
        );

        let grid = catalog(Some("schema:grid")).unwrap();
        assert_eq!(grid["role"], "grid");
        assert_eq!(grid["value"]["props"][0]["key"], "cols");
        assert_eq!(grid["value"]["props"][0]["constraint"]["int"]["max"], 12);
        let hyphenated = catalog(Some("component:icon-button")).unwrap();
        assert_eq!(hyphenated["role"], "icon_button");
        assert_eq!(catalog(Some("components:table")).unwrap()["role"], "table");

        let all = catalog(Some("schemas")).unwrap();
        assert_eq!(all["count"], 94);
        let schemas = all["schemas"].as_array().unwrap();
        assert_eq!(schemas.len(), 94);
        assert!(schemas.iter().any(|schema| schema["role"] == "window"));

        assert!(catalog(Some("schema:not_a_role")).is_err());
        assert!(catalog(Some("definitely-not-a-topic")).is_err());
    }

    #[test]
    fn catalog_topics_remain_backward_compatible() {
        let table_pattern = catalog(Some("table")).unwrap();
        assert!(table_pattern["value"]["builtin_capabilities"].is_array());
        let table_schema = catalog(Some("schema:table")).unwrap();
        assert_eq!(table_schema["value"]["role"], "table");
        assert_eq!(table_schema["value"]["aria_role"], "grid");

        let components = catalog(Some("components")).unwrap();
        assert!(components["value"]["preview_roles"].is_object());
        let roles = catalog(Some("roles")).unwrap();
        assert_eq!(roles["value"].as_array().unwrap().len(), 94);
    }

    #[test]
    fn embedded_docs_describe_structured_host_events() {
        let result = docs_query("host_event");
        let results = result["results"].as_array().unwrap();
        let snippet = results
            .iter()
            .find(|entry| entry["anchor"] == "trel://docs/events")
            .and_then(|entry| entry["snippet"].as_str())
            .expect("events docs entry");
        for needle in [
            "DragPayload",
            "WindowEvent",
            "TextCompositionEvent",
            "Session::act_drag",
            "HostEvent::Drag",
            "CommandRecord::HostEvent",
        ] {
            assert!(snippet.contains(needle), "events docs missing `{needle}`");
        }
    }

    #[test]
    fn embedded_docs_cover_component_schemas_and_strict_rendering() {
        let result = docs_query("schema");
        let results = result["results"].as_array().unwrap();
        assert!(results
            .iter()
            .any(|entry| entry["anchor"] == "trel://docs/components"));
    }

    #[test]
    fn catalog_actions_cover_closed_action_enum() {
        let full = catalog(Some("actions")).unwrap();
        let actions = full["value"].as_array().unwrap();
        assert_eq!(actions.len(), Action::ALL.len());
        for action in Action::ALL {
            let entry = actions
                .iter()
                .find(|entry| entry["name"] == action.as_str())
                .unwrap_or_else(|| panic!("catalog is missing action `{action}`"));
            assert_eq!(
                entry["arg"],
                action.needs_arg(),
                "arg mismatch for {action}"
            );
            assert!(
                entry["used_on"].is_array(),
                "used_on must be an array for {action}"
            );
        }
    }

    #[test]
    fn embedded_docs_describe_transient_states_and_action_extensions() {
        let result = docs_query("transient");
        let results = result["results"].as_array().unwrap();
        let snippet = results
            .iter()
            .find(|entry| entry["anchor"] == "trel://docs/components")
            .and_then(|entry| entry["snippet"].as_str())
            .expect("components docs entry");
        for needle in [
            "hovered",
            "pressed",
            "dragging",
            "drop_target",
            "window-event",
            "compose-text",
            "single-string-argument",
            "structured drag payloads",
            "HostEvent::Drag",
            "supports_structured_drag",
        ] {
            assert!(
                snippet.contains(needle),
                "components docs should mention `{needle}`"
            );
        }
    }
}
