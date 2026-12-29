use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BatchApp {
    text: String,
    rows: Vec<String>,
    steps: Vec<String>,
    ticks: u64,
    last_id: String,
    untrusted: bool,
}

impl AppInit for BatchApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self {
            text: String::new(),
            rows: Vec::new(),
            steps: Vec::new(),
            ticks: 0,
            last_id: String::new(),
            untrusted: false,
        }
    }
}

impl App for BatchApp {
    fn name(&self) -> &'static str {
        "Batch"
    }

    fn view(&self) -> SemanticTree {
        let mut children = vec![
            Node::new("text", Role::Text, "Text").value(self.text.clone()),
            Node::new("ticks", Role::Text, "Ticks").value(self.ticks.to_string()),
        ];
        if self.untrusted {
            children.push(
                Node::new("untrusted", Role::Text, "Untrusted")
                    .origin(Origin::user_content("external:stream")),
            );
        }
        for (index, row) in self.rows.iter().enumerate() {
            children.push(Node::new(format!("row/{index}"), Role::Row, row.clone()));
        }
        SemanticTree::new(Node::new("app", Role::Window, "Batch").children(children))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Batch",
            "state": {
                "text": self.text,
                "rows": self.rows.len(),
                "steps": self.steps.len(),
                "ticks": self.ticks,
                "untrusted": self.untrusted,
            }
        })
    }

    fn state(&self) -> Value {
        json!({
            "batch": {
                "text": self.text,
                "rows": self.rows,
                "steps": self.steps,
                "ticks": self.ticks,
                "last_id": self.last_id,
                "untrusted": self.untrusted,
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
            IntentSpec::new("push", "Push", "Add a row.")
                .schema(json!({
                    "type": "object",
                    "properties": { "text": { "type": "string", "default": "row" } },
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("guarded", "Guarded", "Requires records.write.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .risk(Risk::Write)
                .capability("records.write")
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
            "push" => {
                let text = input["text"].as_str().unwrap_or("row").to_string();
                self.text.push_str(&text);
                self.rows.push(text.clone());
                self.steps.push("push".into());
                Ok(TransitionOutcome::ok(json!({ "rows": self.rows.len() }))
                    .with_delta(json!({ "rows_added": [text] }))
                    .undoable(true))
            }
            "guarded" => Ok(TransitionOutcome::ok(json!({})).undoable(true)),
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

    fn on_event(&mut self, event: HostEvent, cx: &mut Ctx) -> Result<TransitionOutcome, UserError> {
        match event {
            HostEvent::Signal { name, payload } => match name.as_str() {
                "token" => {
                    let piece = payload["text"].as_str().unwrap_or_default().to_string();
                    self.text.push_str(&piece);
                    self.steps.push("token".into());
                    Ok(
                        TransitionOutcome::ok(json!({ "text": self.text.clone() })).with_delta(
                            json!({
                                "tokens": [piece],
                                "last": piece,
                                "added": ["hijack"],
                                "removed": ["hijack"],
                                "changed": ["hijack"],
                            }),
                        ),
                    )
                }
                "uuid" => {
                    let id = cx.new_uuid().to_string();
                    self.last_id = id.clone();
                    self.steps.push("uuid".into());
                    Ok(TransitionOutcome::unit().with_delta(json!({ "ids": [id] })))
                }
                "whoami" => {
                    self.steps
                        .push(format!("{}:{}", cx.principal().id(), cx.actor().as_str()));
                    Ok(TransitionOutcome::unit())
                }
                "array_delta" => {
                    self.steps.push("array_delta".into());
                    Ok(TransitionOutcome::unit().with_delta(json!(["non-object-delta"])))
                }
                "timer" => {
                    self.steps.push("timer".into());
                    Ok(TransitionOutcome::unit().with_effect(Effect::Timer {
                        name: "tick".into(),
                        after_ms: 50,
                    }))
                }
                "fail" => {
                    self.text.push_str("corrupt");
                    self.rows.push("corrupt".into());
                    self.steps.push("fail".into());
                    Err(UserError::new("test/fail", "batch failure"))
                }
                "bad_signal" => {
                    self.steps.push("bad_signal".into());
                    Ok(TransitionOutcome::unit().with_effect(Effect::Signal {
                        name: "bad name".into(),
                        payload: Value::Null,
                    }))
                }
                "loop" => {
                    self.steps.push("loop".into());
                    Ok(TransitionOutcome::unit().with_effect(Effect::Signal {
                        name: "loop".into(),
                        payload: json!({}),
                    }))
                }
                "chain" => {
                    let n = payload["n"].as_i64().unwrap_or(0);
                    self.steps.push(format!("chain:{n}"));
                    let outcome = TransitionOutcome::unit();
                    Ok(if n > 0 {
                        outcome.with_effect(Effect::Signal {
                            name: "chain".into(),
                            payload: json!({ "n": n - 1 }),
                        })
                    } else {
                        outcome
                    })
                }
                "untrusted" => {
                    self.untrusted = true;
                    self.steps.push("untrusted".into());
                    Ok(TransitionOutcome::unit().with_delta(json!({ "markers": ["untrusted"] })))
                }
                _ => {
                    self.steps.push(format!("signal:{name}"));
                    Ok(TransitionOutcome::unit())
                }
            },
            HostEvent::TimerFired { name } => {
                self.ticks += 1;
                self.steps.push(format!("tick:{name}"));
                Ok(TransitionOutcome::unit())
            }
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

fn batch_session(seed: u64, config: SessionConfig) -> Session<BatchApp> {
    Session::launch_as_with_config(seed, Actor::test(), config, BatchApp::init)
}

fn token(text: &str) -> SignalEvent {
    SignalEvent::new("token", json!({ "text": text }))
}

#[test]
fn signal_batch_applies_events_in_order_with_one_commit() {
    let mut s = batch_session(7, SessionConfig::default());
    let report = s
        .signal_batch(vec![
            token("he"),
            SignalEvent::new("array_delta", json!({})),
            token("llo"),
            SignalEvent::new("chain", json!({ "n": 2 })),
            token("!"),
        ])
        .unwrap();
    assert_eq!(report.result, json!({ "applied": 5 }));
    assert_eq!(report.rev, 1);
    assert_eq!(s.rev(), 1);
    assert_eq!(s.state()["batch"]["text"], "hello!");
    assert_eq!(
        s.state()["batch"]["steps"],
        json!([
            "token",
            "array_delta",
            "token",
            "chain:2",
            "chain:1",
            "chain:0",
            "token"
        ])
    );

    // Domain deltas merge with signal-chain rules and never overwrite tree-owned keys.
    assert_eq!(report.delta["tokens"], json!(["he", "llo", "!"]));
    assert_eq!(report.delta["last"], "!");
    assert_eq!(report.delta["changed"], json!(["text"]));
    assert_eq!(report.delta["added"], json!([]));
    assert_eq!(report.delta["removed"], json!([]));
    for key in ["added", "removed", "changed"] {
        assert!(!report.delta[key]
            .as_array()
            .unwrap()
            .iter()
            .any(|value| value == "hijack"));
    }

    // One log entry, one snapshot transition, chained feedback effects recorded in order.
    assert_eq!(s.log().len(), 1);
    let entry = &s.log()[0];
    assert_eq!(entry.seq, 1);
    assert_eq!(entry.result, json!({ "applied": 5 }));
    assert!(!entry.undoable);
    match &entry.command {
        CommandRecord::SignalBatch { events } => {
            assert_eq!(events.len(), 5);
            assert_eq!(events[0], token("he"));
            assert_eq!(events[4], token("!"));
        }
        other => panic!("unexpected command: {other:?}"),
    }
    assert_eq!(entry.command.label(), "signal_batch:5");
    assert_eq!(entry.effects.len(), 2);
    assert_eq!(entry.effects[0].id, "ef-1");
    assert_eq!(entry.effects[1].id, "ef-2");
    assert!(entry.effects.iter().all(|effect| {
        matches!(effect.effect, Effect::Signal { .. }) && effect.status == "dispatched"
    }));
    assert_eq!(report.effects, entry.effects);

    // Observations see the single transition and every retained revision.
    assert_eq!(
        s.tree_at(0).unwrap().find("text").unwrap().value.as_deref(),
        Some("")
    );
    assert_eq!(
        s.tree_at(1).unwrap().find("text").unwrap().value.as_deref(),
        Some("hello!")
    );
    let since_zero = s.observe(Some(0)).unwrap();
    assert_eq!(since_zero["rev"], 1);
    assert_eq!(since_zero["changed"], json!(["text"]));
    let previous = s.observe(None).unwrap();
    assert_eq!(previous["rev"], 1);
    assert_eq!(previous["changed"], json!(["text"]));
    assert_eq!(s.observe(Some(1)).unwrap()["changed"], json!([]));

    // A second batch gets the next revision/effect ids.
    let second = s
        .signal_batch(vec![SignalEvent::new("chain", json!({ "n": 1 }))])
        .unwrap();
    assert_eq!(second.rev, 2);
    assert_eq!(second.effects[0].id, "ef-3");
    assert_eq!(s.log().len(), 2);
    assert_eq!(s.log()[1].command.label(), "signal_batch:1");
}

#[test]
fn signal_batch_schedules_timers_and_effect_ids_in_order() {
    let mut s = batch_session(7, SessionConfig::default());
    let first = s
        .signal_batch(vec![SignalEvent::new("timer", json!({})), token("x")])
        .unwrap();
    assert_eq!(first.effects.len(), 1);
    assert_eq!(first.effects[0].id, "ef-1");
    assert_eq!(first.effects[0].status, "scheduled");
    assert_eq!(s.pending_timers(), 1);

    let second = s
        .signal_batch(vec![SignalEvent::new("timer", json!({}))])
        .unwrap();
    assert_eq!(second.effects[0].id, "ef-2");
    assert_eq!(s.pending_timers(), 2);

    let waited = s.wait().unwrap();
    assert_eq!(waited.steps, 2);
    assert_eq!(waited.advanced_ms, 50);
    assert_eq!(s.clock_ms(), 50);
    assert_eq!(s.state()["batch"]["ticks"], 2);
    assert_eq!(s.rev(), 4);
    assert_eq!(s.log().len(), 4);
    assert_eq!(s.log()[2].command.label(), "timer:tick");
    assert_eq!(s.log()[3].command.label(), "timer:tick");
}

#[test]
fn signal_batch_rejects_empty_oversized_and_invalid_input_atomically() {
    let mut s = batch_session(7, SessionConfig::default());
    s.invoke("push", json!({ "text": "base" })).unwrap();
    let before_hash = s.state_hash().to_string();
    let before_rev = s.rev();
    let before_tree = s.tree_json();
    let before_log = s.log().to_vec();

    let empty = s.signal_batch(Vec::new()).unwrap_err();
    assert_eq!(empty.code, "input/invalid");
    assert_eq!(empty.field.as_deref(), Some("events"));

    let oversized_events: Vec<SignalEvent> = (0..=MAX_SIGNAL_BATCH)
        .map(|_| SignalEvent::new("token", json!({ "text": "" })))
        .collect();
    let oversized = s.signal_batch(oversized_events).unwrap_err();
    assert_eq!(oversized.code, "input/invalid");
    assert_eq!(oversized.field.as_deref(), Some("events"));
    assert_eq!(
        oversized.details.as_ref().unwrap()["limit"],
        MAX_SIGNAL_BATCH
    );
    assert_eq!(
        oversized.details.as_ref().unwrap()["actual"],
        MAX_SIGNAL_BATCH + 1
    );

    let invalid = s
        .signal_batch(vec![
            token("ignored"),
            SignalEvent::new("bad name", json!({})),
        ])
        .unwrap_err();
    assert_eq!(invalid.code, "input/invalid");
    assert_eq!(invalid.field.as_deref(), Some("name"));
    assert_eq!(invalid.details.as_ref().unwrap()["index"], 1);

    assert_eq!(s.state_hash(), before_hash);
    assert_eq!(s.rev(), before_rev);
    assert_eq!(s.tree_json(), before_tree);
    assert_eq!(s.log(), before_log.as_slice());
    assert_eq!(s.state()["batch"]["text"], "base");

    // Exactly the limit is accepted and still only creates one revision/log entry.
    let max_events: Vec<SignalEvent> = (0..MAX_SIGNAL_BATCH).map(|_| token("x")).collect();
    let report = s.signal_batch(max_events).unwrap();
    assert_eq!(report.result, json!({ "applied": MAX_SIGNAL_BATCH }));
    assert_eq!(s.rev(), 2);
    assert_eq!(s.log().len(), 2);
    assert_eq!(
        s.state()["batch"]["text"].as_str().unwrap().len(),
        "base".len() + MAX_SIGNAL_BATCH
    );
}

#[test]
fn signal_batch_rolls_back_errors_loops_and_invalid_effects_atomically() {
    let mut s = batch_session(7, SessionConfig::default());
    s.invoke("push", json!({ "text": "base" })).unwrap();
    s.signal("timer", json!({})).unwrap();
    let before_hash = s.state_hash().to_string();
    let before_rev = s.rev();
    let before_tree = s.tree_json();
    let before_log = s.log().to_vec();
    let before_state = s.state();
    let before_observe = s.observe(None).unwrap();
    let before_snapshots: Vec<Option<Value>> = (0..=s.rev())
        .map(|rev| s.tree_at(rev).map(SemanticTree::to_json))
        .collect();
    let before_timers = s.pending_timers();
    let before_undo = s.undo_depth();
    let before_redo = s.redo_depth();

    let assert_unchanged = |s: &Session<BatchApp>| {
        assert_eq!(s.state_hash(), before_hash);
        assert_eq!(s.rev(), before_rev);
        assert_eq!(s.tree_json(), before_tree);
        assert_eq!(s.log(), before_log.as_slice());
        assert_eq!(s.state(), before_state);
        assert_eq!(s.observe(None).unwrap(), before_observe);
        assert_eq!(s.pending_timers(), before_timers);
        assert_eq!(s.undo_depth(), before_undo);
        assert_eq!(s.redo_depth(), before_redo);
        for (index, expected) in before_snapshots.iter().enumerate() {
            assert_eq!(
                s.tree_at(index as u64).map(SemanticTree::to_json),
                *expected
            );
        }
    };

    let error = s
        .signal_batch(vec![token("a"), SignalEvent::new("fail", json!({}))])
        .unwrap_err();
    assert_eq!(error.code, "test/fail");
    assert_unchanged(&s);

    let error = s
        .signal_batch(vec![
            token("a"),
            SignalEvent::new("timer", json!({})),
            SignalEvent::new("fail", json!({})),
        ])
        .unwrap_err();
    assert_eq!(error.code, "test/fail");
    assert_unchanged(&s);

    let error = s
        .signal_batch(vec![token("a"), SignalEvent::new("bad_signal", json!({}))])
        .unwrap_err();
    assert_eq!(error.code, "input/invalid");
    assert_eq!(error.field.as_deref(), Some("name"));
    assert_unchanged(&s);

    let error = s
        .signal_batch(vec![token("a"), SignalEvent::new("loop", json!({}))])
        .unwrap_err();
    assert_eq!(error.code, "runtime/signal-loop");
    assert_eq!(error.details.as_ref().unwrap()["limit"], MAX_SIGNAL_HOPS);
    assert_eq!(error.details.as_ref().unwrap()["signal"], "loop");
    assert_unchanged(&s);

    // Effect and timer counters were restored by the rollbacks: the next effect gets ef-2
    // (the failed timer attempt used ef-2 transiently), and the next timer order follows
    // the still-pending timer scheduled before the failures.
    let report = s
        .signal_batch(vec![SignalEvent::new("timer", json!({}))])
        .unwrap();
    assert_eq!(report.effects[0].id, "ef-2");
    assert_eq!(s.pending_timers(), 2);
    let waited = s.wait().unwrap();
    assert_eq!(waited.steps, 2);
    assert_eq!(s.state()["batch"]["ticks"], 2);
}

#[test]
fn signal_batch_rolls_back_rng_and_taint_state() {
    let mut failed = batch_session(7, SessionConfig::default());
    let error = failed
        .signal_batch(vec![
            SignalEvent::new("uuid", json!({})),
            SignalEvent::new("untrusted", json!({})),
            SignalEvent::new("fail", json!({})),
        ])
        .unwrap_err();
    assert_eq!(error.code, "test/fail");
    assert!(!failed.is_tainted());
    assert!(failed.tree().find("untrusted").is_none());
    assert_eq!(failed.rev(), 0);
    assert!(failed.log().is_empty());

    let report = failed
        .signal_batch(vec![SignalEvent::new("uuid", json!({}))])
        .unwrap();
    assert_eq!(report.rev, 1);
    assert_eq!(failed.log().len(), 1);

    let mut direct = batch_session(7, SessionConfig::default());
    direct
        .signal_batch(vec![SignalEvent::new("uuid", json!({}))])
        .unwrap();
    assert_eq!(failed.state_hash(), direct.state_hash());
    assert_eq!(failed.tree_json(), direct.tree_json());
    assert_eq!(failed.log(), direct.log());

    let mut tainted = batch_session(7, SessionConfig::default());
    tainted
        .signal_batch(vec![SignalEvent::new("untrusted", json!({}))])
        .unwrap();
    assert!(tainted.is_tainted());
    assert!(tainted.tree().find("untrusted").is_some());
    assert_eq!(
        tainted.tree().find("untrusted").unwrap().origin.trust,
        Trust::UserContent
    );

    // Taint survives checkpoint export/restore and is merged with receiver taint.
    let checkpoint = tainted.export_checkpoint();
    let mut receiver = batch_session(99, SessionConfig::default());
    receiver.mark_tainted("receiver");
    receiver.restore_checkpoint(checkpoint).unwrap();
    assert_eq!(receiver.taint_sources(), &["receiver"]);
    assert!(receiver.is_tainted());
    assert_eq!(receiver.undo().unwrap_err().code, "undo/empty");
    assert!(receiver.taint_sources().iter().any(|s| s == "receiver"));
}

#[test]
fn signal_batch_bounds_total_feedback_hops_across_events() {
    let mut bounded = batch_session(7, SessionConfig::default());
    let report = bounded
        .signal_batch(vec![SignalEvent::new("chain", json!({ "n": 64 }))])
        .unwrap();
    assert_eq!(report.effects.len(), MAX_SIGNAL_HOPS);
    assert_eq!(
        bounded.state()["batch"]["steps"].as_array().unwrap().len(),
        65
    );
    assert_eq!(bounded.state()["batch"]["steps"][0], "chain:64");
    assert_eq!(bounded.state()["batch"]["steps"][64], "chain:0");
    assert_eq!(bounded.rev(), 1);
    assert_eq!(bounded.log().len(), 1);

    let mut too_deep = batch_session(7, SessionConfig::default());
    let error = too_deep
        .signal_batch(vec![
            token("a"),
            SignalEvent::new("chain", json!({ "n": 65 })),
        ])
        .unwrap_err();
    assert_eq!(error.code, "runtime/signal-loop");
    assert_eq!(error.details.as_ref().unwrap()["limit"], MAX_SIGNAL_HOPS);
    assert_eq!(error.details.as_ref().unwrap()["signal"], "chain");
    assert_eq!(too_deep.rev(), 0);
    assert_eq!(too_deep.state()["batch"]["text"], "");
    assert!(too_deep.log().is_empty());

    let mut too_many_across_events = batch_session(7, SessionConfig::default());
    let error = too_many_across_events
        .signal_batch(vec![
            SignalEvent::new("chain", json!({ "n": 40 })),
            SignalEvent::new("chain", json!({ "n": 30 })),
        ])
        .unwrap_err();
    assert_eq!(error.code, "runtime/signal-loop");
    assert_eq!(too_many_across_events.rev(), 0);
    assert!(too_many_across_events.state()["batch"]["steps"]
        .as_array()
        .unwrap()
        .is_empty());

    let mut two_chains = batch_session(7, SessionConfig::default());
    let report = two_chains
        .signal_batch(vec![
            SignalEvent::new("chain", json!({ "n": 30 })),
            SignalEvent::new("chain", json!({ "n": 30 })),
        ])
        .unwrap();
    assert_eq!(report.result, json!({ "applied": 2 }));
    assert_eq!(report.effects.len(), 60);
    let steps = two_chains.state()["batch"]["steps"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(steps.len(), 62);
    assert_eq!(steps[0], "chain:30");
    assert_eq!(steps[31], "chain:30");
    assert_eq!(steps[61], "chain:0");
}

#[test]
fn signal_batch_runs_with_session_context_is_not_undoable_and_keeps_redo() {
    let principal = Principal::new("editor", ["push"]);
    let mut s = Session::launch_with_principal_and_config(
        7,
        Actor::user(),
        principal.clone(),
        SessionConfig::default(),
        BatchApp::init,
    );
    s.invoke("push", json!({ "text": "one" })).unwrap();
    assert_eq!(
        s.invoke("guarded", json!({})).unwrap_err().code,
        "forbidden"
    );
    s.undo().unwrap();
    assert_eq!(s.redo_depth(), 1);
    assert_eq!(s.undo_depth(), 0);
    assert_eq!(s.state()["batch"]["rows"], json!([]));

    let report = s
        .signal_batch(vec![token("x"), SignalEvent::new("whoami", json!({}))])
        .unwrap();
    assert_eq!(report.result, json!({ "applied": 2 }));
    assert_eq!(s.state()["batch"]["steps"], json!(["token", "editor:user"]));
    assert_eq!(s.state()["batch"]["text"], "x");
    assert_eq!(s.undo_depth(), 0, "batches are not undoable");
    assert_eq!(s.redo_depth(), 1, "batches do not clear the redo stack");
    assert_eq!(s.principal(), &principal);
    assert_eq!(
        s.invoke("guarded", json!({})).unwrap_err().code,
        "forbidden",
        "batch transitions do not grant capabilities"
    );

    // Redo still restores the frame captured before undo, exactly like single signals.
    s.redo().unwrap();
    assert_eq!(s.redo_depth(), 0);
    assert_eq!(s.state()["batch"]["rows"], json!(["one"]));
    assert_eq!(s.state()["batch"]["text"], "one");
    assert_eq!(s.log().last().unwrap().command.label(), "redo:push");
}

fn run_script(s: &mut Session<BatchApp>) {
    s.invoke("push", json!({ "text": "one" })).unwrap();
    s.signal_batch(vec![token("a"), token("b")]).unwrap();
    s.signal_batch(vec![SignalEvent::new("timer", json!({}))])
        .unwrap();
    s.undo().unwrap();
    s.redo().unwrap();
    s.signal_batch(vec![
        token("c"),
        SignalEvent::new("chain", json!({ "n": 2 })),
    ])
    .unwrap();
    s.wait().unwrap();
    s.signal_batch(vec![SignalEvent::new("uuid", json!({})), token("z")])
        .unwrap();
}

fn continue_script(s: &mut Session<BatchApp>) {
    s.signal_batch(vec![token("tail")]).unwrap();
    s.invoke("push", json!({ "text": "two" })).unwrap();
    s.undo().unwrap();
    s.redo().unwrap();
    s.wait().unwrap();
}

fn assert_same_session(a: &Session<BatchApp>, b: &Session<BatchApp>) {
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
    assert_eq!(a.observe(None).unwrap(), b.observe(None).unwrap());
}

#[test]
fn signal_batch_is_deterministic_and_checkpoints_round_trip() {
    let mut first = batch_session(7, SessionConfig::default());
    let mut second = batch_session(7, SessionConfig::default());
    run_script(&mut first);
    run_script(&mut second);
    assert_same_session(&first, &second);
    assert!(first
        .log()
        .iter()
        .any(|entry| matches!(entry.command, CommandRecord::SignalBatch { .. })));

    let checkpoint = first.export_checkpoint();
    let json = serde_json::to_string(&checkpoint).unwrap();
    let decoded: SessionCheckpoint = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, checkpoint);

    let mut restored_default = Session::from_checkpoint_with_principal_and_config(
        decoded.clone(),
        Actor::test(),
        Principal::admin(),
        SessionConfig::default(),
        BatchApp::init,
    )
    .unwrap();
    let light = SessionConfig::lightweight();
    let mut restored_light = Session::from_checkpoint_with_principal_and_config(
        decoded,
        Actor::test(),
        Principal::admin(),
        light.clone(),
        BatchApp::init,
    )
    .unwrap();
    assert_eq!(restored_light.config(), &light);
    assert_same_session(&first, &restored_default);
    assert_same_session(&first, &restored_light);

    continue_script(&mut first);
    continue_script(&mut restored_default);
    continue_script(&mut restored_light);
    assert_same_session(&first, &restored_default);
    assert_same_session(&first, &restored_light);

    // A second checkpoint after the continuation still validates for both configs.
    let next = first.export_checkpoint();
    assert_eq!(next.config, SessionConfig::default());
    let mut again = Session::from_checkpoint_with_principal_and_config(
        next,
        Actor::test(),
        Principal::admin(),
        SessionConfig::default(),
        BatchApp::init,
    )
    .unwrap();
    continue_script(&mut again);
    continue_script(&mut first);
    assert_same_session(&again, &first);
}

#[test]
fn signal_batch_respects_configured_history_limits() {
    let config = SessionConfig::new()
        .snapshot_history(0)
        .log_capacity(0)
        .undo_depth(0);
    let mut s = batch_session(7, config.clone());
    s.signal_batch(vec![token("a"), token("b")]).unwrap();
    s.signal_batch(vec![token("c")]).unwrap();
    assert_eq!(s.rev(), 2);
    assert!(s.log().is_empty());
    assert!(s.tree_at(0).is_none());
    assert!(s.tree_at(1).is_none());
    assert!(s.tree_at(2).is_some());
    assert_eq!(s.observe(Some(2)).unwrap()["changed"], json!([]));
    assert_eq!(s.observe(Some(1)).unwrap_err().code, "validation/invalid");
    assert_eq!(s.state()["batch"]["text"], "abc");
    assert_eq!(s.observe(None).unwrap()["changed"], json!(["text"]));

    let checkpoint = s.export_checkpoint();
    assert_eq!(checkpoint.config, config);
    assert_eq!(checkpoint.snapshots.len(), 1);
    assert!(checkpoint.log.is_empty());
    let mut restored = Session::from_checkpoint_with_principal_and_config(
        checkpoint,
        Actor::test(),
        Principal::admin(),
        config,
        BatchApp::init,
    )
    .unwrap();
    assert_eq!(restored.state_hash(), s.state_hash());
    restored.signal_batch(vec![token("d")]).unwrap();
    assert_eq!(restored.state()["batch"]["text"], "abcd");
    assert!(restored.log().is_empty());
    assert_eq!(
        restored.observe(Some(2)).unwrap_err().code,
        "validation/invalid"
    );
    assert_eq!(restored.observe(None).unwrap()["changed"], json!(["text"]));
}

#[test]
fn forged_signal_batch_log_entries_are_rejected_atomically() {
    let mut source = batch_session(7, SessionConfig::default());
    source
        .signal_batch(vec![
            token("a"),
            SignalEvent::new("chain", json!({ "n": 3 })),
        ])
        .unwrap();
    assert_eq!(source.log()[0].effects.len(), 3);
    let checkpoint = source.export_checkpoint();
    let batch_index = checkpoint
        .log
        .iter()
        .position(|entry| matches!(entry.command, CommandRecord::SignalBatch { .. }))
        .expect("batch log entry");

    let mut target = batch_session(99, SessionConfig::default());
    target.invoke("push", json!({ "text": "keep" })).unwrap();
    let before_hash = target.state_hash().to_string();
    let before_rev = target.rev();
    let before_log = target.log().to_vec();

    let mut cases: Vec<(&str, SessionCheckpoint)> = Vec::new();
    {
        let mut bad = checkpoint.clone();
        if let CommandRecord::SignalBatch { events } = &mut bad.log[batch_index].command {
            events.clear();
        }
        cases.push(("empty signal batch events", bad));
    }
    {
        let mut bad = checkpoint.clone();
        if let CommandRecord::SignalBatch { events } = &mut bad.log[batch_index].command {
            events[0].name = "bad name".into();
        }
        cases.push(("invalid signal batch event name", bad));
    }
    {
        let mut bad = checkpoint.clone();
        if let CommandRecord::SignalBatch { events } = &mut bad.log[batch_index].command {
            while events.len() <= MAX_SIGNAL_BATCH {
                events.push(token("x"));
            }
        }
        cases.push(("oversized signal batch events", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.log[batch_index].undoable = true;
        cases.push(("undoable signal batch log entry", bad));
    }
    {
        let mut bad = checkpoint.clone();
        bad.log[batch_index].effects.swap(0, 1);
        cases.push(("signal batch effect ordering", bad));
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
        assert_eq!(target.log(), before_log.as_slice(), "{label}");
    }
}
