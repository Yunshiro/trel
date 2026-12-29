use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct HistoryApp {
    count: i64,
    last_id: String,
    toast: Option<String>,
    show_untrusted: bool,
    last_signal: String,
    timer_seq: u64,
}

impl AppInit for HistoryApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self {
            count: 0,
            last_id: String::new(),
            toast: None,
            show_untrusted: false,
            last_signal: String::new(),
            timer_seq: 0,
        }
    }
}

impl App for HistoryApp {
    fn name(&self) -> &'static str {
        "History"
    }

    fn view(&self) -> SemanticTree {
        let mut children = vec![
            Node::new("count", Role::Text, "Count").value(self.count.to_string()),
            Node::new("button", Role::Button, "Bump").action(Action::Click),
            Node::new("last-id", Role::Text, "Last id").value(self.last_id.clone()),
        ];
        if let Some(toast) = &self.toast {
            children.push(Node::new("toast", Role::Toast, toast.clone()).action(Action::Click));
        }
        if self.show_untrusted {
            children.push(
                Node::new("untrusted", Role::Text, "Untrusted")
                    .origin(Origin::user_content("external")),
            );
        }
        SemanticTree::new(Node::new("app", Role::Window, "History").children(children))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "History",
            "state": {
                "count": self.count,
                "toast": self.toast,
                "last_signal": self.last_signal,
                "timer_seq": self.timer_seq,
            }
        })
    }

    fn state(&self) -> Value {
        json!({
            "history": {
                "count": self.count,
                "last_id": self.last_id,
                "toast": self.toast,
                "show_untrusted": self.show_untrusted,
                "last_signal": self.last_signal,
                "timer_seq": self.timer_seq,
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
        vec![
            IntentSpec::new("bump", "Bump", "Increment count and draw a fresh id.")
                .schema(json!({
                    "type": "object",
                    "properties": { "n": { "type": "integer", "default": 1 } },
                    "additionalProperties": false
                }))
                .undoable(true),
            IntentSpec::new(
                "bump_timer",
                "Bump with timer",
                "Bump and schedule a toast timer.",
            )
            .schema(json!({
                "type": "object",
                "properties": { "after": { "type": "integer", "default": 100 } },
                "additionalProperties": false
            }))
            .undoable(true),
            IntentSpec::new(
                "schedule",
                "Schedule",
                "Show toast and schedule a clear timer.",
            )
            .schema(json!({
                "type": "object",
                "properties": { "after": { "type": "integer", "default": 100 } },
                "additionalProperties": false
            }))
            .undoable(false),
            IntentSpec::new("signal", "Signal", "Emit a host signal effect.")
                .schema(json!({
                    "type": "object",
                    "properties": { "name": { "type": "string" } },
                    "additionalProperties": false
                }))
                .undoable(false),
            IntentSpec::new("loop", "Loop", "Emit a self-feeding signal effect.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .undoable(false),
            IntentSpec::new("chain", "Chain", "Emit a bounded signal chain.")
                .schema(json!({
                    "type": "object",
                    "properties": { "n": { "type": "integer", "minimum": 0 } },
                    "required": ["n"],
                    "additionalProperties": false
                }))
                .undoable(false),
            IntentSpec::new(
                "delta_chain",
                "Delta chain",
                "Emit a delta-carrying signal chain.",
            )
            .schema(json!({
                "type": "object",
                "properties": { "n": { "type": "integer", "minimum": 0 } },
                "required": ["n"],
                "additionalProperties": false
            }))
            .undoable(false),
            IntentSpec::new(
                "null_delta_chain",
                "Null delta chain",
                "Emit a signal after a non-object root delta.",
            )
            .schema(json!({ "type": "object", "additionalProperties": false }))
            .undoable(false),
            IntentSpec::new("reveal", "Reveal untrusted", "Show an untrusted node.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .undoable(true),
            IntentSpec::new("whoami", "Who am I", "Report principal and actor.")
                .schema(json!({ "type": "object", "additionalProperties": false })),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "bump" => {
                let n = input["n"].as_i64().unwrap_or(1);
                self.count += n;
                self.last_id = cx.new_uuid().to_string();
                Ok(TransitionOutcome::ok(json!({ "count": self.count }))
                    .with_delta(json!({ "count_delta": n }))
                    .undoable(true))
            }
            "bump_timer" => {
                let after = input["after"].as_u64().unwrap_or(100);
                self.count += 1;
                self.timer_seq += 1;
                self.toast = Some(format!("toast:{}", self.timer_seq));
                let name = format!("clear:{}", self.timer_seq);
                Ok(TransitionOutcome::ok(json!({ "count": self.count }))
                    .with_effect(Effect::Timer {
                        name,
                        after_ms: after,
                    })
                    .undoable(true))
            }
            "schedule" => {
                let after = input["after"].as_u64().unwrap_or(100);
                self.timer_seq += 1;
                self.toast = Some(format!("scheduled:{}", self.timer_seq));
                let name = format!("clear:{}", self.timer_seq);
                Ok(TransitionOutcome::ok(json!({ "timer": name }))
                    .with_effect(Effect::Notify {
                        level: NotifyLevel::Info,
                        message: "scheduled".into(),
                    })
                    .with_effect(Effect::Timer {
                        name,
                        after_ms: after,
                    }))
            }
            "signal" => {
                let name = input["name"].as_str().unwrap_or("ping").to_string();
                Ok(
                    TransitionOutcome::ok(json!({ "emitted": name })).with_effect(Effect::Signal {
                        name,
                        payload: json!({ "bump": 2 }),
                    }),
                )
            }
            "loop" => Ok(TransitionOutcome::ok(json!({ "loop": true })).with_effect(
                Effect::Signal {
                    name: "loop".into(),
                    payload: Value::Null,
                },
            )),
            "chain" => {
                let n = input["n"].as_u64().unwrap_or(0);
                Ok(
                    TransitionOutcome::ok(json!({ "chain": n })).with_effect(Effect::Signal {
                        name: "chain".into(),
                        payload: json!({ "n": n }),
                    }),
                )
            }
            "delta_chain" => {
                let n = input["n"].as_u64().unwrap_or(0);
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "delta_chain": n }))
                    .with_delta(json!({
                        "steps": ["root"],
                        "last_step": "root",
                        "root_only": true,
                        "changed": ["hijack"],
                    }))
                    .with_effect(Effect::Signal {
                        name: "delta_chain".into(),
                        payload: json!({ "n": n }),
                    }))
            }
            "null_delta_chain" => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "null_delta_chain": true }))
                    .with_delta(Value::Null)
                    .with_effect(Effect::Signal {
                        name: "mixed_delta".into(),
                        payload: json!({ "step": 0, "count": self.count }),
                    }))
            }
            "reveal" => {
                self.show_untrusted = true;
                Ok(TransitionOutcome::ok(json!({ "shown": true })).undoable(true))
            }
            "whoami" => Ok(TransitionOutcome::ok(json!({
                "principal": cx.principal().id(),
                "actor": cx.actor().as_str(),
                "can_schedule": cx.principal().has("schedule"),
            }))),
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
        match (node, action) {
            ("button", Action::Click) => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            ("toast", Action::Click) => {
                self.toast = None;
                Ok(TransitionOutcome::ok(json!({ "dismissed": true })))
            }
            _ => Err(UserError::action_not_allowed(node, action, &[])),
        }
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match event {
            HostEvent::TimerFired { name } => {
                if name.starts_with("clear:") {
                    self.toast = None;
                }
                Ok(TransitionOutcome::ok(json!({ "timer": name })))
            }
            HostEvent::Signal { name, payload } => {
                if name == "loop" {
                    return Ok(TransitionOutcome::unit().with_effect(Effect::Signal {
                        name: "loop".into(),
                        payload: Value::Null,
                    }));
                }
                if name == "chain" {
                    let remaining = payload["n"].as_u64().unwrap_or(0);
                    self.count += 1;
                    let mut outcome = TransitionOutcome::ok(json!({ "remaining": remaining }));
                    if remaining > 0 {
                        outcome = outcome.with_effect(Effect::Signal {
                            name: "chain".into(),
                            payload: json!({ "n": remaining - 1 }),
                        });
                    }
                    return Ok(outcome);
                }
                if name == "mixed_delta" {
                    let step = payload["step"].as_u64().unwrap_or(0);
                    self.count += 1;
                    let outcome = match step {
                        0 => TransitionOutcome::ok(json!({ "step": step }))
                            .with_delta(json!({
                                "rows_added": ["first"],
                                "rows_removed": ["gone"],
                                "last_step": 0,
                                "changed": ["hijack"],
                                "added": ["hijack"],
                                "removed": ["hijack"],
                            }))
                            .with_effect(Effect::Signal {
                                name: "mixed_delta".into(),
                                payload: json!({ "step": 1 }),
                            }),
                        1 => TransitionOutcome::ok(json!({ "step": step }))
                            .with_delta(json!(["not", "an", "object"]))
                            .with_effect(Effect::Signal {
                                name: "mixed_delta".into(),
                                payload: json!({ "step": 2 }),
                            }),
                        2 => TransitionOutcome::ok(json!({ "step": step }))
                            .with_delta(Value::Null)
                            .with_effect(Effect::Signal {
                                name: "mixed_delta".into(),
                                payload: json!({ "step": 3 }),
                            }),
                        _ => TransitionOutcome::ok(json!({ "step": step })).with_delta(json!({
                            "rows_added": ["second"],
                            "rows_removed": ["gone2"],
                            "last_step": 3,
                            "removed": ["hijack"],
                        })),
                    };
                    return Ok(outcome);
                }
                if name == "delta_chain" {
                    let remaining = payload["n"].as_u64().unwrap_or(0);
                    self.count += 1;
                    let mut outcome = TransitionOutcome::ok(json!({ "remaining": remaining }))
                        .with_delta(json!({
                            "steps": [remaining],
                            "last_step": remaining,
                            "changed": ["hijack"],
                            "added": ["hijack"],
                        }));
                    if remaining > 0 {
                        outcome = outcome.with_effect(Effect::Signal {
                            name: "delta_chain".into(),
                            payload: json!({ "n": remaining - 1 }),
                        });
                    }
                    return Ok(outcome);
                }
                self.last_signal = name;
                self.count += payload["bump"].as_i64().unwrap_or(0);
                Ok(TransitionOutcome::unit())
            }
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

fn history_session(principal: Principal) -> Session<HistoryApp> {
    Session::launch_with_principal(7, Actor::test(), principal, HistoryApp::init)
}

fn admin_session() -> Session<HistoryApp> {
    history_session(Principal::admin())
}

fn rich_script(s: &mut Session<HistoryApp>) {
    s.invoke("bump", json!({ "n": 2 })).unwrap();
    s.invoke("bump", json!({ "n": 1 })).unwrap();
    s.invoke("schedule", json!({ "after": 100 })).unwrap();
    s.mark_tainted("clipboard");
    s.invoke("reveal", json!({})).unwrap();
    s.invoke("signal", json!({ "name": "ping" })).unwrap();
    s.invoke("bump", json!({ "n": 4 })).unwrap();
    s.undo().unwrap();
}

fn assert_same_session(a: &Session<HistoryApp>, b: &Session<HistoryApp>) {
    assert_eq!(a.rev(), b.rev());
    assert_eq!(a.clock_ms(), b.clock_ms());
    assert_eq!(a.pending_timers(), b.pending_timers());
    assert_eq!(a.undo_depth(), b.undo_depth());
    assert_eq!(a.redo_depth(), b.redo_depth());
    assert_eq!(a.taint_sources(), b.taint_sources());
    assert_eq!(a.state_hash(), b.state_hash());
    assert_eq!(a.state(), b.state());
    assert_eq!(a.tree_json(), b.tree_json());
    assert_eq!(a.log(), b.log());
    assert_eq!(a.capabilities(), b.capabilities());
    assert_eq!(a.actor(), b.actor());
    assert_eq!(a.principal(), b.principal());
    assert_eq!(a.seed(), b.seed());
}

fn temp_file(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "trel-checkpoint-{tag}-{}-{nanos}.json",
        std::process::id()
    ))
}

