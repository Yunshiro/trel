use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct EventApp {
    source_enabled: bool,
    drags: Vec<String>,
    windows: Vec<String>,
    compositions: Vec<String>,
    last_drag: Option<DragPayload>,
}

impl EventApp {
    fn new() -> Self {
        Self {
            source_enabled: true,
            drags: Vec::new(),
            windows: Vec::new(),
            compositions: Vec::new(),
            last_drag: None,
        }
    }
}

impl App for EventApp {
    fn name(&self) -> &'static str {
        "EventApp"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(Node::new("app", Role::Window, "Events").children(vec![
                Node::new("card", Role::Card, "Card")
                    .action(Action::Drag)
                    .enabled(self.source_enabled),
                Node::new("column", Role::Card, "Column"),
                Node::new("editor", Role::TextInput, "Editor")
                    .value(self.compositions.join("|"))
                    .action(Action::ComposeText),
                Node::new("status", Role::Text, "Status")
                    .value(format!("{} drags", self.drags.len())),
            ]))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Events",
            "state": {
                "drags": self.drags.len(),
                "windows": self.windows.len(),
                "compositions": self.compositions.len()
            }
        })
    }

    fn state(&self) -> Value {
        json!({
            "events": {
                "source_enabled": self.source_enabled,
                "drags": self.drags,
                "windows": self.windows,
                "compositions": self.compositions,
                "last_drag": self.last_drag,
            }
        })
    }

    fn snapshot(&self) -> Value {
        serde_json::to_value(self).unwrap()
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|error| UserError::internal(format!("restore failed: {error}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        Vec::new()
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::unknown_intent(intent))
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
        match event {
            HostEvent::Drag { phase, payload } => {
                self.drags.push(format!(
                    "{}:{}->{}",
                    phase.as_str(),
                    payload.source_id,
                    payload.target_id.as_deref().unwrap_or("-")
                ));
                self.last_drag = Some(payload);
                Ok(TransitionOutcome::ok(json!({ "phase": phase.as_str() })))
            }
            HostEvent::Window { window } => {
                self.windows.push(format!(
                    "{}:{}",
                    window.kind,
                    window.width.map(|w| w.to_string()).unwrap_or_default()
                ));
                Ok(TransitionOutcome::unit())
            }
            HostEvent::TextComposition { composition } => {
                self.compositions.push(format!(
                    "{}:{}:{}",
                    composition.phase.as_str(),
                    composition.node,
                    composition.text
                ));
                Ok(TransitionOutcome::unit())
            }
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

fn event_session() -> Session<EventApp> {
    Session::launch_as(7, Actor::test(), |_| EventApp::new())
}

#[test]
fn structured_drag_dispatches_all_phases_with_log_and_redo_preserved() {
    let mut s = event_session();
    let payload = DragPayload::new("card", "Card payload")
        .with_source_parent("board")
        .with_source_index(1)
        .with_source_column("todo")
        .with_target("column")
        .with_target_parent("board")
        .with_target_index(2)
        .with_target_column("done")
        .with_coordinates(120.5, 45.0);
    let report = s.act_drag(DragPhase::Start, payload.clone()).unwrap();
    assert_eq!(report.result, json!({ "phase": "start" }));
    assert_eq!(report.rev, 1);
    assert_eq!(s.rev(), 1);
    assert_eq!(s.app().drags, vec!["start:card->column"]);
    assert_eq!(s.app().last_drag.as_ref(), Some(&payload));
    assert_eq!(
        s.tree().find("status").unwrap().value.as_deref(),
        Some("1 drags")
    );
    assert_eq!(s.observe(None).unwrap()["changed"], json!(["status"]));

    let drop = DragPayload::new("card", "Card payload")
        .with_target("column")
        .with_coordinates(300.0, 12.0);
    let report = s.drag_drop(drop).unwrap();
    assert_eq!(report.result, json!({ "phase": "drop" }));
    assert_eq!(s.app().drags[1], "drop:card->column");
    assert_eq!(
        s.app().last_drag.as_ref().unwrap().target_id.as_deref(),
        Some("column")
    );
    assert_eq!(
        s.tree().find("status").unwrap().value.as_deref(),
        Some("2 drags")
    );

    let cancel = DragPayload::new("card", "Card payload");
    s.act_drag(DragPhase::Cancel, cancel).unwrap();
    assert_eq!(s.app().drags[2], "cancel:card->-");
    assert_eq!(s.rev(), 3);

    // All drag phases are non-undoable and log as CommandRecord::HostEvent.
    assert_eq!(s.undo_depth(), 0);
    assert_eq!(s.log().len(), 3);
    for (entry, label) in
        s.log()
            .iter()
            .zip(["drag:start:card", "drag:drop:card", "drag:cancel:card"])
    {
        assert_eq!(entry.command.label(), label);
        assert!(!entry.undoable);
        assert!(matches!(entry.command, CommandRecord::HostEvent { .. }));
    }
    let cp = s.export_checkpoint();
    let mut restored =
        Session::from_checkpoint_with_principal(cp, Actor::test(), Principal::admin(), |_| {
            EventApp::new()
        })
        .unwrap();
    assert_eq!(restored.state_hash(), s.state_hash());
    assert_eq!(restored.tree_json(), s.tree_json());
    assert_eq!(restored.app().drags, s.app().drags);
    restored
        .act_drag(DragPhase::Over, DragPayload::new("card", "Card payload"))
        .unwrap();
    assert_eq!(restored.rev(), 4);
}

#[test]
fn drag_validation_rejects_bad_sources_targets_and_payloads_atomically() {
    let mut s = event_session();
    let before = (
        s.rev(),
        s.state_hash().to_string(),
        s.tree_json(),
        s.log().len(),
    );
    // Unknown source.
    let err = s
        .act_drag(
            DragPhase::Drop,
            DragPayload::new("missing", "x").with_target("column"),
        )
        .unwrap_err();
    assert_eq!(err.code, "node/unknown");
    // Source without Action::Drag.
    let err = s
        .act_drag(
            DragPhase::Drop,
            DragPayload::new("column", "x").with_target("card"),
        )
        .unwrap_err();
    assert_eq!(err.code, "node/action-not-allowed");
    // Unknown target.
    let err = s
        .drag_drop(DragPayload::new("card", "x").with_target("missing"))
        .unwrap_err();
    assert_eq!(err.code, "node/unknown");
    // Empty source / empty target.
    let err = s.drag_drop(DragPayload::new("", "x")).unwrap_err();
    assert_eq!(err.code, "input/invalid");
    assert_eq!(err.field.as_deref(), Some("source_id"));
    let err = s
        .drag_drop(DragPayload::new("card", "x").with_target(""))
        .unwrap_err();
    assert_eq!(err.code, "input/invalid");
    assert_eq!(err.field.as_deref(), Some("target_id"));
    // Non-finite coordinates cannot enter the deterministic log.
    let mut bad = DragPayload::new("card", "x");
    bad.x = Some(f64::INFINITY);
    let err = s.drag_drop(bad).unwrap_err();
    assert_eq!(err.code, "input/invalid");
    assert_eq!(err.field.as_deref(), Some("coordinates"));
    assert_eq!(
        (
            s.rev(),
            s.state_hash().to_string(),
            s.tree_json(),
            s.log().len()
        ),
        before
    );

    // A disabled source node rejects drag events.
    let mut disabled = Session::launch_as(7, Actor::test(), |_| EventApp {
        source_enabled: false,
        ..EventApp::new()
    });
    let err = disabled
        .drag_drop(DragPayload::new("card", "x").with_target("column"))
        .unwrap_err();
    assert_eq!(err.code, "node/disabled");
    assert_eq!(disabled.rev(), 0);
}

#[test]
fn window_and_text_composition_events_dispatch_and_validate() {
    let mut s = event_session();
    s.window_event(WindowEvent::focus().with_window_id("main"))
        .unwrap();
    s.window_event(WindowEvent::resize(1280.0, 720.0)).unwrap();
    s.window_event(WindowEvent::new("theme-changed").with_payload(json!({ "dark": true })))
        .unwrap();
    assert_eq!(
        s.app().windows,
        vec!["focus:", "resize:1280", "theme-changed:"]
    );

    s.text_composition(TextCompositionEvent::start("editor", "n"))
        .unwrap();
    s.text_composition(TextCompositionEvent::update("editor", "ni").with_cursor(2))
        .unwrap();
    s.text_composition(TextCompositionEvent::commit("editor", "你好"))
        .unwrap();
    s.text_composition(TextCompositionEvent::cancel("editor"))
        .unwrap();
    assert_eq!(
        s.app().compositions,
        vec![
            "start:editor:n",
            "update:editor:ni",
            "commit:editor:你好",
            "cancel:editor:"
        ]
    );
    assert_eq!(
        s.tree().find("editor").unwrap().value.as_deref(),
        Some("start:editor:n|update:editor:ni|commit:editor:你好|cancel:editor:")
    );
    assert_eq!(s.rev(), 7);
    assert!(s
        .log()
        .iter()
        .all(|entry| matches!(entry.command, CommandRecord::HostEvent { .. })));

    let before_rev = s.rev();
    let err = s.window_event(WindowEvent::new("  ")).unwrap_err();
    assert_eq!(err.code, "input/invalid");
    assert_eq!(err.field.as_deref(), Some("kind"));
    let err = s.window_event(WindowEvent::resize(-1.0, 10.0)).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("width"));
    let err = s
        .window_event(WindowEvent::scale_factor_changed(0.0))
        .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("scale_factor"));
    let err = s
        .text_composition(TextCompositionEvent::update("missing", "x"))
        .unwrap_err();
    assert_eq!(err.code, "node/unknown");
    let err = s
        .text_composition(TextCompositionEvent::update("editor", "ab").with_cursor(3))
        .unwrap_err();
    assert_eq!(err.code, "input/invalid");
    assert_eq!(err.field.as_deref(), Some("cursor"));
    assert_eq!(s.rev(), before_rev);

    // Generic host_event routes signals to the existing Signal log shape and rejects timers.
    s.host_event(HostEvent::Signal {
        name: "ping".into(),
        payload: json!({}),
    })
    .unwrap();
    assert_eq!(s.log().last().unwrap().command.label(), "signal:ping");
    let err = s
        .host_event(HostEvent::TimerFired {
            name: "tick".into(),
        })
        .unwrap_err();
    assert_eq!(err.code, "input/invalid");
    assert_eq!(err.field.as_deref(), Some("event"));

    // Checkpoint tampering with an invalid host event log entry is rejected atomically.
    let mut cp = s.export_checkpoint();
    let before_hash = s.state_hash().to_string();
    if let Some(entry) = cp.log.iter_mut().find(|entry| {
        matches!(
            &entry.command,
            CommandRecord::HostEvent {
                event: HostEvent::Window { .. }
            }
        )
    }) {
        if let CommandRecord::HostEvent {
            event: HostEvent::Window { window },
        } = &mut entry.command
        {
            window.kind = String::new();
        }
    } else {
        panic!("expected a window host event log entry");
    }
    let err = s.restore_checkpoint(cp).unwrap_err();
    assert_eq!(err.code, "checkpoint/invalid");
    assert_eq!(s.state_hash(), before_hash);
}

#[derive(Clone, Default)]
struct Counters {
    snapshots: Rc<Cell<usize>>,
    states: Rc<Cell<usize>>,
    views: Rc<Cell<usize>>,
}

impl Counters {
    fn snapshots(&self) -> usize {
        self.snapshots.get()
    }
    fn states(&self) -> usize {
        self.states.get()
    }
    fn views(&self) -> usize {
        self.views.get()
    }
}

#[derive(Clone)]
struct HotApp {
    count: i64,
    atomic: bool,
    counters: Counters,
}

impl HotApp {
    fn new(atomic: bool) -> (Self, Counters) {
        let counters = Counters::default();
        (
            Self {
                count: 0,
                atomic,
                counters: counters.clone(),
            },
            counters,
        )
    }
}

impl App for HotApp {
    fn name(&self) -> &'static str {
        "Hot"
    }

    fn view(&self) -> SemanticTree {
        self.counters.views.set(self.counters.views.get() + 1);
        SemanticTree::new(
            Node::new("app", Role::Window, "Hot")
                .child(Node::new("count", Role::Text, "Count").value(self.count.to_string()))
                .child(Node::new("card", Role::Card, "Card").action(Action::Drag)),
        )
    }

    fn describe(&self) -> Value {
        json!({ "screen": "Hot", "state": { "count": self.count } })
    }

    fn state(&self) -> Value {
        self.counters.states.set(self.counters.states.get() + 1);
        json!({ "hot": { "count": self.count } })
    }

    fn snapshot(&self) -> Value {
        self.counters
            .snapshots
            .set(self.counters.snapshots.get() + 1);
        json!({ "count": self.count, "atomic": self.atomic })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        self.count = snapshot["count"].as_i64().unwrap_or(0);
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        let schema = json!({ "type": "object", "additionalProperties": false });
        vec![
            IntentSpec::new("bump", "Bump", "Undoable increment")
                .schema(schema.clone())
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("touch", "Touch", "Non-undoable increment")
                .schema(schema.clone())
                .risk(Risk::Write)
                .undoable(false),
            IntentSpec::new("read", "Read", "Read-only")
                .schema(schema.clone())
                .undoable(false),
            IntentSpec::new("fail", "Fail", "Fail mutation")
                .schema(schema)
                .risk(Risk::Write)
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
            "bump" => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            "touch" => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(false))
            }
            "read" => Ok(TransitionOutcome::ok(json!({ "count": self.count }))),
            "fail" => {
                if !self.atomic {
                    self.count += 100;
                }
                Err(UserError::new("test/fail", "intentional failure"))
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
        if let HostEvent::Signal { name, .. } = event {
            if name == "touch" {
                self.count += 1;
                return Ok(TransitionOutcome::unit());
            }
            if name == "fail" {
                if !self.atomic {
                    self.count += 50;
                }
                return Err(UserError::new("test/fail", "signal failure"));
            }
        }
        Ok(TransitionOutcome::unit())
    }

    fn transitions_are_atomic(&self) -> bool {
        self.atomic
    }
}

