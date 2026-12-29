use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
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

/// Large-tree app that accepts streamed token signals and counts how often the runtime
/// materializes its view, so batch vs sequential overhead is observable deterministically.
struct StreamScaleApp {
    rows: usize,
    stream: String,
    view_calls: Arc<AtomicUsize>,
}

impl StreamScaleApp {
    fn new(rows: usize) -> Self {
        Self {
            rows,
            stream: String::new(),
            view_calls: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl App for StreamScaleApp {
    fn name(&self) -> &'static str {
        "StreamScale"
    }

    fn view(&self) -> SemanticTree {
        self.view_calls.fetch_add(1, Ordering::SeqCst);
        let rows: Vec<Node> = (0..self.rows)
            .map(|i| {
                Node::new(format!("row/{i}"), Role::Row, format!("Row {i}")).children(vec![
                    Node::new(format!("row/{i}/title"), Role::Cell, format!("Row {i}"))
                        .value(format!("Row {i}")),
                    Node::new(format!("row/{i}/done"), Role::Checkbox, "Done").checked(i % 3 == 0),
                ])
            })
            .collect();
        SemanticTree::new(Node::new("app", Role::Window, "Stream").children(vec![
            Node::new("stream", Role::Text, "Stream").value(self.stream.clone()),
            Node::new("table", Role::Table, "Rows").children(rows),
        ]))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Stream",
            "state": { "rows": self.rows, "stream_len": self.stream.len() }
        })
    }

    fn state(&self) -> Value {
        json!({ "stream_scale": { "rows": self.rows, "stream": self.stream } })
    }

    fn snapshot(&self) -> Value {
        json!({ "rows": self.rows, "stream": self.stream })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        self.rows = snapshot["rows"].as_u64().unwrap_or(0) as usize;
        self.stream = snapshot["stream"].as_str().unwrap_or_default().to_string();
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        Vec::new()
    }

    fn invoke(
        &mut self,
        _intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::unknown_intent("stream"))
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
            if name == "token" {
                let piece = payload["text"].as_str().unwrap_or_default().to_string();
                self.stream.push_str(&piece);
                return Ok(TransitionOutcome::unit().with_delta(json!({
                    "tokens": [piece],
                    "last": piece,
                    "added": ["hijack"],
                })));
            }
        }
        Ok(TransitionOutcome::unit())
    }
}

#[test]
fn batched_token_stream_does_one_view_hash_log_and_snapshot_commit() {
    let rows = 300usize;
    let tokens = 200usize;
    let events: Vec<SignalEvent> = (0..tokens)
        .map(|i| {
            SignalEvent::new(
                "token",
                json!({ "text": format!("{}", char::from(b'a' + (i % 26) as u8)) }),
            )
        })
        .collect();

    // Sequential single-signal ingestion pays one full commit per token.
    let mut sequential = Session::launch_as(7, Actor::test(), |_| StreamScaleApp::new(rows));
    for event in &events {
        sequential
            .signal(&event.name, event.payload.clone())
            .unwrap();
    }
    assert_eq!(sequential.rev(), tokens as u64);
    assert_eq!(sequential.log().len(), tokens);
    assert_eq!(
        sequential.app().view_calls.load(Ordering::SeqCst),
        tokens + 1,
        "launch plus each single signal materializes the whole view"
    );
    assert!(sequential
        .log()
        .iter()
        .all(|entry| matches!(entry.command, CommandRecord::Signal { .. })));

    // Batched ingestion pays one commit for the whole token stream.
    let mut batched = Session::launch_as(7, Actor::test(), |_| StreamScaleApp::new(rows));
    let report = batched.signal_batch(events.clone()).unwrap();
    assert_eq!(batched.rev(), 1);
    assert_eq!(batched.log().len(), 1);
    assert_eq!(
        batched.app().view_calls.load(Ordering::SeqCst),
        2,
        "launch plus one commit materializes the whole view once for the batch"
    );
    assert_eq!(
        batched.state(),
        sequential.state(),
        "final app state is identical"
    );
    assert_eq!(
        batched.tree_json(),
        sequential.tree_json(),
        "final semantic tree is identical"
    );
    assert_eq!(batched.state_hash(), sequential.state_hash());
    assert_eq!(report.rev, 1);
    assert_eq!(report.result, json!({ "applied": tokens }));
    assert_eq!(report.delta["tokens"].as_array().unwrap().len(), tokens);
    assert_eq!(report.delta["changed"], json!(["stream"]));
    assert_eq!(report.delta["added"], json!([]));
    assert!(!report.delta["added"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value == "hijack"));
    assert_eq!(
        batched.observe(None).unwrap(),
        batched.observe(Some(0)).unwrap(),
        "one commit and one snapshot suffice for the whole token stream"
    );
    let batch_entry = &batched.log()[0];
    assert_eq!(
        batch_entry.command.label(),
        format!("signal_batch:{tokens}")
    );
    assert!(matches!(
        batch_entry.command,
        CommandRecord::SignalBatch { .. }
    ));

    // Lightweight config bounds the retained history even further while preserving the
    // final state/tree/diff for long streaming sessions.
    let light = SessionConfig::lightweight()
        .snapshot_history(0)
        .log_capacity(0)
        .undo_depth(0);
    let mut light_batch = Session::launch_as_with_config(7, Actor::test(), light.clone(), |_| {
        StreamScaleApp::new(rows)
    });
    light_batch.signal_batch(events).unwrap();
    assert_eq!(light_batch.app().view_calls.load(Ordering::SeqCst), 2);
    assert_eq!(light_batch.state_hash(), sequential.state_hash());
    assert_eq!(light_batch.tree_json(), sequential.tree_json());
    assert!(light_batch.log().is_empty());
    assert!(light_batch.tree_at(0).is_none());
    assert!(light_batch.tree_at(1).is_some());
    assert_eq!(
        light_batch.observe(None).unwrap()["changed"],
        json!(["stream"])
    );
    let checkpoint = light_batch.export_checkpoint();
    assert_eq!(checkpoint.config, light);
    assert_eq!(checkpoint.snapshots.len(), 1);
    assert!(checkpoint.log.is_empty());
}