#[test]
fn checkpoint_roundtrip_continues_identically_to_uninterrupted_session() {
    let mut original = admin_session();
    rich_script(&mut original);
    assert_eq!(original.taint_sources(), &["clipboard"]);
    assert_eq!(original.redo_depth(), 1);
    assert_eq!(original.pending_timers(), 1);
    assert!(original.state()["history"]["show_untrusted"] == true);

    let checkpoint = original.export_checkpoint();
    let json = serde_json::to_string(&checkpoint).unwrap();
    let decoded: SessionCheckpoint = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, checkpoint);
    let mut restored = Session::from_checkpoint_with_principal(
        decoded,
        Actor::test(),
        Principal::admin(),
        HistoryApp::init,
    )
    .unwrap();
    assert_same_session(&original, &restored);
    assert_eq!(
        restored.observe(Some(0)).unwrap(),
        original.observe(Some(0)).unwrap()
    );
    assert_eq!(
        restored.tree_at(0).map(|tree| tree.to_json()),
        original.tree_at(0).map(|tree| tree.to_json())
    );

    let script = |s: &mut Session<HistoryApp>| {
        s.redo().unwrap();
        s.invoke("bump", json!({ "n": 1 })).unwrap();
        let waited = s.wait().unwrap();
        assert_eq!(waited.steps, 1);
        s.signal("external", json!({ "bump": 5 })).unwrap();
        s.invoke("bump_timer", json!({ "after": 25 })).unwrap();
        s.undo().unwrap();
        s.redo().unwrap();
        s.wait().unwrap();
    };
    script(&mut original);
    script(&mut restored);

    assert_same_session(&original, &restored);
    assert_eq!(original.state()["history"]["count"], 16);
    assert_eq!(original.clock_ms(), 125);
    assert_eq!(original.redo_depth(), 0);
    assert!(original
        .log()
        .iter()
        .any(|entry| matches!(entry.command, CommandRecord::Redo { .. })));
    assert_eq!(original.log().last().unwrap().ts_ms, 125);
}