#[test]
fn atomic_app_skips_snapshots_and_state_hash_is_lazy_without_log() {
    let (app, counters) = HotApp::new(true);
    let mut s = Session::launch_with_config(7, SessionConfig::default(), move |_| app);
    assert_eq!(counters.views(), 1, "launch builds the initial view");
    assert_eq!(counters.snapshots(), 0, "launch never snapshots");
    assert_eq!(counters.states(), 0, "state hash is lazy at launch");

    // Non-undoable signal: no snapshot (even with default undo_backed config); log computes hash.
    s.signal("touch", json!({})).unwrap();
    assert_eq!(counters.snapshots(), 0);
    assert_eq!(
        counters.states(),
        1,
        "one state() call for the enabled log hash"
    );
    assert_eq!(counters.views(), 2);
    let first_hash = s.state_hash().to_string();
    assert_eq!(
        counters.states(),
        1,
        "state_hash() reuses the cached revision hash"
    );
    assert_eq!(first_hash, trel_runtime::diff::hash_state(&s.state()));
    assert_eq!(
        counters.states(),
        2,
        "explicit state() is not part of the hot path"
    );

    // Read-only intent is non-undoable -> no snapshot.
    s.invoke("read", json!({})).unwrap();
    assert_eq!(counters.snapshots(), 0);
    assert_eq!(counters.states(), 3);

    // Undoable intent still snapshots for the undo frame.
    s.invoke("bump", json!({})).unwrap();
    assert_eq!(counters.snapshots(), 1);
    assert_eq!(s.undo_depth(), 1);
    assert_eq!(s.state()["hot"]["count"], 2);

    // Read-only/no-log hot path: without undo/log neither snapshot nor state() runs.
    let (app, counters) = HotApp::new(true);
    let mut hot = Session::launch_with_config(
        7,
        SessionConfig::lightweight().without_undo().without_log(),
        move |_| app,
    );
    assert_eq!(counters.views(), 1);
    assert_eq!(counters.snapshots(), 0);
    assert_eq!(counters.states(), 0);
    hot.signal("touch", json!({})).unwrap();
    hot.invoke("touch", json!({})).unwrap();
    assert_eq!(hot.rev(), 2);
    assert_eq!(counters.snapshots(), 0);
    assert_eq!(counters.states(), 0, "no log means no state hash on commit");
    assert_eq!(hot.log().len(), 0);
    // `state_hash()` and checkpoints compute lazily exactly once.
    let lazy_hash = hot.state_hash().to_string();
    assert_eq!(counters.states(), 1);
    assert_eq!(hot.state_hash(), lazy_hash);
    assert_eq!(counters.states(), 1);
    let cp = hot.export_checkpoint();
    assert_eq!(cp.state_hash, lazy_hash);
    assert_eq!(counters.states(), 1);
}