/// Large-tree streaming app used to verify the default/lightweight hot-path call counts.
struct HotScaleApp {
    rows: usize,
    stream: String,
    atomic: bool,
    view_calls: Arc<AtomicUsize>,
    state_calls: Arc<AtomicUsize>,
    snapshot_calls: Arc<AtomicUsize>,
}

impl HotScaleApp {
    fn new(rows: usize, atomic: bool) -> Self {
        Self {
            rows,
            stream: String::new(),
            atomic,
            view_calls: Arc::new(AtomicUsize::new(0)),
            state_calls: Arc::new(AtomicUsize::new(0)),
            snapshot_calls: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl App for HotScaleApp {
    fn name(&self) -> &'static str {
        "HotScale"
    }

    fn view(&self) -> SemanticTree {
        self.view_calls.fetch_add(1, Ordering::SeqCst);
        let rows: Vec<Node> = (0..self.rows)
            .map(|i| {
                Node::new(format!("row/{i}"), Role::Row, format!("Row {i}")).children(vec![
                    Node::new(format!("row/{i}/title"), Role::Cell, format!("Row {i}"))
                        .value(format!("Row {i}")),
                    Node::new(format!("row/{i}/done"), Role::Checkbox, "Done").checked(i % 3 == 0),
                ])
            })
            .collect();
        SemanticTree::new(Node::new("app", Role::Window, "HotScale").children(vec![
            Node::new("stream", Role::Text, "Stream").value(self.stream.clone()),
            Node::new("table", Role::Table, "Rows").children(rows),
        ]))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "HotScale",
            "state": { "rows": self.rows, "stream_len": self.stream.len() }
        })
    }

    fn state(&self) -> Value {
        self.state_calls.fetch_add(1, Ordering::SeqCst);
        json!({ "hot_scale": { "rows": self.rows, "stream": self.stream } })
    }

    fn snapshot(&self) -> Value {
        self.snapshot_calls.fetch_add(1, Ordering::SeqCst);
        json!({ "rows": self.rows, "stream": self.stream })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        self.rows = snapshot["rows"].as_u64().unwrap_or(0) as usize;
        self.stream = snapshot["stream"].as_str().unwrap_or_default().to_string();
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        Vec::new()
    }

    fn invoke(
        &mut self,
        _intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::unknown_intent("stream"))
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
            if name == "token" {
                self.stream
                    .push_str(payload["text"].as_str().unwrap_or_default());
            }
        }
        Ok(TransitionOutcome::unit())
    }

    fn transitions_are_atomic(&self) -> bool {
        self.atomic
    }
}

