use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct RowsApp {
    rows: Vec<String>,
    tainted: bool,
}

impl AppInit for RowsApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self {
            rows: vec!["alpha".into(), "beta".into()],
            tainted: false,
        }
    }
}

impl RowsApp {
    fn snapshot_json(&self) -> Value {
        serde_json::to_value(self).unwrap()
    }
}

impl App for RowsApp {
    fn name(&self) -> &'static str {
        "Rows"
    }

    fn view(&self) -> SemanticTree {
        let rows: Vec<Node> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, title)| {
                Node::new(format!("row/{i}"), Role::Row, title.clone()).children(vec![
                    Node::new(format!("row/{i}/title"), Role::Cell, title.clone())
                        .value(title.clone())
                        .origin(if self.tainted {
                            Origin::user_content("input")
                        } else {
                            Origin::app_data("rows")
                        }),
                    Node::new(format!("row/{i}/done"), Role::Checkbox, "Done").checked(i % 2 == 0),
                ])
            })
            .collect();
        SemanticTree::new(Node::new("app", Role::Window, "Rows").children(vec![
            Node::new("table", Role::Table, "Rows").children(rows),
            Node::new(
                "status",
                Role::Text,
                if self.tainted { "tainted" } else { "clean" },
            )
            .origin(if self.tainted {
                Origin::user_content("input")
            } else {
                Origin::app_data("rows")
            }),
        ]))
    }

    fn describe(&self) -> Value {
        json!({ "screen": "Rows", "state": { "rows": self.rows.len(), "tainted": self.tainted } })
    }

    fn state(&self) -> Value {
        self.snapshot_json()
    }

    fn snapshot(&self) -> Value {
        self.snapshot_json()
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|e| UserError::internal(format!("restore failed: {e}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        let row_args = json!({
            "type": "object",
            "properties": { "index": { "type": "integer", "minimum": 0 }, "title": { "type": "string" } },
            "additionalProperties": false
        });
        vec![
            IntentSpec::new("rename", "Rename", "Rename a row.")
                .schema(row_args.clone())
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("add_row", "Add row", "Append a row.")
                .schema(json!({
                    "type": "object",
                    "properties": { "title": { "type": "string" } },
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("remove_row", "Remove row", "Remove a row.")
                .schema(json!({
                    "type": "object",
                    "properties": { "index": { "type": "integer", "minimum": 0 } },
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("taint", "Taint", "Mark content untrusted.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .risk(Risk::Write)
                .undoable(true),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "rename" => {
                let index = input["index"].as_u64().unwrap_or(0) as usize;
                let title = input["title"].as_str().unwrap_or_default().to_string();
                let Some(row) = self.rows.get_mut(index) else {
                    return Err(UserError::not_found(format!("row {index}")));
                };
                *row = title;
                Ok(TransitionOutcome::ok(json!({ "rows": self.rows.len() })).undoable(true))
            }
            "add_row" => {
                self.rows
                    .push(input["title"].as_str().unwrap_or("new").to_string());
                Ok(TransitionOutcome::ok(json!({ "rows": self.rows.len() })).undoable(true))
            }
            "remove_row" => {
                let index = input["index"].as_u64().unwrap_or(0) as usize;
                if index >= self.rows.len() {
                    return Err(UserError::not_found(format!("row {index}")));
                }
                self.rows.remove(index);
                Ok(TransitionOutcome::ok(json!({ "rows": self.rows.len() })).undoable(true))
            }
            "taint" => {
                self.tainted = true;
                Ok(TransitionOutcome::ok(json!({ "tainted": true })).undoable(true))
            }
            other => Err(UserError::unknown_intent(other)),
        }
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::action_not_allowed(node, action, &[]))
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if let HostEvent::Signal { name, payload } = event {
            if name == "append" {
                self.rows
                    .push(payload["title"].as_str().unwrap_or("signal").to_string());
                return Ok(TransitionOutcome::unit());
            }
        }
        Ok(TransitionOutcome::unit())
    }
}

fn rows_session(config: SessionConfig) -> Session<RowsApp> {
    Session::launch_with_principal_and_config(
        7,
        Actor::test(),
        Principal::admin(),
        config,
        RowsApp::init,
    )
}

fn assert_patch_roundtrip<A: App>(s: &Session<A>, rev: u64) {
    let base = s.tree_at(rev).expect("retained tree snapshot").clone();
    let current = s.tree().clone();
    let patch = s.tree_patch_since(rev).unwrap();
    assert_eq!(patch, base.diff_patch(&current));
    assert_eq!(
        base.apply_patch_to(&patch).unwrap(),
        current,
        "patch from rev {rev} must rebuild the current tree"
    );
}

#[test]
fn session_patch_apis_track_every_committed_transition_and_undo_redo() {
    let mut s = rows_session(SessionConfig::default());
    assert_eq!(s.rev(), 0);
    assert!(s.last_patch().unwrap().is_empty());
    assert!(s.tree_patch_since(0).unwrap().is_empty());
    assert_eq!(
        s.tree_patch_since(1).unwrap_err().code,
        "validation/invalid"
    );

    leave_transitions_and_check(&mut s);
}

fn leave_transitions_and_check(s: &mut Session<RowsApp>) {
    // Normal intent updates (field/state).
    s.invoke("rename", json!({ "index": 1, "title": "beta renamed" }))
        .unwrap();
    assert_patch_roundtrip(s, 0);
    assert_patch_roundtrip(s, 1);
    let last = s.last_patch().unwrap();
    assert!(last.ops.iter().all(|op| matches!(
        op,
        NodePatch::UpdateFields { .. } | NodePatch::UpdateState { .. }
    )));

    // Structural changes: insert and remove rows.
    s.invoke("add_row", json!({ "title": "gamma" })).unwrap();
    assert_patch_roundtrip(s, 1);
    assert_patch_roundtrip(s, 2);
    let structural = s.last_patch().unwrap();
    assert!(structural
        .ops
        .iter()
        .any(|op| matches!(op, NodePatch::Insert { .. })));
    s.invoke("remove_row", json!({ "index": 0 })).unwrap();
    assert_patch_roundtrip(s, 2);
    let last = s.last_patch().unwrap();
    assert!(last
        .ops
        .iter()
        .any(|op| matches!(op, NodePatch::Remove { .. })));

    // Host signals and batches.
    s.signal("append", json!({ "title": "from signal" }))
        .unwrap();
    assert_patch_roundtrip(s, 3);
    s.signal_batch(vec![
        SignalEvent::new("append", json!({ "title": "batch one" })),
        SignalEvent::new("append", json!({ "title": "batch two" })),
    ])
    .unwrap();
    let batch_rev = s.rev();
    assert_patch_roundtrip(s, batch_rev - 1);
    assert_patch_roundtrip(s, 0);

    // Taint through the same tree path still marks the session.
    s.invoke("taint", json!({})).unwrap();
    assert!(s.is_tainted());
    assert_patch_roundtrip(s, batch_rev);
    let status = s.tree().find("status").unwrap();
    assert_eq!(status.origin.trust, Trust::UserContent);

    // Undo/redo: patches connect consecutive revisions as usual.
    let before_undo = s.rev();
    s.undo().unwrap();
    let undone_rev = s.rev();
    assert_eq!(undone_rev, before_undo + 1);
    assert_patch_roundtrip(s, before_undo);
    assert!(!s.is_tainted());
    s.redo().unwrap();
    assert_patch_roundtrip(s, undone_rev);
    assert!(s.is_tainted());

    // Observe/state hash semantics are unchanged.
    let observed = s.observe(Some(batch_rev)).unwrap();
    let expected = trel_runtime::diff::tree_diff(s.tree_at(batch_rev).unwrap(), s.tree());
    assert_eq!(observed["added"], expected["added"]);
    assert_eq!(observed["removed"], expected["removed"]);
    assert_eq!(observed["changed"], expected["changed"]);

    // Checkpoint round-trip keeps patch queries working.
    let checkpoint = s.export_checkpoint();
    let mut restored = Session::from_checkpoint_with_principal(
        checkpoint,
        Actor::test(),
        Principal::admin(),
        RowsApp::init,
    )
    .unwrap();
    assert_eq!(restored.tree_json(), s.tree_json());
    assert_eq!(restored.state_hash(), s.state_hash());
    let last_rev = restored.rev();
    assert_patch_roundtrip(&restored, last_rev - 1);
    restored
        .invoke("rename", json!({ "index": 0, "title": "after restore" }))
        .unwrap();
    assert_patch_roundtrip(&restored, last_rev);
}

#[test]
fn patch_queries_respect_snapshot_history_limits() {
    let mut s = rows_session(SessionConfig::new().without_history());
    assert!(s.last_patch().unwrap().is_empty());
    s.invoke("add_row", json!({ "title": "x" })).unwrap();
    let rev = s.rev();
    assert!(s.tree_patch_since(rev).unwrap().is_empty());
    assert_eq!(
        s.last_patch().unwrap_err().code,
        "validation/invalid",
        "with history disabled the previous revision snapshot is not retained"
    );
    assert_eq!(
        s.tree_patch_since(0).unwrap_err().code,
        "validation/invalid"
    );
    // observe(None) and last_patch semantics remain independent.
    assert_eq!(s.observe(None).unwrap()["rev"], rev);
    assert_eq!(s.observe(Some(rev)).unwrap()["changed"], json!([]));
    assert_eq!(
        s.tree_patch_since(rev + 1).unwrap_err().code,
        "validation/invalid"
    );

    // Small retained history: recent revisions patch, evicted ones do not.
    let mut bounded = rows_session(SessionConfig::new().snapshot_history(3));
    for i in 0..6 {
        bounded
            .invoke("rename", json!({ "index": 0, "title": format!("v{i}") }))
            .unwrap();
    }
    assert_eq!(bounded.rev(), 6);
    assert_eq!(
        bounded.tree_patch_since(3).unwrap_err().code,
        "validation/invalid"
    );
    assert_patch_roundtrip(&bounded, 4);
    assert_patch_roundtrip(&bounded, 5);
    let last = bounded.last_patch().unwrap();
    assert_eq!(last, bounded.tree_patch_since(5).unwrap());
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct IncrementalApp {
    rows: Vec<String>,
    done: Vec<bool>,
    tainted: bool,
    dirty_row: Option<usize>,
    #[serde(skip)]
    view_calls: Rc<Cell<u64>>,
}

impl IncrementalApp {
    fn new(rows: usize) -> Self {
        Self {
            rows: (0..rows).map(|i| format!("Row {i}")).collect(),
            done: (0..rows).map(|i| i % 3 == 0).collect(),
            tainted: false,
            dirty_row: None,
            view_calls: Rc::new(Cell::new(0)),
        }
    }

    fn build_tree(&self) -> SemanticTree {
        self.view_calls.set(self.view_calls.get() + 1);
        let rows: Vec<Node> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, title)| {
                Node::new(format!("row/{i}"), Role::Row, title.clone())
                    .selected(self.done[i])
                    .children(vec![
                        Node::new(format!("row/{i}/title"), Role::Cell, title.clone())
                            .value(title.clone())
                            .origin(Origin::app_data("rows")),
                        Node::new(format!("row/{i}/done"), Role::Checkbox, "Done")
                            .checked(self.done[i]),
                    ])
            })
            .collect();
        SemanticTree::new(Node::new("app", Role::Window, "Incremental").children(vec![
            Node::new("table", Role::Table, "Rows").children(rows),
            Node::new(
                "status",
                Role::Text,
                if self.tainted { "tainted" } else { "clean" },
            )
            .origin(if self.tainted {
                Origin::user_content("input")
            } else {
                Origin::app_data("rows")
            }),
        ]))
    }

    fn view_patch_impl(&self, previous: &SemanticTree) -> Option<TreePatch> {
        let mut ops = Vec::new();
        if let Some(index) = self.dirty_row {
            let table = previous.root.children.first()?;
            let row = table.children.get(index)?;
            let title = self.rows.get(index)?;
            let done = *self.done.get(index)?;
            let row_loc = NodeLocation::new(vec![0, index], row.id.clone());
            let mut fields = NodeFields::from_node(row);
            fields.label = title.clone();
            ops.push(NodePatch::UpdateFields {
                target: row_loc.clone(),
                fields,
            });
            let mut state = row.state.clone();
            state.selected = done;
            ops.push(NodePatch::UpdateState {
                target: row_loc,
                state,
            });
            let title_cell = row.children.first()?;
            let done_cell = row.children.get(1)?;
            let mut title_fields = NodeFields::from_node(title_cell);
            title_fields.label = title.clone();
            title_fields.value = Some(title.clone());
            ops.push(NodePatch::UpdateFields {
                target: NodeLocation::new(vec![0, index, 0], title_cell.id.clone()),
                fields: title_fields,
            });
            let mut done_state = done_cell.state.clone();
            done_state.checked = Some(done);
            ops.push(NodePatch::UpdateState {
                target: NodeLocation::new(vec![0, index, 1], done_cell.id.clone()),
                state: done_state,
            });
        }
        if let Some(status) = previous.root.children.get(1) {
            let wanted_trust = if self.tainted {
                Trust::UserContent
            } else {
                Trust::AppData
            };
            if status.origin.trust != wanted_trust {
                let mut fields = NodeFields::from_node(status);
                fields.label = if self.tainted { "tainted" } else { "clean" }.into();
                fields.origin = if self.tainted {
                    Origin::user_content("input")
                } else {
                    Origin::app_data("rows")
                };
                ops.push(NodePatch::UpdateFields {
                    target: NodeLocation::new(vec![1], status.id.clone()),
                    fields,
                });
            }
        }
        if ops.is_empty() {
            // No targeted incremental edit is queued: let the runtime fall back to the full
            // view instead of claiming an empty patch would reproduce the current state.
            None
        } else {
            Some(TreePatch {
                root: previous.root.id.clone(),
                ops,
            })
        }
    }
}

impl AppInit for IncrementalApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self::new(0)
    }
}

impl App for IncrementalApp {
    fn name(&self) -> &'static str {
        "Incremental"
    }

    fn view(&self) -> SemanticTree {
        self.build_tree()
    }

    fn view_patch(&self, previous: &SemanticTree) -> Option<TreePatch> {
        self.view_patch_impl(previous)
    }

    fn describe(&self) -> Value {
        json!({ "screen": "Incremental", "state": { "rows": self.rows.len() } })
    }

    fn state(&self) -> Value {
        json!({ "rows": self.rows, "done": self.done, "tainted": self.tainted })
    }

    fn snapshot(&self) -> Value {
        json!({
            "rows": self.rows,
            "done": self.done,
            "tainted": self.tainted,
            "dirty_row": self.dirty_row,
        })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        let calls = Rc::clone(&self.view_calls);
        let parsed: Self = serde_json::from_value(snapshot)
            .map_err(|e| UserError::internal(format!("restore failed: {e}")))?;
        *self = parsed;
        self.dirty_row = None;
        self.view_calls = calls;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![
            IntentSpec::new("rename", "Rename", "Rename a row.")
                .schema(json!({
                    "type": "object",
                    "properties": { "index": { "type": "integer", "minimum": 0 }, "title": { "type": "string" } },
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("toggle", "Toggle", "Toggle a row.")
                .schema(json!({
                    "type": "object",
                    "properties": { "index": { "type": "integer", "minimum": 0 } },
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("taint", "Taint", "Mark content untrusted.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .risk(Risk::Write)
                .undoable(true),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "rename" => {
                let index = input["index"].as_u64().unwrap_or(0) as usize;
                let title = input["title"].as_str().unwrap_or_default().to_string();
                let Some(row) = self.rows.get_mut(index) else {
                    return Err(UserError::not_found(format!("row {index}")));
                };
                *row = title;
                self.dirty_row = Some(index);
                Ok(TransitionOutcome::ok(json!({ "renamed": index })).undoable(true))
            }
            "toggle" => {
                let index = input["index"].as_u64().unwrap_or(0) as usize;
                let Some(done) = self.done.get_mut(index) else {
                    return Err(UserError::not_found(format!("row {index}")));
                };
                *done = !*done;
                self.dirty_row = Some(index);
                Ok(TransitionOutcome::ok(json!({ "toggled": index })).undoable(true))
            }
            "taint" => {
                self.tainted = true;
                self.dirty_row = None;
                Ok(TransitionOutcome::ok(json!({ "tainted": true })).undoable(true))
            }
            other => Err(UserError::unknown_intent(other)),
        }
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::action_not_allowed(node, action, &[]))
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }
}

#[test]
fn view_patch_drives_incremental_views_without_calling_full_view() {
    let mut s = Session::launch_with_principal(7, Actor::test(), Principal::admin(), |_| {
        IncrementalApp::new(50)
    });
    let calls = Rc::clone(&s.app().view_calls);
    assert_eq!(calls.get(), 1, "launch builds the initial tree once");
    let initial = s.tree().clone();

    s.invoke("rename", json!({ "index": 42, "title": "Updated row 42" }))
        .unwrap();
    assert_eq!(
        calls.get(),
        1,
        "view_patch must avoid rebuilding the full view"
    );
    assert_eq!(
        s.tree().find("row/42/title").unwrap().value.as_deref(),
        Some("Updated row 42")
    );
    let patch = s.last_patch().unwrap();
    assert!(patch.ops.len() <= 4);
    assert_eq!(
        initial.apply_patch_to(&patch).unwrap(),
        s.tree().clone(),
        "runtime patch matches the committed tree"
    );

    s.invoke("toggle", json!({ "index": 42 })).unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(
        s.tree().find("row/42/done").unwrap().state.checked,
        Some(false)
    );

    // Taint behavior is unchanged when the view is supplied incrementally.
    s.invoke("taint", json!({})).unwrap();
    assert_eq!(calls.get(), 1);
    assert!(s.is_tainted());
    assert_eq!(
        s.tree().find("status").unwrap().origin.trust,
        Trust::UserContent
    );

    // Undo/redo of the taint flag is also expressible as a small status patch; editing
    // undo that cannot be described by the queued patch falls back to the full view.
    s.undo().unwrap();
    assert_eq!(calls.get(), 1);
    assert!(!s.is_tainted());
    let undo_rev = s.rev();
    s.redo().unwrap();
    assert_eq!(calls.get(), 1);
    assert!(s.is_tainted());
    assert_eq!(
        s.tree().find("row/42/title").unwrap().label,
        "Updated row 42"
    );
    assert_eq!(
        s.tree_at_arc(undo_rev).map(|t| t.root.id.clone()),
        Some("app".to_string())
    );

    s.undo().unwrap();
    assert_eq!(calls.get(), 1);
    assert!(!s.is_tainted());
    s.undo().unwrap();
    assert_eq!(
        calls.get(),
        2,
        "unpatchable undo falls back to the full view"
    );
    assert_eq!(
        s.tree().find("row/42/done").unwrap().state.checked,
        Some(true)
    );
    s.redo().unwrap();
    assert_eq!(calls.get(), 3);
    assert_eq!(
        s.tree().find("row/42/done").unwrap().state.checked,
        Some(false)
    );
    s.redo().unwrap();
    assert_eq!(calls.get(), 3);
    assert!(s.is_tainted());
    assert_eq!(
        s.tree().find("row/42/done").unwrap().state.checked,
        Some(false)
    );

    // Checkpoint round-trip keeps the same tree and deterministic hash.
    let checkpoint = s.export_checkpoint();
    let restored = Session::from_checkpoint_with_principal(
        checkpoint.clone(),
        Actor::test(),
        Principal::admin(),
        |_| IncrementalApp::new(50),
    )
    .unwrap();
    assert_eq!(restored.state_hash(), s.state_hash());
    assert_eq!(restored.tree_json(), s.tree_json());
    assert_eq!(
        serde_json::to_value(&checkpoint).unwrap(),
        serde_json::to_value(restored.export_checkpoint()).unwrap(),
        "checkpoint shape is unchanged by the incremental view hook"
    );

    // The full view still matches exactly what the runtime committed.
    let full = s.app().build_tree();
    assert_eq!(&full, s.tree());
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CachedPatchApp {
    count: i64,
    broken: bool,
    #[serde(skip)]
    cache: ViewCache<(i64, bool)>,
    #[serde(skip)]
    view_calls: Rc<Cell<u64>>,
}

impl CachedPatchApp {
    fn new(count: i64) -> Self {
        Self {
            count,
            broken: false,
            cache: ViewCache::new(),
            view_calls: Rc::new(Cell::new(0)),
        }
    }

    fn view_state(&self) -> (i64, bool) {
        (self.count, self.broken)
    }

    fn build_full(&self) -> SemanticTree {
        self.view_calls.set(self.view_calls.get() + 1);
        SemanticTree::new(Node::new("app", Role::Window, "Cached").children(vec![
            Node::new("count", Role::Text, "Count").value(self.count.to_string()),
            Node::new("state", Role::Text, "State").value(if self.broken {
                "broken"
            } else {
                "ok"
            }),
        ]))
    }
}

impl AppInit for CachedPatchApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self::new(0)
    }
}

impl App for CachedPatchApp {
    fn name(&self) -> &'static str {
        "CachedPatch"
    }

    fn view(&self) -> SemanticTree {
        self.build_full()
    }

    fn view_shared(&self) -> Option<Arc<SemanticTree>> {
        Some(
            self.cache
                .shared_or_build(self.view_state(), || self.build_full()),
        )
    }

    fn view_patch(&self, previous: &SemanticTree) -> Option<TreePatch> {
        let state = self.view_state();
        self.cache.patch_state(previous, &state, |_old| {
            if self.broken {
                return Some(TreePatch {
                    root: previous.root.id.clone(),
                    ops: vec![NodePatch::UpdateState {
                        target: NodeLocation::new(vec![99], "count"),
                        state: NodeState::default(),
                    }],
                });
            }
            let count_node = previous.find("count")?;
            let state_node = previous.find("state")?;
            let mut count_fields = NodeFields::from_node(count_node);
            count_fields.value = Some(self.count.to_string());
            let mut state_fields = NodeFields::from_node(state_node);
            state_fields.value = Some("ok".into());
            Some(TreePatch {
                root: previous.root.id.clone(),
                ops: vec![
                    NodePatch::UpdateFields {
                        target: NodeLocation::new(vec![0], count_node.id.clone()),
                        fields: count_fields,
                    },
                    NodePatch::UpdateFields {
                        target: NodeLocation::new(vec![1], state_node.id.clone()),
                        fields: state_fields,
                    },
                ],
            })
        })
    }

    fn describe(&self) -> Value {
        json!({ "screen": "CachedPatch", "state": { "count": self.count, "broken": self.broken } })
    }

    fn state(&self) -> Value {
        json!({ "count": self.count, "broken": self.broken })
    }

    fn snapshot(&self) -> Value {
        json!({ "count": self.count, "broken": self.broken })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        let calls = Rc::clone(&self.view_calls);
        let stats = self.cache.stats();
        let parsed: (i64, bool) = (
            snapshot["count"].as_i64().unwrap_or(0),
            snapshot["broken"].as_bool().unwrap_or(false),
        );
        *self = Self::new(parsed.0);
        self.broken = parsed.1;
        self.view_calls = calls;
        self.cache.set_stats(stats);
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![
            IntentSpec::new("inc", "Increment", "Increment.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .undoable(true),
            IntentSpec::new("noop", "Noop", "No-op.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .undoable(false),
            IntentSpec::new("break", "Break", "Break the next patch.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .undoable(true),
            IntentSpec::new("heal", "Heal", "Repair the view.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .undoable(true),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "inc" => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            "noop" => Ok(TransitionOutcome::unit()),
            "break" => {
                self.count += 1;
                self.broken = true;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            "heal" => {
                self.count += 1;
                self.broken = false;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            other => Err(UserError::unknown_intent(other)),
        }
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::action_not_allowed(node, action, &[]))
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }
}

#[test]
fn view_cache_patches_shares_and_recovers_from_rejected_patch_and_restore() {
    let mut s = Session::launch_with_principal(7, Actor::test(), Principal::admin(), |_| {
        CachedPatchApp::new(0)
    });
    let calls = Rc::clone(&s.app().view_calls);
    assert_eq!(calls.get(), 1);
    assert_eq!(s.app().cache.stats().full_builds, 1);

    s.invoke("inc", json!({})).unwrap();
    assert_eq!(calls.get(), 1, "valid view_patch must not call view()");
    assert_eq!(s.tree().find("count").unwrap().value.as_deref(), Some("1"));
    let stats = s.app().cache.stats();
    assert_eq!(stats.full_builds, 1);
    assert_eq!(stats.patch_hits, 1);

    let shared = s.tree_arc();
    s.invoke("noop", json!({})).unwrap();
    assert!(
        Arc::ptr_eq(&shared, &s.tree_arc()),
        "unchanged state must reuse the previous Arc"
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(s.app().cache.stats().empty_patches, 1);

    // A rejected patch (invalid path) falls back to view_shared(), rebuilds once, and
    // refreshes the cache so the following transitions patch incrementally again.
    s.invoke("break", json!({})).unwrap();
    assert_eq!(calls.get(), 2, "rejected patch must fall back to full view");
    assert_eq!(s.tree().find("count").unwrap().value.as_deref(), Some("2"));
    assert_eq!(
        s.tree().find("state").unwrap().value.as_deref(),
        Some("broken")
    );
    assert_eq!(s.app().cache.stats().full_builds, 2);

    s.invoke("heal", json!({})).unwrap();
    assert_eq!(calls.get(), 2, "recovered cache patches incrementally");
    assert_eq!(s.tree().find("count").unwrap().value.as_deref(), Some("3"));
    assert_eq!(s.tree().find("state").unwrap().value.as_deref(), Some("ok"));

    // Restore invalidates cached state/tree; the fallback full view is correct and the next
    // transition patches against the restored tree.
    s.undo().unwrap();
    assert_eq!(s.app().view(), *s.tree());
    assert_eq!(
        s.tree().find("state").unwrap().value.as_deref(),
        Some("broken")
    );
    let calls_before = calls.get();
    s.invoke("heal", json!({})).unwrap();
    assert_eq!(calls.get(), calls_before);
    assert_eq!(s.app().view(), *s.tree());
}

struct BrokenPatchApp {
    count: i64,
    view_calls: Rc<Cell<u64>>,
}

impl App for BrokenPatchApp {
    fn name(&self) -> &'static str {
        "BrokenPatch"
    }

    fn view(&self) -> SemanticTree {
        self.view_calls.set(self.view_calls.get() + 1);
        SemanticTree::new(
            Node::new("app", Role::Window, "Broken")
                .child(Node::new("count", Role::Text, "Count").value(self.count.to_string())),
        )
    }

    fn view_patch(&self, previous: &SemanticTree) -> Option<TreePatch> {
        let count = previous.find("count")?.clone();
        Some(TreePatch {
            root: previous.root.id.clone(),
            ops: vec![NodePatch::UpdateState {
                target: NodeLocation::new(vec![99], count.id),
                state: NodeState::default(),
            }],
        })
    }

    fn describe(&self) -> Value {
        json!({ "screen": "BrokenPatch", "state": { "count": self.count } })
    }

    fn state(&self) -> Value {
        json!({ "count": self.count })
    }

    fn snapshot(&self) -> Value {
        json!({ "count": self.count })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        self.count = snapshot["count"].as_i64().unwrap_or(0);
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![IntentSpec::new("inc", "Inc", "Increment.")
            .schema(json!({ "type": "object", "additionalProperties": false }))
            .undoable(true)]
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if intent == "inc" {
            self.count += 1;
            Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
        } else {
            Err(UserError::unknown_intent(intent))
        }
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::action_not_allowed(node, action, &[]))
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }
}

#[test]
fn rejected_view_patch_falls_back_to_full_view() {
    let calls = Rc::new(Cell::new(0));
    let shared = Rc::clone(&calls);
    let mut s = Session::launch_with_principal(7, Actor::test(), Principal::admin(), move |_| {
        BrokenPatchApp {
            count: 0,
            view_calls: Rc::clone(&shared),
        }
    });
    assert_eq!(calls.get(), 1);
    s.invoke("inc", json!({})).unwrap();
    assert_eq!(calls.get(), 2, "invalid patch must fall back to view()");
    assert_eq!(s.tree().find("count").unwrap().value.as_deref(), Some("1"));
    assert_eq!(s.state()["count"], 1);
}