#[test]
fn checkpoint_file_api_and_compact_history_behavior() {
    let mut original = admin_session();
    rich_script(&mut original);
    let full_path = temp_file("full");
    let compact_path = temp_file("compact");
    original.save_checkpoint(&full_path).unwrap();
    original.save_checkpoint_compact(&compact_path).unwrap();

    let mut from_file = Session::from_checkpoint_file_with_principal(
        &full_path,
        Actor::test(),
        Principal::admin(),
        HistoryApp::init,
    )
    .unwrap();
    assert_same_session(&original, &from_file);
    assert_eq!(
        from_file.observe(Some(0)).unwrap(),
        original.observe(Some(0)).unwrap()
    );

    let compact = load_checkpoint(&compact_path).unwrap();
    assert_eq!(compact.snapshots.len(), 1);
    assert_eq!(compact.snapshots[0].rev, compact.rev);
    let mut from_compact = Session::from_checkpoint_with_principal(
        compact,
        Actor::test(),
        Principal::admin(),
        HistoryApp::init,
    )
    .unwrap();
    assert_eq!(from_compact.state_hash(), original.state_hash());
    assert_eq!(from_compact.tree_json(), original.tree_json());
    assert_eq!(from_compact.log(), original.log());
    assert_eq!(from_compact.redo_depth(), original.redo_depth());
    assert_eq!(
        from_compact.observe(Some(0)).unwrap_err().code,
        "validation/invalid"
    );
    assert_eq!(
        from_compact.observe(Some(from_compact.rev())).unwrap()["rev"],
        original.rev()
    );

    let steps = |s: &mut Session<HistoryApp>| {
        s.redo().unwrap();
        s.invoke("bump", json!({ "n": 3 })).unwrap();
        s.undo().unwrap();
        s.wait().unwrap();
    };
    steps(&mut from_file);
    steps(&mut from_compact);
    steps(&mut original);
    assert_same_session(&from_file, &original);
    assert_same_session(&from_compact, &original);

    let missing = temp_file("missing");
    assert_eq!(load_checkpoint(&missing).unwrap_err().code, "checkpoint/io");
    let bad_path = temp_file("bad");
    std::fs::write(&bad_path, "{not json").unwrap();
    assert_eq!(
        load_checkpoint(&bad_path).unwrap_err().code,
        "checkpoint/invalid"
    );
    let _ = std::fs::remove_file(&full_path);
    let _ = std::fs::remove_file(&compact_path);
    let _ = std::fs::remove_file(&bad_path);
}

