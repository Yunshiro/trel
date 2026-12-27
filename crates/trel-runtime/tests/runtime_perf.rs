use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ScaleRow {
    id: u32,
    title: String,
    done: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ScaleApp {
    rows: Vec<ScaleRow>,
    updates: u64,
}

impl ScaleApp {
    fn new(count: usize) -> Self {
        Self {
            rows: (0..count)
                .map(|i| ScaleRow {
                    id: i as u32,
                    title: format!("Row {i}"),
                    done: i % 3 == 0,
                })
                .collect(),
            updates: 0,
        }
    }
}

impl AppInit for ScaleApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self::new(0)
    }
}

impl App for ScaleApp {
    fn name(&self) -> &'static str {
        "Scale"
    }

    fn view(&self) -> SemanticTree {
        let rows: Vec<Node> = self
            .rows
            .iter()
            .map(|row| {
                Node::new(format!("row/{}", row.id), Role::Row, &row.title)
                    .action(Action::Select)
                    .selected(row.done)
                    .origin(Origin::app_data("store:rows"))
                    .children(vec![
                        Node::new(format!("row/{}/title", row.id), Role::Cell, &row.title)
                            .value(row.title.clone())
                            .origin(Origin::app_data("store:rows")),
                        Node::new(format!("row/{}/done", row.id), Role::Checkbox, "Done")
                            .checked(row.done)
                            .origin(Origin::app_data("store:rows")),
                    ])
            })
            .collect();
        let table = Node::new("table", Role::Table, "Rows").children(rows);
        SemanticTree::new(Node::new("app", Role::Window, "Scale").children(vec![
            Node::new("screen", Role::Screen, "Rows").children(vec![table]),
        ]))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Scale",
            "state": { "rows": self.rows.len(), "updates": self.updates }
        })
    }

    fn state(&self) -> Value {
        json!({ "scale": { "rows": self.rows, "updates": self.updates } })
    }

    fn snapshot(&self) -> Value {
        serde_json::to_value(self).unwrap()
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|e| UserError::internal(format!("restore failed: {e}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![
            IntentSpec::new("update_row", "Update row", "Update one row title.")
                .schema(json!({
                    "type": "object",
                    "properties": {
                        "index": { "type": "integer", "minimum": 0 },
                        "title": { "type": "string", "minLength": 1 }
                    },
                    "required": ["index", "title"],
                    "additionalProperties": false
                }))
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
            "update_row" => {
                let index = input["index"].as_u64().unwrap_or(0) as usize;
                let title = input["title"].as_str().unwrap_or_default().to_string();
                let Some(row) = self.rows.get_mut(index) else {
                    return Err(UserError::not_found(format!("row {index} not found")));
                };
                row.title = title;
                row.done = !row.done;
                self.updates += 1;
                Ok(TransitionOutcome::ok(json!({ "updates": self.updates })).undoable(true))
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

fn scale_session(rows: usize) -> Session<ScaleApp> {
    Session::launch_as(7, Actor::test(), move |_| ScaleApp::new(rows))
}

fn elapsed_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[test]
fn large_tree_diff_observe_and_undo_stay_correct() {
    let mut s = scale_session(300);
    assert_eq!(s.rev(), 0);
    assert_eq!(
        s.tree().find("row/150/title").unwrap().value.as_deref(),
        Some("Row 150")
    );

    let report = s
        .invoke(
            "update_row",
            json!({ "index": 150, "title": "Renamed row" }),
        )
        .unwrap();
    assert_eq!(report.result["updates"], 1);
    let observed = s.observe(Some(0)).unwrap();
    assert_eq!(observed["added"], json!([]));
    assert_eq!(observed["removed"], json!([]));
    let changed: Vec<&str> = observed["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(changed, vec!["row/150", "row/150/title", "row/150/done"]);
    assert_eq!(
        s.tree().find("row/150/title").unwrap().value.as_deref(),
        Some("Renamed row")
    );

    // Repeated updates keep the bounded snapshot history and deterministic hashes.
    for i in 0..40 {
        let title = format!("Batch {i}");
        s.invoke("update_row", json!({ "index": i % 300, "title": title }))
            .unwrap();
    }
    assert_eq!(s.rev(), 41);
    assert!(s.log().len() == 41);
    assert!(s.tree_at(41).is_some());
    let latest = s.observe(None).unwrap();
    assert_eq!(latest["rev"], 41);

    let hash_before = s.state_hash().to_string();
    s.undo().unwrap();
    assert_ne!(s.state_hash(), hash_before);
    assert_eq!(s.state()["scale"]["updates"], 40);
    assert!(s.state()["scale"]["rows"].as_array().unwrap().len() == 300);
}

#[test]
#[ignore = "run with --ignored --nocapture for runtime scale numbers"]
fn ignored_scale_benchmark() {
    // Benchmark-style scale check. Run with:
    //   cargo test -p trel-runtime --test runtime_perf -- --ignored --nocapture
    let rows = 4_000usize;
    let iterations = 20usize;
    let launched = Instant::now();
    let mut s = scale_session(rows);
    let launch_ms = elapsed_ms(launched.elapsed());
    let node_count = s.tree().flatten().len();

    let mut timings = Vec::with_capacity(iterations);
    for i in 0..iterations {
        let started = Instant::now();
        s.invoke(
            "update_row",
            json!({ "index": (i * 97) % rows, "title": format!("Updated {i}") }),
        )
        .unwrap();
        timings.push(elapsed_ms(started.elapsed()));
    }
    let total: f64 = timings.iter().sum();
    let min = timings.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = timings.iter().cloned().fold(0.0_f64, f64::max);

    let observe_started = Instant::now();
    let delta = s.observe(Some(0)).unwrap();
    let observe_ms = elapsed_ms(observe_started.elapsed());
    let describe_started = Instant::now();
    let described = s.describe(None);
    let describe_ms = elapsed_ms(describe_started.elapsed());
    let query_started = Instant::now();
    let page = s
        .query_tree(&TreeQuery {
            role: Some("row".into()),
            budget: Some(2000),
            ..Default::default()
        })
        .unwrap();
    let query_ms = elapsed_ms(query_started.elapsed());
    let undo_started = Instant::now();
    s.undo().unwrap();
    let undo_ms = elapsed_ms(undo_started.elapsed());

    assert_eq!(s.rev(), iterations as u64 + 1);
    assert!(delta["changed"].as_array().unwrap().len() >= 2);
    assert_eq!(described["app"], "Scale");
    assert!(!page["nodes"].as_array().unwrap().is_empty());

    println!(
        "scale benchmark: rows={rows} nodes={node_count} launch={launch_ms:.2}ms \
         invoke avg={:.2}ms min={min:.2}ms max={max:.2}ms total={total:.2}ms \
         observe_since_0={observe_ms:.2}ms describe={describe_ms:.2}ms \
         query_tree={query_ms:.2}ms undo={undo_ms:.2}ms",
        total / iterations as f64
    );
}

#[test]
fn scale_checkpoint_roundtrip_and_redo_stay_deterministic() {
    let rows = 300usize;
    let mut original = scale_session(rows);
    for i in 0..40 {
        original
            .invoke(
                "update_row",
                json!({ "index": (i * 17) % rows, "title": format!("Checkpoint {i}") }),
            )
            .unwrap();
    }
    for _ in 0..5 {
        original.undo().unwrap();
    }
    assert_eq!(original.redo_depth(), 5);

    let checkpoint = original.export_checkpoint();
    let json = serde_json::to_string(&checkpoint).unwrap();
    let decoded: SessionCheckpoint = serde_json::from_str(&json).unwrap();
    let mut restored =
        Session::from_checkpoint_with_principal(decoded, Actor::test(), Principal::admin(), |_| {
            ScaleApp::new(rows)
        })
        .unwrap();
    assert_eq!(restored.state_hash(), original.state_hash());
    assert_eq!(restored.tree_json(), original.tree_json());
    assert_eq!(restored.log(), original.log());

    let cont = |s: &mut Session<ScaleApp>| {
        s.redo().unwrap();
        s.redo().unwrap();
        s.invoke(
            "update_row",
            json!({ "index": 42, "title": "After restore" }),
        )
        .unwrap();
        s.undo().unwrap();
        s.redo().unwrap();
        s.undo().unwrap();
    };
    cont(&mut original);
    cont(&mut restored);
    assert_eq!(restored.state_hash(), original.state_hash());
    assert_eq!(restored.tree_json(), original.tree_json());
    assert_eq!(restored.log(), original.log());
    assert_eq!(restored.rev(), original.rev());
    assert_eq!(restored.redo_depth(), original.redo_depth());
    assert_eq!(restored.undo_depth(), original.undo_depth());
}

#[test]
fn tree_diff_collapses_inherited_enabled_changes() {
    let before = SemanticTree::new(Node::new("root", Role::Window, "A").child(Node::new(
        "child",
        Role::Button,
        "Go",
    )));
    let after = SemanticTree::new(
        Node::new("root", Role::Window, "B")
            .child(Node::new("child", Role::Button, "Go").enabled(false)),
    );
    let diff = trel_runtime::diff::tree_diff(&before, &after);
    assert_eq!(diff["changed"], json!(["root"]));

    let same_root = SemanticTree::new(
        Node::new("root", Role::Window, "B")
            .child(Node::new("child", Role::Button, "Go").enabled(false)),
    );
    let after_child = SemanticTree::new(Node::new("root", Role::Window, "B").child(Node::new(
        "child",
        Role::Button,
        "Go",
    )));
    let diff = trel_runtime::diff::tree_diff(&same_root, &after_child);
    assert_eq!(diff["changed"], json!(["child"]));
}

#[test]
fn state_hash_and_token_estimate_keep_their_exact_contract() {
    let value = json!({"alpha": [1, 2, 3], "beta": "x", "nested": {"ok": true}});
    // SHA-256 of `{"alpha":[1,2,3],"beta":"x","nested":{"ok":true}}` (first 8 bytes, hex).
    assert_eq!(trel_runtime::diff::hash_state(&value), "9273d33e043970ca");
    // Serialized length is 49 bytes -> ceil(49 / 4) = 13 tokens.
    assert_eq!(trel_runtime::diff::estimate_tokens(&value), 13);
}