#[test]
fn atomic_app_errors_need_no_snapshot_but_legacy_apps_still_roll_back_everything() {
    // Atomic: failing non-undoable signal skips snapshot and leaves state unchanged.
    let (app, counters) = HotApp::new(true);
    let mut atomic =
        Session::launch_with_config(7, SessionConfig::lightweight().without_undo(), move |_| app);
    let before_rev = atomic.rev();
    let before_hash = atomic.state_hash().to_string();
    let err = atomic.signal("fail", json!({})).unwrap_err();
    assert_eq!(err.code, "test/fail");
    assert_eq!(counters.snapshots(), 0);
    assert_eq!(atomic.rev(), before_rev);
    assert_eq!(atomic.state_hash(), before_hash);
    assert_eq!(atomic.state()["hot"]["count"], 0);
    let err = atomic.invoke("fail", json!({})).unwrap_err();
    assert_eq!(err.code, "test/fail");
    assert_eq!(counters.snapshots(), 0);
    assert_eq!(atomic.rev(), 0);
    assert_eq!(atomic.state()["hot"]["count"], 0);

    // Legacy default (transitions_are_atomic=false): snapshots on every transition and
    // rolls back mutations even when the handler fails after mutating.
    let (app, counters) = HotApp::new(false);
    let mut legacy =
        Session::launch_with_config(7, SessionConfig::lightweight().without_undo(), move |_| app);
    let before_hash = legacy.state_hash().to_string();
    let err = legacy.signal("fail", json!({})).unwrap_err();
    assert_eq!(err.code, "test/fail");
    assert_eq!(counters.snapshots(), 1);
    assert_eq!(legacy.rev(), 0);
    assert_eq!(legacy.state_hash(), before_hash);
    assert_eq!(legacy.state()["hot"]["count"], 0);
    let err = legacy.invoke("fail", json!({})).unwrap_err();
    assert_eq!(err.code, "test/fail");
    assert_eq!(counters.snapshots(), 2);
    assert_eq!(legacy.state()["hot"]["count"], 0);
}