#[test]
fn hot_path_atomic_streaming_skips_snapshots_and_lazy_hash_on_large_tree() {
    let rows = 200usize;
    let tokens = 20usize;
    let events: Vec<(&str, Value)> = (0..tokens)
        .map(|i| {
            (
                "token",
                json!({ "text": format!("{}", char::from(b'a' + (i % 26) as u8)) }),
            )
        })
        .collect();

    let mut default_session =
        Session::launch_as(7, Actor::test(), |_| HotScaleApp::new(rows, true));
    for (name, payload) in &events {
        default_session.signal(name, payload.clone()).unwrap();
    }
    let default_app = default_session.app();
    assert_eq!(
        default_app.snapshot_calls.load(Ordering::SeqCst),
        0,
        "atomic non-undoable signals skip full app snapshots"
    );
    assert_eq!(
        default_app.state_calls.load(Ordering::SeqCst),
        tokens,
        "default logging hashes one state per commit (lazy at launch, cached afterwards)"
    );
    assert_eq!(
        default_app.view_calls.load(Ordering::SeqCst),
        tokens + 1,
        "launch plus one view per committed signal"
    );
    assert_eq!(default_session.log().len(), tokens);
    assert_eq!(default_session.rev(), tokens as u64);
    let default_hash = default_session.state_hash().to_string();
    assert_eq!(default_app.state_calls.load(Ordering::SeqCst), tokens);

    // Lightweight config disables undo/log; the hot path neither snapshots nor materializes
    // state for a hash until a checkpoint/caller actually asks for it.
    let light_config = SessionConfig::lightweight().without_undo().without_log();
    let mut light_session = Session::launch_as_with_config(7, Actor::test(), light_config, |_| {
        HotScaleApp::new(rows, true)
    });
    for (name, payload) in &events {
        light_session.signal(name, payload.clone()).unwrap();
    }
    let light_app = light_session.app();
    assert_eq!(light_app.snapshot_calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        light_app.state_calls.load(Ordering::SeqCst),
        0,
        "without logging no state() call is needed on commit"
    );
    assert_eq!(light_app.view_calls.load(Ordering::SeqCst), tokens + 1);
    assert!(light_session.log().is_empty());
    assert_eq!(light_session.rev(), tokens as u64);
    let lazy_hash = light_session.state_hash().to_string();
    assert_eq!(lazy_hash, default_hash);
    assert_eq!(light_app.state_calls.load(Ordering::SeqCst), 1);
    assert_eq!(light_session.state_hash(), lazy_hash);
    assert_eq!(light_app.state_calls.load(Ordering::SeqCst), 1);
    let checkpoint = light_session.export_checkpoint();
    assert_eq!(checkpoint.state_hash, lazy_hash);
    assert_eq!(light_session.tree_json(), default_session.tree_json());
    assert_eq!(light_session.state(), default_session.state());

    // Legacy (non-atomic) apps keep the historical failure-rollback snapshot per transition.
    let mut legacy = Session::launch_as_with_config(
        7,
        Actor::test(),
        SessionConfig::lightweight().without_undo().without_log(),
        |_| HotScaleApp::new(rows, false),
    );
    for (name, payload) in &events {
        legacy.signal(name, payload.clone()).unwrap();
    }
    assert_eq!(
        legacy.app().snapshot_calls.load(Ordering::SeqCst),
        tokens,
        "non-atomic apps snapshot every transition for failure rollback"
    );
    assert_eq!(legacy.state_hash(), lazy_hash);
    assert_eq!(legacy.app().state_calls.load(Ordering::SeqCst), 1);
}

#[test]
#[ignore = "run with --ignored --nocapture for batch vs sequential streaming timings"]
fn ignored_batch_streaming_benchmark() {
    let rows = 4_000usize;
    let tokens = 200usize;
    let events: Vec<SignalEvent> = (0..tokens)
        .map(|i| {
            SignalEvent::new(
                "token",
                json!({ "text": format!("{}", char::from(b'a' + (i % 26) as u8)) }),
            )
        })
        .collect();

    let seq_started = Instant::now();
    let mut sequential = Session::launch_as(7, Actor::test(), |_| StreamScaleApp::new(rows));
    for event in &events {
        sequential
            .signal(&event.name, event.payload.clone())
            .unwrap();
    }
    let sequential_ms = elapsed_ms(seq_started.elapsed());

    let batch_started = Instant::now();
    let mut batched = Session::launch_as(7, Actor::test(), |_| StreamScaleApp::new(rows));
    batched.signal_batch(events.clone()).unwrap();
    let batch_ms = elapsed_ms(batch_started.elapsed());

    let light_started = Instant::now();
    let mut light = Session::launch_as_with_config(
        7,
        Actor::test(),
        SessionConfig::lightweight()
            .snapshot_history(0)
            .log_capacity(0)
            .undo_depth(0),
        |_| StreamScaleApp::new(rows),
    );
    light.signal_batch(events).unwrap();
    let light_ms = elapsed_ms(light_started.elapsed());

    assert_eq!(batched.state_hash(), sequential.state_hash());
    assert_eq!(light.state_hash(), sequential.state_hash());
    println!(
        "streaming benchmark: rows={rows} nodes={} tokens={tokens} sequential={sequential_ms:.2}ms \
         batch={batch_ms:.2}ms light_batch={light_ms:.2}ms view_calls seq={} batch={} light={}",
        batched.tree().flatten().len(),
        sequential.app().view_calls.load(Ordering::SeqCst),
        batched.app().view_calls.load(Ordering::SeqCst),
        light.app().view_calls.load(Ordering::SeqCst),
    );
}
