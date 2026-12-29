use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ConfigApp {
    count: i64,
    text: String,
}

impl AppInit for ConfigApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self {
            count: 0,
            text: String::new(),
        }
    }
}

impl ConfigApp {
    fn bump(&mut self, by: i64) -> TransitionOutcome {
        self.count += by;
        TransitionOutcome::ok(json!({ "count": self.count }))
            .with_delta(json!({ "count_delta": by }))
            .undoable(true)
    }
}

impl App for ConfigApp {
    fn name(&self) -> &'static str {
        "Config"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(Node::new("app", Role::Window, "Config").children(vec![
            Node::new("count", Role::Text, "Count").value(self.count.to_string()),
            Node::new("text", Role::Text, "Text").value(self.text.clone()),
            Node::new("bump", Role::Button, "Bump").action(Action::Click),
        ]))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Config",
            "state": { "count": self.count, "text": self.text }
        })
    }

    fn state(&self) -> Value {
        json!({ "config": { "count": self.count, "text": self.text } })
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
        vec![
            IntentSpec::new("bump", "Bump", "Add to the counter.")
                .schema(json!({
                    "type": "object",
                    "properties": { "by": { "type": "integer", "default": 1 } },
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("guarded", "Guarded", "Requires records.write.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .risk(Risk::Write)
                .capability("records.write")
                .undoable(true),
            IntentSpec::new(
                "tainted_op",
                "Tainted op",
                "Requires confirmation when tainted.",
            )
            .schema(json!({ "type": "object", "additionalProperties": false }))
            .risk(Risk::Write)
            .capability("bump")
            .confirm(Confirm::WhenTainted)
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
            "bump" => Ok(self.bump(input["by"].as_i64().unwrap_or(1))),
            "guarded" | "tainted_op" => Ok(self.bump(1)),
            other => Err(UserError::unknown_intent(other)),
        }
    }

    fn act(
        &mut self,
        _node: &str,
        action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::action_not_allowed("bump", action, &[]))
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match event {
            HostEvent::Signal { name, payload } if name == "append" => {
                self.text
                    .push_str(payload["text"].as_str().unwrap_or_default());
                Ok(TransitionOutcome::unit())
            }
            HostEvent::Signal { .. } => Ok(TransitionOutcome::unit()),
            HostEvent::TimerFired { .. } => Ok(TransitionOutcome::unit()),
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

fn config_session(seed: u64, config: SessionConfig) -> Session<ConfigApp> {
    Session::launch_with_principal_and_config(
        seed,
        Actor::test(),
        Principal::admin(),
        config,
        ConfigApp::init,
    )
}

fn tree(tag: &str) -> SemanticTree {
    SemanticTree::new(Node::new(tag, Role::Window, tag))
}

struct CachedApp {
    count: i64,
    ui_noop: u64,
    view_calls: Cell<u64>,
    shared_builds: Cell<u64>,
    cached: RefCell<Option<Arc<SemanticTree>>>,
}

impl CachedApp {
    fn new() -> Self {
        Self {
            count: 0,
            ui_noop: 0,
            view_calls: Cell::new(0),
            shared_builds: Cell::new(0),
            cached: RefCell::new(None),
        }
    }
}

impl App for CachedApp {
    fn name(&self) -> &'static str {
        "Cached"
    }

    fn view(&self) -> SemanticTree {
        self.view_calls.set(self.view_calls.get() + 1);
        // Only called if `view_shared` is not forwarded/used.
        SemanticTree::new(Node::new("fallback", Role::Window, "Fallback"))
    }

    fn view_shared(&self) -> Option<Arc<SemanticTree>> {
        let label = label_for(self.count);
        let existing = self.cached.borrow().clone();
        if let Some(existing) = existing {
            if existing.root.label == label {
                return Some(existing);
            }
        }
        // Rebuild only when the rendered state actually changed.
        self.shared_builds.set(self.shared_builds.get() + 1);
        let built = Arc::new(SemanticTree::new(Node::new("app", Role::Window, label)));
        *self.cached.borrow_mut() = Some(Arc::clone(&built));
        Some(built)
    }

    fn describe(&self) -> Value {
        json!({ "screen": "Cached", "state": { "count": self.count } })
    }

    fn state(&self) -> Value {
        json!({ "cached": { "count": self.count, "ui_noop": self.ui_noop } })
    }

    fn snapshot(&self) -> Value {
        json!({ "count": self.count, "ui_noop": self.ui_noop })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        self.count = snapshot["count"].as_i64().unwrap_or(0);
        self.ui_noop = snapshot["ui_noop"].as_u64().unwrap_or(0);
        *self.cached.borrow_mut() = None;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![IntentSpec::new("bump", "Bump", "Change rendered count.")
            .schema(json!({ "type": "object", "additionalProperties": false }))
            .undoable(true)]
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if intent == "bump" {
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
        event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if let HostEvent::Signal { name, .. } = event {
            if name == "noop" {
                self.ui_noop += 1;
            }
        }
        Ok(TransitionOutcome::unit())
    }
}

fn label_for(count: i64) -> String {
    format!("count:{count}")
}

#[test]
fn default_config_matches_historical_behavior_and_checkpoint_shape() {
    assert_eq!(
        SessionConfig::default(),
        SessionConfig::new(),
        "new/default aliases"
    );
    assert_eq!(
        SessionConfig::default(),
        SessionConfig {
            snapshot_history: MAX_SNAPSHOT_HISTORY,
            log_capacity: MAX_LOG_ENTRIES,
            undo_depth: MAX_UNDO_ENTRIES,
        }
    );
    let zeroed = SessionConfig::default()
        .without_history()
        .without_log()
        .without_undo();
    assert_eq!(
        zeroed,
        SessionConfig {
            snapshot_history: 0,
            log_capacity: 0,
            undo_depth: 0,
        }
    );

    let mut legacy = Session::launch(7, ConfigApp::init);
    let mut configured = Session::launch_with_config(7, SessionConfig::default(), ConfigApp::init);
    for s in [&mut legacy, &mut configured] {
        s.invoke("bump", json!({ "by": 2 })).unwrap();
        s.signal("append", json!({ "text": "a" })).unwrap();
        s.undo().unwrap();
        s.redo().unwrap();
    }
    assert_eq!(legacy.state_hash(), configured.state_hash());
    assert_eq!(legacy.tree_json(), configured.tree_json());
    assert_eq!(legacy.log(), configured.log());
    assert_eq!(
        legacy.observe(None).unwrap(),
        configured.observe(None).unwrap()
    );
    assert_eq!(configured.config(), &SessionConfig::default());

    // Default checkpoints serialize exactly as before (no `config` key).
    let checkpoint = configured.export_checkpoint();
    let value = serde_json::to_value(&checkpoint).unwrap();
    assert!(value.get("config").is_none());
    let decoded: SessionCheckpoint = serde_json::from_value(value).unwrap();
    assert_eq!(decoded, checkpoint);
    assert_eq!(decoded.config, SessionConfig::default());
}

#[test]
fn snapshot_history_zero_and_small_bounds_disable_old_revision_lookups() {
    let mut s = config_session(7, SessionConfig::new().snapshot_history(0));
    let mut reference = config_session(7, SessionConfig::default());
    for i in 0..3 {
        s.invoke("bump", json!({ "by": 1 })).unwrap();
        reference.invoke("bump", json!({ "by": 1 })).unwrap();
        assert_eq!(
            s.observe(None).unwrap(),
            reference.observe(None).unwrap(),
            "observe(None) must not depend on retained snapshots (step {i})"
        );
    }
    assert_eq!(s.rev(), 3);
    assert!(s.tree_at(0).is_none());
    assert!(s.tree_at(2).is_none());
    assert!(s.tree_at(3).is_some());
    assert!(s.tree_at_arc(3).is_some());
    assert!(Arc::ptr_eq(&s.tree_arc(), &s.tree_at_arc(3).unwrap()));
    assert_eq!(s.observe(Some(2)).unwrap_err().code, "validation/invalid");
    assert_eq!(s.observe(Some(0)).unwrap_err().code, "validation/invalid");
    assert_eq!(s.observe(Some(3)).unwrap()["changed"], json!([]));
    assert_eq!(
        s.tree_at(3)
            .unwrap()
            .find("count")
            .unwrap()
            .value
            .as_deref(),
        Some("3")
    );

    // Undo/redo still refresh `observe(None)` even with no earlier snapshots.
    s.undo().unwrap();
    assert_eq!(s.state()["config"]["count"], 2);
    let undone = s.observe(None).unwrap();
    assert_eq!(undone["rev"], 4);
    assert!(undone["changed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "count"));
    s.redo().unwrap();
    assert_eq!(s.state()["config"]["count"], 3);
    assert_eq!(
        s.observe(Some(3)).unwrap_err().code,
        "validation/invalid",
        "redo snapshot history is bounded to the configured limit"
    );

    // Checkpoint from a history-disabled session still round-trips under its config.
    let checkpoint = s.export_checkpoint();
    assert_eq!(checkpoint.snapshots.len(), 1);
    assert_eq!(checkpoint.snapshots[0].rev, s.rev());
    assert_eq!(checkpoint.config.snapshot_history, 0);
    let value = serde_json::to_value(&checkpoint).unwrap();
    assert_eq!(value["config"]["snapshot_history"], 0);
    let decoded: SessionCheckpoint = serde_json::from_value(value).unwrap();
    let restored = Session::from_checkpoint_with_principal_and_config(
        decoded,
        Actor::test(),
        Principal::admin(),
        SessionConfig::new().snapshot_history(0),
        ConfigApp::init,
    )
    .unwrap();
    assert_eq!(restored.state_hash(), s.state_hash());
    assert_eq!(restored.tree_json(), s.tree_json());
    assert_eq!(restored.log(), s.log());
    assert!(restored.tree_at(0).is_none());
    assert!(restored.tree_at(restored.rev()).is_some());

    // Small nonzero history: current revision plus N-1 previous revisions.
    let mut bounded = config_session(7, SessionConfig::new().snapshot_history(3));
    for _ in 0..6 {
        bounded.invoke("bump", json!({})).unwrap();
    }
    assert!(bounded.tree_at(3).is_none());
    assert!(bounded.tree_at(4).is_some());
    assert!(bounded.tree_at(5).is_some());
    assert!(bounded.tree_at(6).is_some());
    assert_eq!(
        bounded.observe(Some(3)).unwrap_err().code,
        "validation/invalid"
    );
    assert_eq!(bounded.observe(Some(4)).unwrap()["rev"], 6);
}

#[test]
fn log_capacity_can_be_bounded_or_disabled() {
    let mut s = config_session(7, SessionConfig::new().log_capacity(0));
    for _ in 0..3 {
        s.invoke("bump", json!({})).unwrap();
    }
    s.signal("append", json!({ "text": "x" })).unwrap();
    s.undo().unwrap();
    s.redo().unwrap();
    assert_eq!(s.rev(), 6);
    assert!(s.log().is_empty());
    assert!(s.trace(None).is_empty());
    assert!(s.trace(Some(5)).is_empty());
    assert_eq!(s.state()["config"]["count"], 3);
    assert_eq!(s.state()["config"]["text"], "x");
    assert!(s.tree_at(0).is_some());
    assert_eq!(s.observe(None).unwrap()["rev"], 6);

    let checkpoint = s.export_checkpoint();
    assert!(checkpoint.log.is_empty());
    assert_eq!(checkpoint.config.log_capacity, 0);
    let mut restored = Session::from_checkpoint_with_principal_and_config(
        checkpoint.clone(),
        Actor::test(),
        Principal::admin(),
        SessionConfig::new().log_capacity(0),
        ConfigApp::init,
    )
    .unwrap();
    assert_eq!(restored.state_hash(), s.state_hash());
    assert!(restored.log().is_empty());
    restored.invoke("bump", json!({})).unwrap();
    assert!(restored.log().is_empty());
    assert!(restored.export_checkpoint().log.is_empty());

    let mut bounded = config_session(7, SessionConfig::new().log_capacity(2));
    for _ in 0..5 {
        bounded.invoke("bump", json!({})).unwrap();
    }
    assert_eq!(bounded.log().len(), 2);
    assert_eq!(bounded.log()[0].seq, 4);
    assert_eq!(bounded.log()[1].seq, 5);
    assert_eq!(bounded.trace(Some(1)).len(), 1);
    assert_eq!(bounded.trace(Some(1))[0].seq, 5);
    assert_eq!(bounded.trace(None).len(), 2);
    let cp = bounded.export_checkpoint();
    assert_eq!(cp.config.log_capacity, 2);
    let mut again = Session::from_checkpoint_with_principal_and_config(
        cp,
        Actor::test(),
        Principal::admin(),
        SessionConfig::new().log_capacity(2),
        ConfigApp::init,
    )
    .unwrap();
    again.invoke("bump", json!({})).unwrap();
    assert_eq!(again.log().len(), 2);
    assert_eq!(again.log()[0].seq, 5);
    assert_eq!(again.log()[1].seq, 6);
}

#[test]
fn undo_depth_can_be_bounded_or_disabled() {
    let mut disabled = config_session(7, SessionConfig::new().undo_depth(0));
    for _ in 0..3 {
        disabled.invoke("bump", json!({})).unwrap();
    }
    assert_eq!(disabled.state()["config"]["count"], 3);
    assert_eq!(disabled.undo_depth(), 0);
    assert_eq!(disabled.redo_depth(), 0);
    assert_eq!(disabled.undo().unwrap_err().code, "undo/empty");
    assert_eq!(disabled.redo().unwrap_err().code, "redo/empty");
    let cp = disabled.export_checkpoint();
    assert!(cp.undo_stack.is_empty());
    assert_eq!(cp.config.undo_depth, 0);

    let mut limited = config_session(7, SessionConfig::new().undo_depth(2));
    for _ in 0..4 {
        limited.invoke("bump", json!({})).unwrap();
    }
    assert_eq!(limited.undo_depth(), 2);
    limited.undo().unwrap();
    limited.undo().unwrap();
    assert_eq!(limited.state()["config"]["count"], 2);
    assert_eq!(limited.undo().unwrap_err().code, "undo/empty");
    assert_eq!(limited.redo_depth(), 2);
    limited.redo().unwrap();
    assert_eq!(limited.state()["config"]["count"], 3);
    assert_eq!(limited.undo_depth(), 1);
    let cp = limited.export_checkpoint();
    assert_eq!(cp.undo_stack.len(), 1);
    assert_eq!(cp.redo_stack.len(), 1);
    let mut restored = Session::from_checkpoint_with_principal_and_config(
        cp,
        Actor::test(),
        Principal::admin(),
        SessionConfig::new().undo_depth(2),
        ConfigApp::init,
    )
    .unwrap();
    assert_eq!(restored.state_hash(), limited.state_hash());
    restored.redo().unwrap();
    assert_eq!(restored.state()["config"]["count"], 4);
    assert_eq!(restored.redo_depth(), 0);
}

#[test]
fn configured_checkpoint_preserves_identity_taint_and_restore_semantics() {
    let config = SessionConfig::new()
        .snapshot_history(5)
        .log_capacity(32)
        .undo_depth(2);
    let editor_caps = Principal::new("editor", ["bump"]);
    let mut source = Session::launch_with_principal_and_config(
        7,
        Actor::user(),
        editor_caps.clone(),
        config.clone(),
        ConfigApp::init,
    );
    source.mark_tainted("clipboard");
    source.invoke("bump", json!({ "by": 2 })).unwrap();
    source.signal("append", json!({ "text": "hi" })).unwrap();
    source.invoke("bump", json!({ "by": 1 })).unwrap();
    let checkpoint = source.export_checkpoint();
    assert_eq!(checkpoint.config, config);
    let decoded: SessionCheckpoint =
        serde_json::from_str(&serde_json::to_string(&checkpoint).unwrap()).unwrap();
    assert_eq!(decoded, checkpoint);

    // Restoring over an existing session keeps the receiver identity and merges taint.
    let receiver_principal = Principal::new("viewer", ["bump"]);
    let mut receiver = Session::launch_with_principal_and_config(
        99,
        Actor::agent(),
        receiver_principal.clone(),
        config.clone(),
        ConfigApp::init,
    );
    receiver.mark_tainted("existing");
    receiver.restore_checkpoint(decoded.clone()).unwrap();
    assert_eq!(receiver.principal(), &receiver_principal);
    assert_eq!(receiver.actor().as_str(), "agent");
    assert_eq!(receiver.taint_sources(), &["existing", "clipboard"]);
    assert_eq!(receiver.config(), &config);
    assert_eq!(receiver.seed(), 7);
    assert_eq!(receiver.state_hash(), source.state_hash());
    assert_eq!(
        receiver.invoke("guarded", json!({})).unwrap_err().code,
        "forbidden"
    );
    assert_eq!(
        receiver.invoke("tainted_op", json!({})).unwrap_err().code,
        "confirm/required"
    );
    receiver.undo().unwrap();
    assert!(receiver
        .taint_sources()
        .iter()
        .any(|source| source == "existing"));
    assert!(receiver
        .taint_sources()
        .iter()
        .any(|source| source == "clipboard"));

    // Explicit constructor with config preserves the requested identity too.
    let mut fresh = Session::from_checkpoint_with_principal_and_config(
        checkpoint,
        Actor::test(),
        Principal::new("editor", ["bump"]),
        config.clone(),
        ConfigApp::init,
    )
    .unwrap();
    assert_eq!(fresh.principal().id(), "editor");
    assert_eq!(fresh.actor().as_str(), "test");
    assert_eq!(fresh.taint_sources(), &["clipboard"]);
    assert_eq!(fresh.state()["config"]["count"], 3);
    assert_eq!(
        fresh.invoke("guarded", json!({})).unwrap_err().code,
        "forbidden"
    );
    let exported = fresh.export_checkpoint();
    let mut roundtrip = Session::from_checkpoint_with_principal_and_config(
        exported,
        Actor::test(),
        Principal::admin(),
        config,
        ConfigApp::init,
    )
    .unwrap();
    roundtrip.invoke("guarded", json!({})).unwrap();
    assert_eq!(roundtrip.state()["config"]["count"], 4);
}

#[test]
fn restore_validates_checkpoint_against_its_config_and_trims_to_receiver_bounds() {
    // Default checkpoint restored into a smaller configured session trims history.
    let mut source = config_session(7, SessionConfig::default());
    for _ in 0..10 {
        source.invoke("bump", json!({})).unwrap();
    }
    let checkpoint = source.export_checkpoint();
    let small = SessionConfig::new()
        .snapshot_history(3)
        .log_capacity(4)
        .undo_depth(2);
    let mut target = config_session(7, small.clone());
    target.restore_checkpoint(checkpoint.clone()).unwrap();
    assert_eq!(target.state_hash(), source.state_hash());
    assert_eq!(target.log().len(), 4);
    assert_eq!(target.log()[0].seq, 7);
    assert!(target.tree_at(7).is_none());
    assert!(target.tree_at(8).is_some());
    assert!(target.tree_at(10).is_some());
    assert_eq!(target.undo_depth(), 2);
    target.undo().unwrap();
    target.undo().unwrap();
    assert_eq!(target.undo().unwrap_err().code, "undo/empty");
    let trimmed = target.export_checkpoint();
    assert_eq!(trimmed.config, small);
    assert_eq!(trimmed.snapshots.len(), 3);
    assert_eq!(trimmed.log.len(), 4);
    assert!(trimmed.undo_stack.is_empty());
    assert_eq!(trimmed.redo_stack.len(), 2);
    let again = Session::from_checkpoint_with_principal_and_config(
        trimmed,
        Actor::test(),
        Principal::admin(),
        small,
        ConfigApp::init,
    )
    .unwrap();
    assert_eq!(again.state_hash(), target.state_hash());
    assert_eq!(again.log(), target.log());

    // A log-disabled checkpoint restores into a default session; its log stays empty
    // until the next transition, and the resulting default checkpoint validates.
    let gap_config = SessionConfig::new()
        .snapshot_history(0)
        .log_capacity(0)
        .undo_depth(2);
    let mut gap = config_session(7, gap_config);
    gap.invoke("bump", json!({})).unwrap();
    gap.invoke("bump", json!({})).unwrap();
    let gap_checkpoint = gap.export_checkpoint();
    assert!(gap_checkpoint.log.is_empty());
    assert_eq!(gap_checkpoint.snapshots.len(), 1);
    let mut wide = config_session(7, SessionConfig::default());
    wide.restore_checkpoint(gap_checkpoint).unwrap();
    assert!(wide.log().is_empty());
    // Exporting before the first post-restore transition must still yield a checkpoint
    // that validates and restores (empty log at a non-zero rev is a valid state).
    let empty_log = wide.export_checkpoint();
    assert_eq!(empty_log.config, SessionConfig::default());
    assert!(empty_log.log.is_empty());
    let mut empty_roundtrip = Session::from_checkpoint_with_principal_and_config(
        empty_log,
        Actor::test(),
        Principal::admin(),
        SessionConfig::default(),
        ConfigApp::init,
    )
    .unwrap();
    assert_eq!(empty_roundtrip.state_hash(), gap.state_hash());
    assert_eq!(empty_roundtrip.tree_json(), gap.tree_json());
    assert!(empty_roundtrip.log().is_empty());
    assert_eq!(
        empty_roundtrip.undo_depth(),
        2,
        "gap config kept its two undo frames"
    );
    empty_roundtrip.undo().unwrap();
    assert_eq!(empty_roundtrip.state()["config"]["count"], 1);
    wide.invoke("bump", json!({})).unwrap();
    assert_eq!(wide.log().len(), 1);
    assert_eq!(wide.log()[0].seq, 3);
    let wide_checkpoint = wide.export_checkpoint();
    assert_eq!(wide_checkpoint.config, SessionConfig::default());
    let mut verified = Session::from_checkpoint_with_principal_and_config(
        wide_checkpoint,
        Actor::test(),
        Principal::admin(),
        SessionConfig::default(),
        ConfigApp::init,
    )
    .unwrap();
    verified.undo().unwrap();
    assert_eq!(verified.state()["config"]["count"], 2);
}

#[test]
fn tampered_checkpoint_config_is_rejected_atomically() {
    let config = SessionConfig::new()
        .snapshot_history(4)
        .log_capacity(8)
        .undo_depth(3);
    let mut source = config_session(7, config.clone());
    for _ in 0..4 {
        source.invoke("bump", json!({})).unwrap();
    }
    let checkpoint = source.export_checkpoint();
    assert!(checkpoint.snapshots.len() > 1);
    assert!(!checkpoint.log.is_empty());
    assert!(!checkpoint.undo_stack.is_empty());

    let mut target = config_session(7, SessionConfig::default());
    target.invoke("bump", json!({ "by": 9 })).unwrap();
    let before_hash = target.state_hash().to_string();
    let before_rev = target.rev();
    let before_log = target.log().to_vec();
    let before_tree = target.tree_json();
    let before_undo = target.undo_depth();

    let mut cases: Vec<(&str, SessionConfig)> = vec![
        (
            "snapshot history above global limit",
            SessionConfig {
                snapshot_history: MAX_SNAPSHOT_HISTORY + 1,
                ..config.clone()
            },
        ),
        (
            "log capacity above global limit",
            SessionConfig {
                log_capacity: MAX_LOG_ENTRIES + 1,
                ..config.clone()
            },
        ),
        (
            "undo depth above global limit",
            SessionConfig {
                undo_depth: MAX_UNDO_ENTRIES + 1,
                ..config.clone()
            },
        ),
        (
            "log disabled but log present",
            SessionConfig {
                log_capacity: 0,
                ..config.clone()
            },
        ),
        (
            "snapshot history zero but snapshots present",
            SessionConfig {
                snapshot_history: 0,
                ..config.clone()
            },
        ),
        (
            "snapshot history below retained snapshots",
            SessionConfig {
                snapshot_history: 1,
                ..config.clone()
            },
        ),
        (
            "log capacity below retained entries",
            SessionConfig {
                log_capacity: 2,
                ..config.clone()
            },
        ),
        (
            "undo depth below retained frames",
            SessionConfig {
                undo_depth: 1,
                ..config.clone()
            },
        ),
    ];
    for (label, bad_config) in cases.drain(..) {
        let mut bad = checkpoint.clone();
        bad.config = bad_config;
        let error = target.restore_checkpoint(bad).unwrap_err();
        assert_eq!(
            error.code, "checkpoint/invalid",
            "{label}: {}",
            error.message
        );
        assert_eq!(target.state_hash(), before_hash, "{label}");
        assert_eq!(target.rev(), before_rev, "{label}");
        assert_eq!(target.log(), before_log.as_slice(), "{label}");
        assert_eq!(target.tree_json(), before_tree, "{label}");
        assert_eq!(target.undo_depth(), before_undo, "{label}");
    }
}

#[test]
fn launch_clamps_config_to_global_ceilings() {
    let clamped = SessionConfig::new()
        .snapshot_history(MAX_SNAPSHOT_HISTORY + 50)
        .log_capacity(MAX_LOG_ENTRIES + 50)
        .undo_depth(MAX_UNDO_ENTRIES + 50);
    let session = config_session(7, clamped);
    assert_eq!(
        session.config(),
        &SessionConfig {
            snapshot_history: MAX_SNAPSHOT_HISTORY,
            log_capacity: MAX_LOG_ENTRIES,
            undo_depth: MAX_UNDO_ENTRIES,
        }
    );
    let checkpoint = session.export_checkpoint();
    let mut restored = Session::from_checkpoint_with_principal_and_config(
        checkpoint,
        Actor::test(),
        Principal::admin(),
        SessionConfig::new(),
        ConfigApp::init,
    )
    .unwrap();
    restored.invoke("bump", json!({})).unwrap();
    assert_eq!(restored.rev(), 1);
}

#[test]
fn lightweight_preset_has_small_bounded_history() {
    let config = SessionConfig::lightweight();
    assert_eq!(config.snapshot_history, 8);
    assert_eq!(config.log_capacity, 256);
    assert_eq!(config.undo_depth, 16);
    let mut s = Session::launch_as_with_config(7, Actor::test(), config.clone(), ConfigApp::init);
    assert_eq!(s.config(), &config);
    for _ in 0..12 {
        s.invoke("bump", json!({})).unwrap();
    }
    assert_eq!(s.log().len(), 12);
    assert!(s.tree_at(5).is_some());
    assert!(s.tree_at(4).is_none());
    assert_eq!(s.undo_depth(), 12);
    for _ in 0..12 {
        s.invoke("bump", json!({})).unwrap();
    }
    assert_eq!(s.undo_depth(), 16);
    assert!(s.tree_at(s.rev() - 7).is_some());
    assert!(s.tree_at(s.rev() - 8).is_none());
}

#[test]
fn view_shared_reuses_cached_arc_and_skips_view_rebuilds() {
    let mut s = Session::launch_as(7, Actor::test(), |_| CachedApp::new());
    // Initial launch uses the shared tree too.
    let initial = s.tree_arc();
    assert_eq!(initial.root.label, "count:0");
    assert_eq!(s.app().view_calls.get(), 0);
    assert_eq!(s.app().shared_builds.get(), 1);
    assert!(Arc::ptr_eq(&initial, &s.tree_arc()));

    // A signal that only changes non-visual state reuses the same Arc and does not
    // call `view()` or build a new tree.
    let report = s.signal("noop", json!({})).unwrap();
    assert_eq!(report.rev, 1);
    assert_eq!(report.delta["added"], json!([]));
    assert_eq!(report.delta["removed"], json!([]));
    assert_eq!(report.delta["changed"], json!([]));
    let after_noop = s.tree_arc();
    assert!(Arc::ptr_eq(&initial, &after_noop));
    assert_eq!(s.app().view_calls.get(), 0);
    assert_eq!(s.app().shared_builds.get(), 1);
    assert_eq!(s.observe(None).unwrap()["changed"], json!([]));
    let before_noop_hash = s.state_hash().to_string();

    // An undoable change that affects the view builds one new Arc; history snapshots
    // share it cheaply with `tree_at_arc`.
    s.invoke("bump", json!({})).unwrap();
    assert_ne!(s.state_hash(), before_noop_hash);
    let after_bump = s.tree_arc();
    assert!(!Arc::ptr_eq(&initial, &after_bump));
    assert_eq!(after_bump.root.label, "count:1");
    assert!(Arc::ptr_eq(&after_bump, &s.tree_at_arc(2).unwrap()));
    assert!(Arc::ptr_eq(&initial, &s.tree_at_arc(1).unwrap()));
    assert!(Arc::ptr_eq(&initial, &s.tree_at_arc(0).unwrap()));
    assert_eq!(s.app().view_calls.get(), 0);
    assert_eq!(s.app().shared_builds.get(), 2);

    // Undo restores state and refreshes the shared tree.
    s.undo().unwrap();
    let after_undo = s.tree_arc();
    assert_eq!(after_undo.root.label, "count:0");
    assert_eq!(s.app().view_calls.get(), 0);
    assert_eq!(s.app().shared_builds.get(), 3);

    // `Box<dyn App>` forwards the optional contract as well.
    let boxed: Box<dyn App> = Box::new(CachedApp::new());
    let mut dynamic = Session::launch_as(7, Actor::test(), |_| boxed);
    let first = dynamic.tree_arc();
    dynamic.signal("noop", json!({})).unwrap();
    assert!(Arc::ptr_eq(&first, &dynamic.tree_arc()));

    // Sanity check helper tree diff remains available for custom incremental views.
    let delta = trel_runtime::diff::tree_diff(&tree("a"), &tree("b"));
    assert_eq!(delta["changed"], json!([]));
}