#[test]
fn restore_checkpoint_is_atomic_and_validates_consistency() {
    let mut original = admin_session();
    rich_script(&mut original);
    let checkpoint = original.export_checkpoint();

    let mut target = admin_session();
    target.invoke("bump", json!({ "n": 9 })).unwrap();
    target.restore_checkpoint(checkpoint.clone()).unwrap();
    assert_same_session(&original, &target);

    let before_hash = target.state_hash().to_string();
    let before_rev = target.rev();
    let before_log = target.log().len();

    let mut wrong_version = checkpoint.clone();
    wrong_version.version = 99;
    let error = target.restore_checkpoint(wrong_version).unwrap_err();
    assert_eq!(error.code, "checkpoint/version");
    assert_eq!(error.details.as_ref().unwrap()["expected"], 1);
    assert_eq!(error.details.as_ref().unwrap()["actual"], 99);

    let mut wrong_hash = checkpoint.clone();
    wrong_hash.state_hash = "tampered".into();
    assert_eq!(
        target.restore_checkpoint(wrong_hash).unwrap_err().code,
        "checkpoint/invalid"
    );

    let mut wrong_app = checkpoint.clone();
    wrong_app.app["count"] = json!(999);
    assert_eq!(
        target.restore_checkpoint(wrong_app).unwrap_err().code,
        "checkpoint/invalid"
    );

    let mut wrong_tree = checkpoint.clone();
    wrong_tree.snapshots.last_mut().unwrap().tree.root.label = "Wrong".into();
    let error = target.restore_checkpoint(wrong_tree).unwrap_err();
    assert_eq!(error.code, "checkpoint/invalid");
    assert!(error.message.contains("semantic tree"));

    let mut wrong_caps = checkpoint.clone();
    wrong_caps.capabilities.pop();
    let error = target.restore_checkpoint(wrong_caps).unwrap_err();
    assert_eq!(error.code, "checkpoint/invalid");
    assert!(error.message.contains("capabilities"));

    let mut wrong_history = checkpoint.clone();
    wrong_history.snapshots[0].rev = 999;
    assert_eq!(
        target.restore_checkpoint(wrong_history).unwrap_err().code,
        "checkpoint/invalid"
    );

    let mut wrong_log = checkpoint.clone();
    wrong_log.log.swap(0, 1);
    assert_eq!(
        target.restore_checkpoint(wrong_log).unwrap_err().code,
        "checkpoint/invalid"
    );

    assert_eq!(target.state_hash(), before_hash);
    assert_eq!(target.rev(), before_rev);
    assert_eq!(target.log().len(), before_log);
}

#[test]
fn checkpoint_preserves_principal_actor_taint_and_capability_enforcement() {
    let principal = Principal::new("editor", ["bump", "whoami", "reveal"]);
    let mut restricted = history_session(principal.clone());
    restricted.invoke("bump", json!({ "n": 3 })).unwrap();
    restricted.mark_tainted("external-fetch");
    restricted.invoke("reveal", json!({})).unwrap();
    assert_eq!(
        restricted.invoke("schedule", json!({})).unwrap_err().code,
        "forbidden"
    );
    let checkpoint = restricted.export_checkpoint();

    let mut restored = Session::from_checkpoint_with_principal(
        checkpoint,
        Actor::test(),
        principal.clone(),
        HistoryApp::init,
    )
    .unwrap();
    assert_eq!(restored.principal(), restricted.principal());
    assert_eq!(restored.actor().as_str(), "test");
    assert_eq!(restored.taint_sources(), &["external-fetch"]);
    assert!(restored.is_tainted());
    let who = restored.invoke("whoami", json!({})).unwrap();
    assert_eq!(who.result["principal"], "editor");
    assert_eq!(who.result["actor"], "test");
    assert_eq!(who.result["can_schedule"], false);
    let error = restored.invoke("schedule", json!({})).unwrap_err();
    assert_eq!(error.code, "forbidden");
    assert_eq!(error.details.as_ref().unwrap()["capability"], "schedule");
    assert_eq!(restored.log().last().unwrap().actor.as_str(), "test");
}