#[test]
fn store_backed_sessions_still_snapshot_atomic_apps_for_save_failure_rollback() {
    let (app, counters) = HotApp::new(true);
    let mut s = Session::launch_with_store(
        7,
        SessionConfig::lightweight().without_undo().without_log(),
        Box::new(trel_store::MemoryStore::new()),
        move |_| app,
    )
    .unwrap();
    assert_eq!(counters.snapshots(), 0);
    s.signal("touch", json!({})).unwrap();
    assert_eq!(
        counters.snapshots(),
        1,
        "attached store requires rollback snapshot even for atomic apps"
    );
    assert_eq!(s.state()["hot"]["count"], 1);
}

struct FastHashApp {
    count: i64,
    states: Rc<Cell<usize>>,
}

impl App for FastHashApp {
    fn name(&self) -> &'static str {
        "FastHash"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(
            Node::new("app", Role::Window, "FastHash")
                .child(Node::new("count", Role::Text, "Count").value(self.count.to_string())),
        )
    }

    fn describe(&self) -> Value {
        json!({ "screen": "FastHash", "state": { "count": self.count } })
    }

    fn state(&self) -> Value {
        self.states.set(self.states.get() + 1);
        json!({ "fast": { "count": self.count } })
    }

    fn state_hash(&self) -> Option<String> {
        Some(format!("{:016x}", self.count as u64))
    }

    fn snapshot(&self) -> Value {
        json!({ "count": self.count })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        self.count = snapshot["count"].as_i64().unwrap_or(0);
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![IntentSpec::new("bump", "Bump", "Increment")
            .schema(json!({ "type": "object", "additionalProperties": false }))
            .undoable(false)]
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if intent == "bump" {
            self.count += 1;
            Ok(TransitionOutcome::unit())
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

    fn transitions_are_atomic(&self) -> bool {
        true
    }
}

#[test]
fn host_events_are_non_undoable_and_preserve_redo() {
    let (app, counters) = HotApp::new(true);
    let mut s = Session::launch_as(7, Actor::test(), move |_| app);
    s.invoke("bump", json!({})).unwrap();
    s.invoke("bump", json!({})).unwrap();
    assert_eq!(s.state()["hot"]["count"], 2);
    let snaps_before_events = counters.snapshots();
    let undo = s.undo().unwrap();
    assert_eq!(undo.result, json!({ "undone": "bump" }));
    assert_eq!(s.redo_depth(), 1);
    // A drag host event is non-undoable, preserves the redo branch, and (for an atomic
    // app with no store) does not take a full snapshot.
    let rev_before = s.rev();
    let drag_report = s
        .act_drag(
            DragPhase::Start,
            DragPayload::new("card", "Card").with_coordinates(1.0, 2.0),
        )
        .unwrap();
    assert_eq!(drag_report.rev, rev_before + 1);
    assert_eq!(s.redo_depth(), 1, "host events must preserve redo");
    assert_eq!(s.undo_depth(), 1, "host events are not undoable");
    assert_eq!(
        counters.snapshots(),
        snaps_before_events + 1,
        "only the undo frame snapshot above; the drag transition itself skipped one"
    );
    assert!(matches!(
        s.log().last().unwrap().command,
        CommandRecord::HostEvent { .. }
    ));
    s.redo().unwrap();
    assert_eq!(s.state()["hot"]["count"], 2);
    assert_eq!(s.redo_depth(), 0);
}

#[test]
fn custom_state_hash_fast_path_avoids_app_state_materialization() {
    let states = Rc::new(Cell::new(0));
    let shared = Rc::clone(&states);
    let mut s = Session::launch_as(7, Actor::test(), move |_| FastHashApp {
        count: 0,
        states: shared,
    });
    s.invoke("bump", json!({})).unwrap();
    assert_eq!(s.rev(), 1);
    assert_eq!(s.state_hash(), "0000000000000001");
    assert_eq!(s.log()[0].state_hash, "0000000000000001");
    assert_eq!(
        states.get(),
        0,
        "state() was never materialized by the runtime"
    );
}

struct EmptyPatchApp {
    count: i64,
    builds: Rc<Cell<usize>>,
}

impl App for EmptyPatchApp {
    fn name(&self) -> &'static str {
        "EmptyPatch"
    }

    fn view(&self) -> SemanticTree {
        self.builds.set(self.builds.get() + 1);
        SemanticTree::new(
            Node::new("app", Role::Window, "Patch")
                .child(Node::new("count", Role::Text, "Count").value(self.count.to_string())),
        )
    }

    fn view_patch(&self, previous: &SemanticTree) -> Option<TreePatch> {
        Some(TreePatch::empty(previous.root.id.clone()))
    }

    fn describe(&self) -> Value {
        json!({ "screen": "EmptyPatch", "state": { "count": self.count } })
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
        Vec::new()
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::unknown_intent(intent))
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
        if let HostEvent::Signal { name, .. } = event {
            if name == "noop" {
                return Ok(TransitionOutcome::unit());
            }
        }
        Ok(TransitionOutcome::unit())
    }
}

#[test]
fn empty_view_patch_reuses_previous_arc_without_clone_or_rebuild() {
    let builds = Rc::new(Cell::new(0));
    let shared = Rc::clone(&builds);
    let mut s = Session::launch_as(7, Actor::test(), move |_| EmptyPatchApp {
        count: 0,
        builds: shared,
    });
    assert_eq!(builds.get(), 1);
    let initial = s.tree_arc();
    s.signal("noop", json!({})).unwrap();
    assert_eq!(builds.get(), 1, "view() was not called");
    let after = s.tree_arc();
    assert!(
        Arc::ptr_eq(&initial, &after),
        "empty patch must reuse the previous tree Arc"
    );
    assert_eq!(s.observe(None).unwrap()["changed"], json!([]));
}
