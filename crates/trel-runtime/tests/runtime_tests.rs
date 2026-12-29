use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CounterApp {
    count: i64,
    clicks: u64,
    toast: Option<String>,
    timer_id: u64,
    text: String,
}

impl AppInit for CounterApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self {
            count: 0,
            clicks: 0,
            toast: None,
            timer_id: 0,
            text: String::new(),
        }
    }
}

impl CounterApp {
    fn increment(&mut self, by: i64) -> TransitionOutcome {
        self.count += by;
        self.clicks += 1;
        TransitionOutcome::ok(json!({ "count": self.count }))
            .with_delta(json!({ "count_delta": by }))
            .undoable(true)
    }
}

impl App for CounterApp {
    fn name(&self) -> &'static str {
        "Counter"
    }

    fn view(&self) -> SemanticTree {
        let mut children = vec![
            Node::new("label", Role::Text, "Count").value(self.count.to_string()),
            Node::new("button/inc", Role::Button, "Increment").action(Action::Click),
            Node::new("input", Role::TextInput, "Text")
                .value(self.text.clone())
                .action(Action::SetText),
        ];
        if let Some(toast) = &self.toast {
            children.push(Node::new("toast", Role::Toast, toast.clone()).action(Action::Click));
        }
        SemanticTree::new(Node::new("app", Role::Window, "Counter").children(children))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Counter",
            "state": { "count": self.count, "clicks": self.clicks, "toast": self.toast }
        })
    }

    fn state(&self) -> Value {
        json!({
            "counter": { "count": self.count, "clicks": self.clicks, "toast": self.toast, "text": self.text }
        })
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
            IntentSpec::new("inc", "Increment", "Add to the counter.")
                .schema(json!({
                    "type": "object",
                    "properties": { "by": { "type": "integer", "minimum": 1, "default": 1 } },
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .confirm(Confirm::Never)
                .undoable(true),
            IntentSpec::new("reset", "Reset", "Set the counter back to zero.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .risk(Risk::Write)
                .confirm(Confirm::Never)
                .undoable(true),
            IntentSpec::new("notify", "Notify", "Show a toast cleared by a timer.")
                .schema(json!({
                    "type": "object",
                    "properties": { "message": { "type": "string", "minLength": 1 } },
                    "required": ["message"],
                    "additionalProperties": false
                }))
                .undoable(false),
            IntentSpec::new("fail", "Fail", "Always fails after mutating.")
                .schema(json!({ "type": "object" }))
                .undoable(true),
            IntentSpec::new("danger", "Danger", "Requires explicit confirmation.")
                .schema(json!({ "type": "object" }))
                .risk(Risk::Destructive)
                .confirm(Confirm::Always)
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
            "inc" => {
                let by = input.get("by").and_then(|v| v.as_i64()).unwrap_or(1);
                Ok(self.increment(by))
            }
            "reset" => {
                self.count = 0;
                Ok(TransitionOutcome::ok(json!({ "count": 0 })).undoable(true))
            }
            "notify" => {
                let message = input["message"].as_str().unwrap_or_default().to_string();
                self.timer_id += 1;
                let timer_id = self.timer_id;
                self.toast = Some(message);
                Ok(
                    TransitionOutcome::ok(json!({ "timer": timer_id })).with_effect(
                        Effect::Timer {
                            name: format!("clear:{timer_id}"),
                            after_ms: 1000,
                        },
                    ),
                )
            }
            "fail" => {
                self.count += 100; // must be rolled back by the runtime
                Err(UserError::new("validation/invalid", "intentional failure"))
            }
            "danger" => {
                self.count = 0;
                Ok(TransitionOutcome::ok(json!({ "count": 0 })).undoable(true))
            }
            other => Err(UserError::unknown_intent(other)),
        }
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        arg: Option<&str>,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match (node, action) {
            ("button/inc", Action::Click) => Ok(self.increment(1)),
            ("toast", Action::Click) => {
                self.toast = None;
                Ok(TransitionOutcome::unit())
            }
            ("input", Action::SetText) => {
                self.text = arg.unwrap_or_default().to_string();
                let value = self.text.clone();
                Ok(TransitionOutcome::ok(json!({ "value": value })).undoable(true))
            }
            (node, action) => Err(UserError::action_not_allowed(node, action, &[])),
        }
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match event {
            HostEvent::TimerFired { name } => {
                if name == format!("clear:{}", self.timer_id) {
                    self.toast = None;
                }
            }
            HostEvent::Signal { .. } => {}
            _ => {}
        }
        Ok(TransitionOutcome::unit())
    }
}

fn session(seed: u64) -> Session<CounterApp> {
    Session::launch_as(seed, Actor::test(), CounterApp::init)
}

#[test]
fn invoke_validates_schema_and_applies_defaults() {
    let mut s = session(7);
    let report = s.invoke("inc", json!({})).unwrap();
    assert_eq!(report.result, json!({ "count": 1 }));
    assert_eq!(report.delta["count_delta"], 1);

    let err = s.invoke("inc", json!({ "by": "two" })).unwrap_err();
    assert_eq!(err.code, "input/invalid");
    assert_eq!(err.field.as_deref(), Some("by"));
    assert_eq!(err.details.as_ref().unwrap()["pointer"], "/by");

    let err = s.invoke("inc", json!({ "by": 0 })).unwrap_err();
    assert_eq!(err.code, "input/invalid");

    let err = s
        .invoke("inc", json!({ "by": 2, "extra": true }))
        .unwrap_err();
    assert_eq!(err.code, "input/invalid");

    let err = s.invoke("nope", json!({})).unwrap_err();
    assert_eq!(err.code, "intent/unknown");
    assert!(err.details.unwrap()["available"].is_array());

    let err = s.invoke("notify", json!({})).unwrap_err();
    assert_eq!(err.code, "input/invalid");
    assert_eq!(err.field.as_deref(), Some("message"));

    // Failed calls never advance the revision or mutate state.
    assert_eq!(s.rev(), 1);
    assert_eq!(s.state()["counter"]["count"], 1);
}

#[test]
fn failed_transition_rolls_back_state() {
    let mut s = session(7);
    s.invoke("inc", json!({ "by": 5 })).unwrap();
    let before_hash = s.state_hash().to_string();
    let before_rev = s.rev();
    let err = s.invoke("fail", json!({})).unwrap_err();
    assert_eq!(err.code, "validation/invalid");
    assert_eq!(s.state_hash(), before_hash);
    assert_eq!(s.rev(), before_rev);
    assert_eq!(s.state()["counter"]["count"], 5);
    assert_eq!(s.log().len(), 1);
}

#[test]
fn act_checks_existence_actions_enabled_and_args() {
    let mut s = session(7);
    s.act("button/inc", Action::Click, None).unwrap();
    assert_eq!(s.state()["counter"]["count"], 1);

    let err = s.act("button/inc", Action::Select, None).unwrap_err();
    assert_eq!(err.code, "node/action-not-allowed");
    assert_eq!(err.details.unwrap()["allowed"], json!(["click"]));

    let err = s.act("ghost", Action::Click, None).unwrap_err();
    assert_eq!(err.code, "node/unknown");

    let err = s.act("input", Action::SetText, None).unwrap_err();
    assert_eq!(err.code, "input/missing-arg");

    s.act("input", Action::SetText, Some("hello")).unwrap();
    assert_eq!(s.state()["counter"]["text"], "hello");
    // Failed actions above did not advance the revision.
    assert_eq!(s.rev(), 2);
}

#[test]
fn observe_reports_tree_changes_since_a_revision() {
    let mut s = session(7);
    assert_eq!(s.observe(None).unwrap()["rev"], 0);

    s.invoke("inc", json!({ "by": 2 })).unwrap();
    let delta = s.observe(Some(0)).unwrap();
    assert_eq!(delta["rev"], 1);
    assert!(delta["changed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "label"));
    assert_eq!(delta["added"], json!([]));

    s.invoke("inc", json!({ "by": 1 })).unwrap();
    let since_one = s.observe(Some(1)).unwrap();
    assert_eq!(since_one["rev"], 2);
    assert!(since_one["changed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "label"));

    // Since the current revision there is nothing new.
    let empty = s.observe(Some(2)).unwrap();
    assert_eq!(empty["changed"], json!([]));
    assert_eq!(empty["added"], json!([]));
    assert_eq!(empty["removed"], json!([]));

    // Omitting `since` diffs against the previous transition.
    let last = s.observe(None).unwrap();
    assert_eq!(last["rev"], 2);
    assert!(last["changed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "label"));

    assert_eq!(s.observe(Some(99)).unwrap_err().code, "validation/invalid");
}

#[test]
fn confirm_always_requires_explicit_confirmation() {
    let mut s = session(7);
    s.invoke("inc", json!({ "by": 5 })).unwrap();
    let error = s.invoke("danger", json!({})).unwrap_err();
    assert_eq!(error.code, "confirm/required");
    assert_eq!(error.details.as_ref().unwrap()["confirm"], "always");
    assert_eq!(s.rev(), 1);
    assert_eq!(s.state()["counter"]["count"], 5);
    s.invoke_confirmed("danger", json!({}), true).unwrap();
    assert_eq!(s.rev(), 2);
    assert_eq!(s.state()["counter"]["count"], 0);
}

#[test]
fn observation_history_is_bounded() {
    let mut s = session(7);
    let total = MAX_SNAPSHOT_HISTORY + 10;
    for _ in 0..total {
        s.invoke("inc", json!({})).unwrap();
    }
    assert_eq!(s.rev(), total as u64);
    assert!(s.tree_at(0).is_none());
    let oldest = s.rev() - MAX_SNAPSHOT_HISTORY as u64 + 1;
    assert!(s.tree_at(oldest).is_some());
    assert!(s.tree_at(s.rev()).is_some());
    let error = s.observe(Some(0)).unwrap_err();
    assert_eq!(error.code, "validation/invalid");
    assert!(error.message.contains("no longer retained"));
    // The default (no `since`) diff still compares against the previous revision.
    assert_eq!(s.observe(None).unwrap()["rev"], total as u64);
}

#[test]
fn timers_run_on_the_virtual_clock() {
    let mut s = session(7);
    let report = s.invoke("notify", json!({ "message": "saved" })).unwrap();
    assert_eq!(report.effects.len(), 1);
    assert_eq!(report.effects[0].status, "scheduled");
    assert_eq!(
        report.effects[0].effect,
        Effect::Timer {
            name: "clear:1".into(),
            after_ms: 1000
        }
    );
    assert_eq!(s.clock_ms(), 0);
    assert_eq!(s.pending_timers(), 1);
    assert!(s.tree().find("toast").is_some());

    // Nothing happens until wait() advances the clock.
    assert!(s.tree().find("toast").is_some());
    let waited = s.wait().unwrap();
    assert_eq!(waited.advanced_ms, 1000);
    assert_eq!(waited.steps, 1);
    assert_eq!(s.clock_ms(), 1000);
    assert!(s.tree().find("toast").is_none());
    assert_eq!(s.log().last().unwrap().ts_ms, 1000);

    let again = s.wait().unwrap();
    assert_eq!(again.advanced_ms, 0);
    assert_eq!(again.steps, 0);
}

#[test]
fn undo_reverts_undoable_operations_only() {
    let mut s = session(7);
    assert_eq!(s.undo().unwrap_err().code, "undo/empty");

    s.invoke("inc", json!({ "by": 3 })).unwrap();
    s.invoke("inc", json!({ "by": 4 })).unwrap();
    assert_eq!(s.state()["counter"]["count"], 7);
    // notify is not undoable, so it does not add an undo frame.
    s.invoke("notify", json!({ "message": "hi" })).unwrap();
    let rev_before = s.rev();
    let report = s.undo().unwrap();
    assert_eq!(report.rev, rev_before + 1);
    assert_eq!(report.result["undone"], "inc");
    // Undo restores the whole snapshot taken before the second inc (no toast yet).
    assert_eq!(s.state()["counter"]["count"], 3);
    assert!(s.tree().find("toast").is_none());
    assert_eq!(s.pending_timers(), 0);

    s.undo().unwrap();
    assert_eq!(s.state()["counter"]["count"], 0);
    assert_eq!(s.undo().unwrap_err().code, "undo/empty");
}

#[test]
fn same_seed_replays_identically() {
    let mut a = session(7);
    let mut b = session(7);
    for s in [&mut a, &mut b] {
        s.invoke("inc", json!({ "by": 2 })).unwrap();
        s.act("button/inc", Action::Click, None).unwrap();
        s.invoke("notify", json!({ "message": "same" })).unwrap();
        s.wait().unwrap();
        s.invoke("reset", json!({})).unwrap();
        s.undo().unwrap();
    }
    assert_eq!(a.state_hash(), b.state_hash());
    assert_eq!(a.tree_json(), b.tree_json());
    assert_eq!(a.rev(), b.rev());
    assert_eq!(a.trace(None).len(), b.trace(None).len());
    assert_eq!(a.log()[0].state_hash, b.log()[0].state_hash);
    // Actor defaults are agent; launch_as keeps the requested actor.
    assert_eq!(a.log()[0].actor.as_str(), "test");
}

#[test]
fn describe_and_tree_respect_budgets() {
    let mut s = session(7);
    s.invoke("inc", json!({ "by": 1 })).unwrap();
    let full = s.describe(None);
    assert_eq!(full["app"], "Counter");
    assert_eq!(full["state"]["count"], 1);
    assert_eq!(
        full["intents"],
        json!(["inc", "reset", "notify", "fail", "danger"])
    );

    let trimmed = s.describe(Some(8));
    assert_eq!(trimmed["truncated"], true);
    assert!(
        serde_json::to_string(&trimmed).unwrap().len()
            < serde_json::to_string(&full).unwrap().len()
    );

    let buttons = s
        .query_tree(&TreeQuery {
            role: Some("button".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(buttons["total"], 1);
    assert_eq!(buttons["nodes"][0]["id"], "button/inc");
    assert_eq!(buttons["nodes"][0]["actions"], json!(["click"]));
    assert_eq!(buttons["truncated"], false);

    let bad_role = s
        .query_tree(&TreeQuery {
            role: Some("nonsense".into()),
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!(bad_role.code, "input/invalid");

    let first_page = s
        .query_tree(&TreeQuery {
            budget: Some(5),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(first_page["truncated"], true);
    let cursor: usize = first_page["cursor"].as_str().unwrap().parse().unwrap();
    let second_page = s
        .query_tree(&TreeQuery {
            budget: Some(100),
            cursor: Some(cursor),
            ..Default::default()
        })
        .unwrap();
    assert_ne!(first_page["nodes"][0]["id"], second_page["nodes"][0]["id"]);
}

#[test]
fn expect_node_checks_fields() {
    let mut s = session(7);
    s.invoke("inc", json!({ "by": 2 })).unwrap();
    s.expect_node(
        "label",
        &NodeCheck {
            value: Some("2".into()),
            role: Some("text".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let err = s
        .expect_node(
            "label",
            &NodeCheck {
                value: Some("3".into()),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert_eq!(err.code, "expect/failed");
    assert_eq!(err.details.unwrap()["actual"], "2");
    assert_eq!(
        s.expect_node("ghost", &NodeCheck::default())
            .unwrap_err()
            .code,
        "node/unknown"
    );
}

#[test]
fn state_query_language() {
    let state = json!({
        "tasks": {
            "total": 3,
            "ratio": 0.75,
            "items": [
                { "title": "Buy milk", "done": false, "priority": "High", "count": 2 },
                { "title": "Write docs", "done": true, "priority": "Low", "count": 5 }
            ],
            "tags": ["a", "b"],
            "nothing": null
        },
        "dialog": null
    });
    let eval = |q: &str| trel_runtime::query::evaluate(&state, q);

    assert!(eval("tasks.total == 3").unwrap());
    assert!(eval("tasks.total != 4").unwrap());
    assert!(eval("tasks.total > 2").unwrap());
    assert!(eval("tasks.total <= 3").unwrap());
    assert!(eval("tasks.ratio < 1").unwrap());
    assert!(eval("tasks.ratio >= 0.75").unwrap());
    assert!(eval(r#"tasks.items | any(.title == "Buy milk")"#).unwrap());
    assert!(!eval(r#"tasks.items | all(.done == true)"#).unwrap());
    assert!(eval("tasks.items | all(.count > 1)").unwrap());
    assert!(eval(r#"tasks.items | any(.priority == "High")"#).unwrap());
    assert!(eval(r#"tasks.items | any(.title contains "docs")"#).unwrap());
    assert!(eval(r#"tasks.items | any(.title > "A")"#).unwrap());
    assert!(eval(r#"tasks.tags | any(. == "a")"#).is_err()); // bare `.` path is not supported
    assert!(eval(r#"tasks.tags contains "a""#).unwrap());
    assert!(eval("dialog == null").unwrap());
    assert!(!eval("dialog != null").unwrap());
    assert!(eval("tasks.nothing == null").unwrap());

    // Malformed queries and missing paths are errors, not silent false.
    assert_eq!(eval("tasks.total = 3").unwrap_err().code, "expect/query");
    assert_eq!(eval("tasks.missing == 1").unwrap_err().code, "expect/query");
    assert_eq!(eval("tasks.total ~ 3").unwrap_err().code, "expect/query");
    assert_eq!(eval("tasks.total >").unwrap_err().code, "expect/query");
    assert_eq!(
        eval("tasks.total < \"a\"").unwrap_err().code,
        "expect/query"
    );
    assert_eq!(
        eval("tasks.total == 3 extra").unwrap_err().code,
        "expect/query"
    );
    assert_eq!(eval("").unwrap_err().code, "expect/query");
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct WaitFailureApp {
    count: i64,
    last_timer: String,
}

static FAIL_FIRST_FLAKY_TIMER: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

impl WaitFailureApp {
    fn new() -> Self {
        Self {
            count: 0,
            last_timer: String::new(),
        }
    }
}

impl App for WaitFailureApp {
    fn name(&self) -> &'static str {
        "WaitFailure"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(
            Node::new("app", Role::Window, "WaitFailure")
                .child(Node::new("count", Role::Text, "Count").value(self.count.to_string())),
        )
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "WaitFailure",
            "state": { "count": self.count, "last_timer": self.last_timer }
        })
    }

    fn state(&self) -> Value {
        json!({
            "wait_failure": {
                "count": self.count,
                "last_timer": self.last_timer,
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
        let timer_schema = json!({
            "type": "object",
            "properties": {
                "n": { "type": "integer", "default": 1 },
                "after": { "type": "integer", "minimum": 0, "default": 50 }
            },
            "additionalProperties": false
        });
        vec![
            IntentSpec::new("bump", "Bump", "Increment the counter.")
                .schema(timer_schema.clone())
                .undoable(true),
            IntentSpec::new("arm_ok", "Arm ok timer", "Schedule a successful timer.")
                .schema(timer_schema.clone()),
            IntentSpec::new("arm_fail", "Arm failing timer", "Schedule a failing timer.")
                .schema(timer_schema.clone()),
            IntentSpec::new(
                "arm_loop",
                "Arm loop timer",
                "Schedule a timer that loops signals.",
            )
            .schema(timer_schema.clone()),
            IntentSpec::new(
                "arm_cascade",
                "Arm cascade",
                "Schedule a self-rescheduling timer.",
            )
            .schema(timer_schema.clone()),
            IntentSpec::new(
                "arm_flaky",
                "Arm flaky",
                "Schedule a timer that fails once.",
            )
            .schema(timer_schema),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        let after = input["after"].as_u64().unwrap_or(50);
        match intent {
            "bump" => {
                self.count += input["n"].as_i64().unwrap_or(1);
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            "arm_ok" | "arm_fail" | "arm_loop" | "arm_cascade" | "arm_flaky" => {
                let (name, after_ms) = match intent {
                    "arm_ok" => ("ok", after),
                    "arm_fail" => ("fail", after),
                    "arm_loop" => ("loop", after),
                    "arm_cascade" => ("cascade", 1),
                    _ => ("flaky", after),
                };
                Ok(
                    TransitionOutcome::ok(json!({ "timer": name })).with_effect(Effect::Timer {
                        name: name.into(),
                        after_ms,
                    }),
                )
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
        match event {
            HostEvent::TimerFired { name } if name == "ok" => {
                self.last_timer = "ok".into();
                Ok(TransitionOutcome::unit())
            }
            HostEvent::TimerFired { name } if name == "fail" => {
                self.count += 100;
                self.last_timer = "fail".into();
                Err(UserError::new("timer/failed", "intentional timer failure"))
            }
            HostEvent::TimerFired { name } if name == "loop" => {
                self.count += 10;
                Ok(TransitionOutcome::unit().with_effect(Effect::Signal {
                    name: "loop".into(),
                    payload: Value::Null,
                }))
            }
            HostEvent::TimerFired { name } if name == "cascade" => {
                self.count += 1;
                Ok(TransitionOutcome::unit().with_effect(Effect::Timer {
                    name: "cascade".into(),
                    after_ms: 1,
                }))
            }
            HostEvent::TimerFired { name } if name == "flaky" => {
                if FAIL_FIRST_FLAKY_TIMER.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    self.count += 50;
                    self.last_timer = "flaky-failed".into();
                    Err(UserError::new("timer/flaky", "first attempt fails"))
                } else {
                    self.last_timer = "ok".into();
                    Ok(TransitionOutcome::unit())
                }
            }
            HostEvent::Signal { name, .. } => {
                if name == "loop" {
                    self.count += 1;
                    return Ok(TransitionOutcome::unit().with_effect(Effect::Signal {
                        name: "loop".into(),
                        payload: Value::Null,
                    }));
                }
                Ok(TransitionOutcome::unit())
            }
            HostEvent::TimerFired { .. } => Ok(TransitionOutcome::unit()),
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

fn wait_session() -> Session<WaitFailureApp> {
    Session::launch_as(7, Actor::test(), |_| WaitFailureApp::new())
}

struct WaitSnapshot {
    hash: String,
    rev: u64,
    clock: u64,
    timers: usize,
    undo: usize,
    log: Vec<LogEntry>,
    state: Value,
    tree: Value,
}

impl WaitSnapshot {
    fn capture(s: &Session<WaitFailureApp>) -> Self {
        Self {
            hash: s.state_hash().to_string(),
            rev: s.rev(),
            clock: s.clock_ms(),
            timers: s.pending_timers(),
            undo: s.undo_depth(),
            log: s.log().to_vec(),
            state: s.state(),
            tree: s.tree_json(),
        }
    }

    fn assert_unchanged(&self, s: &Session<WaitFailureApp>) {
        assert_eq!(s.state_hash(), self.hash);
        assert_eq!(s.rev(), self.rev);
        assert_eq!(s.clock_ms(), self.clock);
        assert_eq!(s.pending_timers(), self.timers);
        assert_eq!(s.undo_depth(), self.undo);
        assert_eq!(s.redo_depth(), 0);
        assert_eq!(s.log(), self.log.as_slice());
        assert_eq!(s.state(), self.state);
        assert_eq!(s.tree_json(), self.tree);
    }
}

#[test]
fn wait_rolls_back_everything_when_a_timer_handler_fails() {
    let mut s = wait_session();
    s.invoke("bump", json!({ "n": 2 })).unwrap();
    s.mark_tainted("timer-taint");
    s.invoke("arm_ok", json!({ "after": 10 })).unwrap();
    s.invoke("arm_fail", json!({ "after": 50 })).unwrap();
    assert_eq!(s.pending_timers(), 2);
    assert_eq!(s.clock_ms(), 0);
    let before = WaitSnapshot::capture(&s);

    let error = s.wait().unwrap_err();
    assert_eq!(error.code, "timer/failed");
    before.assert_unchanged(&s);
    assert!(s.is_tainted());

    // Retrying behaves identically: the failing timer was not lost.
    let retry = s.wait().unwrap_err();
    assert_eq!(retry.code, "timer/failed");
    before.assert_unchanged(&s);
}

#[test]
fn wait_rolls_back_when_signal_loop_or_timer_cascade_overflows() {
    let mut s = wait_session();
    s.invoke("arm_loop", json!({ "after": 75 })).unwrap();
    let before = WaitSnapshot::capture(&s);

    let error = s.wait().unwrap_err();
    assert_eq!(error.code, "runtime/signal-loop");
    assert_eq!(error.details.as_ref().unwrap()["limit"], MAX_SIGNAL_HOPS);
    before.assert_unchanged(&s);

    let mut cascade = wait_session();
    cascade.invoke("arm_cascade", json!({})).unwrap();
    let before = WaitSnapshot::capture(&cascade);
    let error = cascade.wait().unwrap_err();
    assert_eq!(error.code, "runtime/timer-loop");
    before.assert_unchanged(&cascade);
}

#[test]
fn failed_wait_keeps_timer_for_a_successful_retry() {
    FAIL_FIRST_FLAKY_TIMER.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut s = wait_session();
    s.invoke("arm_flaky", json!({ "after": 80 })).unwrap();
    let before = WaitSnapshot::capture(&s);

    let error = s.wait().unwrap_err();
    assert_eq!(error.code, "timer/flaky");
    before.assert_unchanged(&s);

    let waited = s.wait().unwrap();
    assert_eq!(waited.steps, 1);
    assert_eq!(waited.advanced_ms, 80);
    assert_eq!(s.clock_ms(), 80);
    assert_eq!(s.pending_timers(), 0);
    assert_eq!(s.rev(), before.rev + 1);
    assert_eq!(s.state()["wait_failure"]["last_timer"], "ok");
    assert_eq!(s.log().len(), before.log.len() + 1);
}