#[test]
fn redo_stacks_snapshots_timers_and_taint_until_a_new_undoable_operation() {
    let mut s = admin_session();
    assert_eq!(s.redo().unwrap_err().code, "redo/empty");
    assert_eq!(s.undo().unwrap_err().code, "undo/empty");

    s.mark_tainted("before");
    s.invoke("bump", json!({ "n": 1 })).unwrap();
    s.invoke("bump", json!({ "n": 2 })).unwrap();
    assert_eq!(s.state()["history"]["count"], 3);
    s.mark_tainted("after");
    let first_id = s.state()["history"]["last_id"].clone();

    let undone = s.undo().unwrap();
    assert_eq!(undone.result, json!({ "undone": "bump" }));
    assert_eq!(s.state()["history"]["count"], 1);
    assert_eq!(s.redo_depth(), 1);
    assert_eq!(s.taint_sources(), &["before"]);
    assert_eq!(s.log().last().unwrap().command.label(), "undo:bump");
    assert!(!s.log().last().unwrap().undoable);

    let redone = s.redo().unwrap();
    assert_eq!(redone.result, json!({ "redone": "bump" }));
    assert_eq!(s.state()["history"]["count"], 3);
    assert_eq!(s.state()["history"]["last_id"], first_id);
    assert_eq!(s.redo_depth(), 0);
    assert_eq!(s.undo_depth(), 2);
    assert_eq!(s.taint_sources(), &["before", "after"]);
    assert_eq!(s.log().last().unwrap().command.label(), "redo:bump");
    assert!(!s.log().last().unwrap().undoable);

    // Undo after redo still works and captures the redo-created state again.
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(s.state()["history"]["count"], 0);
    assert_eq!(s.redo_depth(), 2);
    assert_eq!(s.taint_sources(), &["before"]);
    s.redo().unwrap();
    assert_eq!(s.state()["history"]["count"], 1);
    s.redo().unwrap();
    assert_eq!(s.state()["history"]["count"], 3);
    assert_eq!(s.taint_sources(), &["before", "after"]);

    // A new undoable operation clears redo.
    s.undo().unwrap();
    assert_eq!(s.redo_depth(), 1);
    s.invoke("bump", json!({ "n": 5 })).unwrap();
    assert_eq!(s.redo_depth(), 0);
    assert_eq!(s.redo().unwrap_err().code, "redo/empty");
    assert_eq!(s.state()["history"]["count"], 6);

    // Non-undoable signal transitions do not clear redo; a new undoable one does.
    s.undo().unwrap();
    assert_eq!(s.redo_depth(), 1);
    s.signal("external", json!({ "bump": 1 })).unwrap();
    assert_eq!(s.redo_depth(), 1);
    assert_eq!(s.state()["history"]["count"], 2);
    s.redo().unwrap();
    assert_eq!(s.state()["history"]["count"], 6);
}

#[test]
fn undo_and_redo_restore_pending_timers_and_taint() {
    let mut s = admin_session();
    assert_eq!(s.pending_timers(), 0);
    s.invoke("bump_timer", json!({ "after": 50 })).unwrap();
    assert_eq!(s.pending_timers(), 1);
    assert_eq!(s.state()["history"]["count"], 1);
    let timer_rev = s.rev();
    assert!(s.tree().find("toast").is_some());

    s.mark_tainted("while-visible");
    s.undo().unwrap();
    assert_eq!(s.pending_timers(), 0);
    assert_eq!(s.state()["history"]["count"], 0);
    assert!(s.tree().find("toast").is_none());
    assert!(!s.is_tainted());
    assert_eq!(s.redo_depth(), 1);
    assert!(s.tree_at(timer_rev).is_some());

    s.redo().unwrap();
    assert_eq!(s.pending_timers(), 1);
    assert_eq!(s.state()["history"]["count"], 1);
    assert!(s.tree().find("toast").is_some());
    assert_eq!(s.undo_depth(), 1);
    assert_eq!(s.log().last().unwrap().command.label(), "redo:bump_timer");

    let waited = s.wait().unwrap();
    assert_eq!(waited.steps, 1);
    assert_eq!(s.clock_ms(), 50);
    assert!(s.tree().find("toast").is_none());
}

#[test]
fn host_signal_effect_is_relayed_with_log_rev_and_merged_delta() {
    let mut s = admin_session();
    let report = s.invoke("signal", json!({ "name": "ping" })).unwrap();
    assert_eq!(report.result, json!({ "emitted": "ping" }));
    assert_eq!(report.rev, 2);
    assert_eq!(s.rev(), 2);
    assert_eq!(s.log().len(), 2);
    assert_eq!(s.state()["history"]["count"], 2);
    assert_eq!(s.state()["history"]["last_signal"], "ping");
    assert!(report.delta["changed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|id| id == "count"));
    assert_eq!(report.effects.len(), 1);
    assert_eq!(report.effects[0].status, "dispatched");
    assert_eq!(
        report.effects[0].effect,
        Effect::Signal {
            name: "ping".into(),
            payload: json!({ "bump": 2 })
        }
    );

    let first = &s.log()[0];
    assert_eq!(first.rev, 1);
    assert_eq!(first.command.label(), "signal");
    let second = &s.log()[1];
    assert_eq!(second.rev, 2);
    assert_eq!(second.command.label(), "signal:ping");
    assert_eq!(
        second.command,
        CommandRecord::Signal {
            name: "ping".into(),
            payload: json!({ "bump": 2 })
        }
    );
    assert_eq!(second.result, json!({}));

    let observed = s.observe(Some(0)).unwrap();
    assert_eq!(observed["rev"], 2);
    assert!(observed["changed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|id| id == "count"));

    // Signal transitions are deterministic and logged; the same script replays identically.
    let mut other = admin_session();
    other.invoke("signal", json!({ "name": "ping" })).unwrap();
    assert_same_session(&s, &other);
}

#[test]
fn external_signals_are_validated_logged_and_not_undoable() {
    let mut s = admin_session();
    for (name, payload) in [("empty", ""), ("space", "a b"), ("newline", "a\nb")] {
        let error = s.signal(payload, json!({})).unwrap_err();
        assert_eq!(error.code, "input/invalid", "{name}");
        assert_eq!(error.field.as_deref(), Some("name"));
    }
    let too_long = "x".repeat(MAX_SIGNAL_NAME_LEN + 1);
    let error = s.signal(&too_long, json!({})).unwrap_err();
    assert_eq!(error.code, "input/invalid");
    let longest = "x".repeat(MAX_SIGNAL_NAME_LEN);
    assert_eq!(s.rev(), 0);
    assert!(s.log().is_empty());

    let report = s.signal("host.ready", json!({ "bump": 4 })).unwrap();
    assert_eq!(report.rev, 1);
    assert_eq!(s.state()["history"]["count"], 4);
    assert_eq!(s.state()["history"]["last_signal"], "host.ready");
    assert_eq!(s.log().len(), 1);
    assert_eq!(s.log()[0].command.label(), "signal:host.ready");
    assert!(!s.log()[0].undoable);
    assert_eq!(s.undo().unwrap_err().code, "undo/empty");

    let report = s.signal(&longest, json!({})).unwrap();
    assert_eq!(report.rev, 2);
    assert_eq!(s.state()["history"]["last_signal"], longest);
}

#[test]
fn signal_loops_are_bounded_and_rolled_back_atomically() {
    let mut s = admin_session();
    s.mark_tainted("keep");
    s.invoke("bump", json!({ "n": 3 })).unwrap();
    s.invoke("bump_timer", json!({ "after": 10 })).unwrap();
    let before_hash = s.state_hash().to_string();
    let before_rev = s.rev();
    let before_tree = s.tree_json();
    let before_log = s.log().to_vec();
    let before_timers = s.pending_timers();
    let before_undo = s.undo_depth();

    let error = s.invoke("loop", json!({})).unwrap_err();
    assert_eq!(error.code, "runtime/signal-loop");
    assert_eq!(error.details.as_ref().unwrap()["limit"], MAX_SIGNAL_HOPS);
    assert_eq!(error.details.as_ref().unwrap()["signal"], "loop");
    assert_eq!(s.state_hash(), before_hash);
    assert_eq!(s.rev(), before_rev);
    assert_eq!(s.tree_json(), before_tree);
    assert_eq!(s.log(), before_log.as_slice());
    assert_eq!(s.pending_timers(), before_timers);
    assert_eq!(s.undo_depth(), before_undo);
    assert!(s.is_tainted());

    // Explicit host signals obey the same loop guard and rollback.
    let error = s.signal("loop", Value::Null).unwrap_err();
    assert_eq!(error.code, "runtime/signal-loop");
    assert_eq!(s.state_hash(), before_hash);
    assert_eq!(s.rev(), before_rev);
    assert_eq!(s.log(), before_log.as_slice());

    // The session remains usable after a rolled-back chain.
    s.invoke("bump", json!({ "n": 1 })).unwrap();
    assert_eq!(s.state()["history"]["count"], 5);

    // Exactly MAX_SIGNAL_HOPS feedback deliveries succeed; one more fails and rolls back.
    let mut bounded = admin_session();
    let report = bounded
        .invoke("chain", json!({ "n": MAX_SIGNAL_HOPS as u64 - 1 }))
        .unwrap();
    assert_eq!(report.rev, 1 + MAX_SIGNAL_HOPS as u64);
    assert_eq!(bounded.log().len(), 1 + MAX_SIGNAL_HOPS);
    assert_eq!(bounded.state()["history"]["count"], MAX_SIGNAL_HOPS as i64);
    assert_eq!(bounded.log()[1].command.label(), "signal:chain");

    let mut too_many = admin_session();
    let error = too_many
        .invoke("chain", json!({ "n": MAX_SIGNAL_HOPS as u64 }))
        .unwrap_err();
    assert_eq!(error.code, "runtime/signal-loop");
    assert_eq!(too_many.rev(), 0);
    assert!(too_many.log().is_empty());
    assert_eq!(too_many.state()["history"]["count"], 0);
}

#[test]
fn signal_effect_rejects_invalid_names_before_committing() {
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct BadSignalApp {
        count: i64,
    }
    impl App for BadSignalApp {
        fn name(&self) -> &'static str {
            "BadSignal"
        }
        fn view(&self) -> SemanticTree {
            SemanticTree::new(Node::new("app", Role::Window, "BadSignal"))
        }
        fn describe(&self) -> Value {
            json!({ "screen": "BadSignal", "state": { "count": self.count } })
        }
        fn state(&self) -> Value {
            json!({ "bad": { "count": self.count } })
        }
        fn snapshot(&self) -> Value {
            json!({ "count": self.count })
        }
        fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
            self.count = snapshot["count"].as_i64().unwrap_or(0);
            Ok(())
        }
        fn capabilities(&self) -> Vec<IntentSpec> {
            vec![
                IntentSpec::new("emit", "Emit", "Emit an invalid signal name.")
                    .schema(json!({ "type": "object" })),
            ]
        }
        fn invoke(
            &mut self,
            intent: &str,
            _input: Value,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            if intent == "emit" {
                self.count += 1;
                Ok(
                    TransitionOutcome::ok(json!({ "count": self.count })).with_effect(
                        Effect::Signal {
                            name: "bad name".into(),
                            payload: Value::Null,
                        },
                    ),
                )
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

    let mut s = Session::launch_as(7, Actor::test(), |_| BadSignalApp { count: 0 });
    let error = s.invoke("emit", json!({})).unwrap_err();
    assert_eq!(error.code, "input/invalid");
    assert_eq!(error.field.as_deref(), Some("name"));
    assert_eq!(s.state()["bad"]["count"], 0);
    assert_eq!(s.rev(), 0);
    assert!(s.log().is_empty());
}

#[test]
fn forged_checkpoint_cannot_escalate_identity_or_clear_taint() {
    let mut original = admin_session();
    rich_script(&mut original);
    assert_eq!(original.taint_sources(), &["clipboard"]);
    assert_eq!(original.pending_timers(), 1);
    assert_eq!(original.redo_depth(), 1);

    let mut forged = original.export_checkpoint();
    forged.principal = Principal::new("root", ["*", "schedule"]);
    forged.actor = Actor::agent();
    forged.taint.clear();
    for frame in forged
        .undo_stack
        .iter_mut()
        .chain(forged.redo_stack.iter_mut())
    {
        frame.taint.clear();
    }

    let restricted_principal = Principal::new("editor", ["bump"]);
    let mut restricted = Session::launch_with_principal(
        7,
        Actor::user(),
        restricted_principal.clone(),
        HistoryApp::init,
    );
    restricted.mark_tainted("session-secret");
    restricted.restore_checkpoint(forged).unwrap();

    assert_eq!(restricted.principal(), &restricted_principal);
    assert_eq!(restricted.principal().id(), "editor");
    assert!(!restricted.principal().has("schedule"));
    assert_eq!(restricted.actor().as_str(), "user");
    assert_eq!(restricted.taint_sources(), &["session-secret"]);
    assert_eq!(restricted.rev(), original.rev());
    assert_eq!(restricted.state_hash(), original.state_hash());

    let denied = restricted.invoke("schedule", json!({})).unwrap_err();
    assert_eq!(denied.code, "forbidden");
    assert_eq!(denied.details.as_ref().unwrap()["principal"], "editor");
    assert_eq!(restricted.principal(), &restricted_principal);

    // Undoing a checkpoint frame may not clear taint that existed before restore.
    restricted.undo().unwrap();
    assert!(restricted
        .taint_sources()
        .iter()
        .any(|source| source == "session-secret"));
    assert!(restricted.invoke("bump", json!({ "n": 1 })).is_ok());

    // Unmodified checkpoint taint is merged with pre-existing session taint.
    let mut merged =
        Session::launch_with_principal(7, Actor::user(), restricted_principal, HistoryApp::init);
    merged.mark_tainted("session-secret");
    merged
        .restore_checkpoint(original.export_checkpoint())
        .unwrap();
    assert_eq!(
        merged.taint_sources(),
        &["session-secret".to_string(), "clipboard".to_string()]
    );
    assert_eq!(merged.actor().as_str(), "user");
    merged.undo().unwrap();
    assert!(merged
        .taint_sources()
        .iter()
        .any(|source| source == "session-secret"));
}

#[test]
fn forged_checkpoint_rejects_malformed_frames_timers_log_and_snapshots() {
    let mut original = admin_session();
    rich_script(&mut original);
    let checkpoint = original.export_checkpoint();
    assert!(!checkpoint.timers.is_empty());
    assert!(!checkpoint.undo_stack.is_empty());
    assert!(checkpoint.log.iter().any(|entry| !entry.effects.is_empty()));

    let mut target = admin_session();
    target.invoke("bump", json!({ "n": 9 })).unwrap();
    let before_hash = target.state_hash().to_string();
    let before_rev = target.rev();
    let before_clock = target.clock_ms();
    let before_log = target.log().to_vec();
    let before_state = target.state();
    let before_tree = target.tree_json();
    let before_timers = target.pending_timers();
    let before_undo = target.undo_depth();
    let before_redo = target.redo_depth();
    let before_taint = target.taint_sources().to_vec();
    let before_actor = target.actor().clone();
    let before_principal = target.principal().clone();

    let mut cases: Vec<(&str, SessionCheckpoint)> = Vec::new();
    {
        let mut bad = checkpoint.clone();
        bad.undo_stack[0].label.clear();
        cases.push(("empty undo frame label", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.undo_stack[0].timers.push(TimerEntry {
            fire_at: 10,
            order: bad.next_timer_order,
            name: "forged".into(),
        });
        cases.push(("out-of-range frame timer", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.undo_stack[0].timers.push(TimerEntry {
            fire_at: 10,
            order: 1,
            name: "dup-a".into(),
        });
        bad.undo_stack[0].timers.push(TimerEntry {
            fire_at: 20,
            order: 1,
            name: "dup-b".into(),
        });
        cases.push(("duplicate frame timer order", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.undo_stack[0].snapshot = json!({ "count": "not-a-number" });
        cases.push(("unrestorable undo frame snapshot", bad));
    }
    {
        let mut bad = checkpoint.clone();
        let duplicate = bad.timers[0].clone();
        bad.timers.push(duplicate);
        cases.push(("duplicate pending timer", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.timers[0].order = bad.next_timer_order;
        cases.push(("out-of-range pending timer", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.log
            .iter_mut()
            .flat_map(|entry| entry.effects.iter_mut())
            .next()
            .unwrap()
            .status = "bogus".into();
        cases.push(("effect status mismatch", bad));
    }
    {
        let mut bad = checkpoint.clone();
        let next = bad.next_effect_seq;
        bad.log
            .iter_mut()
            .flat_map(|entry| entry.effects.iter_mut())
            .next()
            .unwrap()
            .id = format!("ef-{next}");
        cases.push(("out-of-range effect id", bad));
    }
    {
        let mut bad = checkpoint.clone();
        let hash = "0000000000000000".to_string();
        bad.log.last_mut().unwrap().state_hash = hash;
        cases.push(("log state hash mismatch", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.log.last_mut().unwrap().ts_ms = bad.clock_ms + 1;
        cases.push(("log timestamp ahead of clock", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.log.pop();
        cases.push(("log missing current rev", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.snapshots.remove(1);
        cases.push(("non-contiguous snapshot history", bad));
    }
    {
        let mut bad = checkpoint.clone();
        let repeated = bad.undo_stack[0].clone();
        while bad.undo_stack.len() <= MAX_UNDO_ENTRIES {
            bad.undo_stack.push(repeated.clone());
        }
        cases.push(("undo stack exceeds bound", bad));
    }

    for (label, bad) in cases {
        let error = target.restore_checkpoint(bad).unwrap_err();
        assert_eq!(
            error.code, "checkpoint/invalid",
            "{label}: {}",
            error.message
        );
        assert_eq!(target.state_hash(), before_hash, "{label}");
        assert_eq!(target.rev(), before_rev, "{label}");
        assert_eq!(target.clock_ms(), before_clock, "{label}");
        assert_eq!(target.log(), before_log.as_slice(), "{label}");
        assert_eq!(target.state(), before_state, "{label}");
        assert_eq!(target.tree_json(), before_tree, "{label}");
        assert_eq!(target.pending_timers(), before_timers, "{label}");
        assert_eq!(target.undo_depth(), before_undo, "{label}");
        assert_eq!(target.redo_depth(), before_redo, "{label}");
        assert_eq!(target.taint_sources(), before_taint.as_slice(), "{label}");
        assert_eq!(target.actor(), &before_actor, "{label}");
        assert_eq!(target.principal(), &before_principal, "{label}");
    }
}

#[test]
fn from_checkpoint_defaults_ignore_file_claimed_capabilities() {
    let mut original = admin_session();
    original.invoke("bump", json!({ "n": 2 })).unwrap();
    let checkpoint = original.export_checkpoint();

    let mut safe = Session::from_checkpoint(checkpoint.clone(), HistoryApp::init).unwrap();
    assert_eq!(safe.principal().id(), "checkpoint");
    assert!(!safe.principal().has("bump"));
    assert!(!safe.principal().has("*"));
    assert_eq!(safe.actor().as_str(), "agent");
    assert_eq!(safe.state()["history"]["count"], 2);
    assert_eq!(safe.state_hash(), original.state_hash());
    assert_eq!(
        safe.invoke("bump", json!({ "n": 1 })).unwrap_err().code,
        "forbidden"
    );

    let path = temp_file("safe-default");
    original.save_checkpoint(&path).unwrap();
    let mut from_file = Session::from_checkpoint_file(&path, HistoryApp::init).unwrap();
    assert_eq!(from_file.principal().id(), "checkpoint");
    assert_eq!(from_file.actor().as_str(), "agent");
    assert_eq!(
        from_file
            .invoke("bump", json!({ "n": 1 }))
            .unwrap_err()
            .code,
        "forbidden"
    );

    let mut explicit = Session::from_checkpoint_with_principal(
        checkpoint.clone(),
        Actor::test(),
        Principal::new("editor", ["bump"]),
        HistoryApp::init,
    )
    .unwrap();
    assert_eq!(explicit.principal().id(), "editor");
    assert_eq!(explicit.actor().as_str(), "test");
    assert_eq!(
        explicit.invoke("bump", json!({ "n": 1 })).unwrap().result["count"],
        3
    );
    assert_eq!(
        explicit.invoke("schedule", json!({})).unwrap_err().code,
        "forbidden"
    );

    let mut as_admin =
        Session::from_checkpoint_as(checkpoint, Actor::user(), HistoryApp::init).unwrap();
    assert_eq!(as_admin.actor().as_str(), "user");
    assert!(as_admin.invoke("schedule", json!({ "after": 1 })).is_ok());

    let _ = std::fs::remove_file(&path);
}

#[test]
fn signal_chain_merges_all_handler_domain_deltas() {
    let mut s = admin_session();
    let report = s.invoke("delta_chain", json!({ "n": 2 })).unwrap();
    assert_eq!(report.rev, 4);
    assert_eq!(s.rev(), 4);
    assert_eq!(s.state()["history"]["count"], 4);
    assert_eq!(report.result, json!({ "delta_chain": 2 }));
    assert_eq!(report.delta["steps"], json!(["root", 2, 1, 0]));
    assert_eq!(report.delta["last_step"], json!(0));
    assert_eq!(report.delta["root_only"], json!(true));

    // Domain deltas can never overwrite runtime-owned tree diff keys.
    let changed = report.delta["changed"].as_array().unwrap();
    assert!(changed.iter().any(|id| id == "count"));
    assert!(!changed.iter().any(|id| id == "hijack"));
    let added = report.delta["added"].as_array().unwrap();
    assert!(!added.iter().any(|id| id == "hijack"));

    let observed = s.observe(Some(0)).unwrap();
    assert_eq!(observed["rev"], 4);
    assert!(observed["changed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|id| id == "count"));
}

#[test]
fn signal_chain_skips_non_object_deltas_and_keeps_object_deltas() {
    let mut s = admin_session();
    let report = s.invoke("null_delta_chain", json!({})).unwrap();
    assert_eq!(report.rev, 5);
    assert_eq!(s.rev(), 5);
    assert_eq!(s.state()["history"]["count"], 5);
    assert_eq!(report.result, json!({ "null_delta_chain": true }));

    // The root delta was `null` and intermediate hops returned arrays/`null`; only the
    // object deltas merge, with arrays appending in hop order and later scalars winning.
    assert_eq!(report.delta["rows_added"], json!(["first", "second"]));
    assert_eq!(report.delta["rows_removed"], json!(["gone", "gone2"]));
    assert_eq!(report.delta["last_step"], json!(3));

    // Runtime tree keys are never overwritten by handler deltas.
    let changed = report.delta["changed"].as_array().unwrap();
    assert!(changed.iter().any(|id| id == "count"));
    assert!(!changed.iter().any(|id| id == "hijack"));
    let added = report.delta["added"].as_array().unwrap();
    assert!(!added.iter().any(|id| id == "hijack"));
    let removed = report.delta["removed"].as_array().unwrap();
    assert!(!removed.iter().any(|id| id == "hijack"));
}
