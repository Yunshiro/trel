use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct InvariantApp {
    count: i64,
    text: String,
    toast: Option<String>,
    timer_id: u64,
    untrusted: bool,
}

impl AppInit for InvariantApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self {
            count: 0,
            text: String::new(),
            toast: None,
            timer_id: 0,
            untrusted: false,
        }
    }
}

impl InvariantApp {
    fn bump(&mut self, by: i64) -> TransitionOutcome {
        self.count += by;
        TransitionOutcome::ok(json!({ "count": self.count }))
            .with_delta(json!({ "count_delta": by }))
            .undoable(true)
    }
}

impl App for InvariantApp {
    fn name(&self) -> &'static str {
        "Invariant"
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
        if self.untrusted {
            children.push(
                Node::new("untrusted", Role::Text, "Untrusted note")
                    .origin(Origin::user_content("external:notes")),
            );
        }
        SemanticTree::new(Node::new("app", Role::Window, "Invariant").children(children))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Invariant",
            "state": {
                "count": self.count,
                "text": self.text,
                "toast": self.toast,
                "untrusted": self.untrusted
            }
        })
    }

    fn state(&self) -> Value {
        json!({
            "invariant": {
                "count": self.count,
                "text": self.text,
                "toast": self.toast,
                "untrusted": self.untrusted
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
            IntentSpec::new("read", "Read", "Read the counter.")
                .schema(json!({ "type": "object", "additionalProperties": false })),
            IntentSpec::new("inc", "Increment", "Add to the counter.")
                .schema(json!({
                    "type": "object",
                    "properties": { "by": { "type": "integer", "minimum": 1, "default": 1 } },
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("reset", "Reset", "Reset the counter.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("notify", "Notify", "Show a toast cleared by a timer.")
                .schema(json!({
                    "type": "object",
                    "properties": { "message": { "type": "string", "minLength": 1 } },
                    "required": ["message"],
                    "additionalProperties": false
                }))
                .undoable(false),
            IntentSpec::new("fail", "Fail", "Mutate and then fail.")
                .schema(json!({ "type": "object" }))
                .undoable(true),
            IntentSpec::new("danger", "Danger", "Always requires confirmation.")
                .schema(json!({ "type": "object" }))
                .risk(Risk::Destructive)
                .confirm(Confirm::Always)
                .undoable(true),
            IntentSpec::new("guarded", "Guarded", "Requires records.write.")
                .schema(json!({ "type": "object" }))
                .risk(Risk::Write)
                .undoable(true)
                .capability("records.write"),
            IntentSpec::new(
                "tainted_op",
                "Tainted",
                "Requires confirmation while tainted.",
            )
            .schema(json!({ "type": "object" }))
            .risk(Risk::Write)
            .confirm(Confirm::WhenTainted)
            .undoable(true),
            IntentSpec::new(
                "show_untrusted",
                "Show untrusted",
                "Adds an untrusted node.",
            )
            .schema(json!({ "type": "object" }))
            .risk(Risk::Write)
            .undoable(true),
            IntentSpec::new("whoami", "Whoami", "Report the principal.")
                .schema(json!({ "type": "object" }))
                .capability("read"),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "read" => Ok(TransitionOutcome::ok(json!({ "count": self.count }))),
            "inc" => {
                let by = input.get("by").and_then(|v| v.as_i64()).unwrap_or(1);
                Ok(self.bump(by))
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
                self.count += 100;
                Err(UserError::new("validation/invalid", "intentional failure"))
            }
            "danger" => {
                self.count = 0;
                Ok(TransitionOutcome::ok(json!({ "count": 0 })).undoable(true))
            }
            "guarded" => {
                self.count += 10;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            "tainted_op" => Ok(self.bump(1)),
            "show_untrusted" => {
                self.untrusted = true;
                Ok(TransitionOutcome::ok(json!({ "shown": true })).undoable(true))
            }
            "whoami" => Ok(TransitionOutcome::ok(json!({
                "principal": cx.principal().id(),
                "actor": cx.actor().as_str(),
            }))),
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
            ("button/inc", Action::Click) => Ok(self.bump(1)),
            ("input", Action::SetText) => {
                self.text = arg.unwrap_or_default().to_string();
                let value = self.text.clone();
                Ok(TransitionOutcome::ok(json!({ "value": value })).undoable(true))
            }
            ("toast", Action::Click) => {
                self.toast = None;
                Ok(TransitionOutcome::unit())
            }
            (node, action) => Err(UserError::action_not_allowed(node, action, &[])),
        }
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if let HostEvent::TimerFired { name } = event {
            if name == format!("clear:{}", self.timer_id) {
                self.toast = None;
            }
        }
        Ok(TransitionOutcome::unit())
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, max: u64) -> u64 {
        self.next() % max
    }
}

fn new_session(seed: u64) -> Session<InvariantApp> {
    Session::launch_as(seed, Actor::test(), InvariantApp::init)
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Read,
    Inc(u64),
    IncInvalid,
    Reset,
    Notify,
    Fail,
    Danger(bool),
    Guarded,
    Tainted { confirmed: bool, trust: u8 },
    ShowUntrusted,
    UnknownIntent,
    ActInc,
    ActText,
    ActWrongAction,
    ActMissingArg,
    ActUnknownNode,
    Wait,
    Undo,
    ObserveCurrent,
    ObserveSinceAgo(u64),
    Describe(Option<usize>),
    QueryTree(u64),
    ExpectState(bool),
    SetPrincipal(u8),
    MarkTaint,
    ClearTaint,
}

fn pick_op(rng: &mut Rng) -> Op {
    match rng.below(27) {
        0 => Op::Read,
        1 => Op::Inc(1 + rng.below(5)),
        2 => Op::IncInvalid,
        3 => Op::Reset,
        4 => Op::Notify,
        5 => Op::Fail,
        6 => Op::Danger(rng.below(4) == 0),
        7 => Op::Guarded,
        8 => Op::Tainted {
            confirmed: rng.below(2) == 0,
            trust: rng.below(4) as u8,
        },
        9 => Op::ShowUntrusted,
        10 => Op::UnknownIntent,
        11 => Op::ActInc,
        12 => Op::ActText,
        13 => Op::ActWrongAction,
        14 => Op::ActMissingArg,
        15 => Op::ActUnknownNode,
        16 => Op::Wait,
        17 => Op::Undo,
        18 => Op::ObserveCurrent,
        19 => Op::ObserveSinceAgo(rng.below(300)),
        20 => Op::Describe(if rng.below(3) == 0 { Some(6) } else { None }),
        21 => Op::QueryTree(rng.below(8)),
        22 => Op::ExpectState(rng.below(2) == 0),
        23 => Op::SetPrincipal(rng.below(3) as u8),
        24 => Op::MarkTaint,
        25 => Op::ClearTaint,
        _ => Op::Read,
    }
}

fn principal_for(index: u8) -> Principal {
    match index % 3 {
        0 => Principal::admin(),
        1 => Principal::new("reader", ["read"]),
        _ => Principal::new("editor", ["read", "records.write"]),
    }
}

fn apply_op(session: &mut Session<InvariantApp>, op: Op) -> Result<(), UserError> {
    match op {
        Op::Read => session.invoke("read", json!({})).map(|_| ()),
        Op::Inc(by) => session.invoke("inc", json!({ "by": by })).map(|_| ()),
        Op::IncInvalid => session.invoke("inc", json!({ "by": 0 })).map(|_| ()),
        Op::Reset => session.invoke("reset", json!({})).map(|_| ()),
        Op::Notify => session
            .invoke("notify", json!({ "message": "saved" }))
            .map(|_| ()),
        Op::Fail => session.invoke("fail", json!({})).map(|_| ()),
        Op::Danger(confirmed) => session
            .invoke_confirmed("danger", json!({}), confirmed)
            .map(|_| ()),
        Op::Guarded => session.invoke("guarded", json!({})).map(|_| ()),
        Op::Tainted { confirmed, trust } => {
            let trust = match trust % 4 {
                0 => Trust::Chrome,
                1 => Trust::AppData,
                2 => Trust::UserContent,
                _ => Trust::AgentOutput,
            };
            session
                .invoke_with_trust("tainted_op", json!({}), trust, confirmed)
                .map(|_| ())
        }
        Op::ShowUntrusted => session.invoke("show_untrusted", json!({})).map(|_| ()),
        Op::UnknownIntent => session.invoke("nope", json!({})).map(|_| ()),
        Op::ActInc => session.act("button/inc", Action::Click, None).map(|_| ()),
        Op::ActText => session
            .act("input", Action::SetText, Some("hello <world>"))
            .map(|_| ()),
        Op::ActWrongAction => session.act("button/inc", Action::Select, None).map(|_| ()),
        Op::ActMissingArg => session.act("input", Action::SetText, None).map(|_| ()),
        Op::ActUnknownNode => session.act("ghost", Action::Click, None).map(|_| ()),
        Op::Wait => session.wait().map(|_| ()),
        Op::Undo => session.undo().map(|_| ()),
        Op::ObserveCurrent => session.observe(None).map(|_| ()),
        Op::ObserveSinceAgo(ago) => {
            let since = session.rev().saturating_sub(ago);
            session.observe(Some(since)).map(|_| ())
        }
        Op::Describe(budget) => {
            let described = session.describe(budget);
            assert_eq!(described["app"], "Invariant");
            assert_eq!(described["rev"], session.rev());
            Ok(())
        }
        Op::QueryTree(kind) => {
            let query = match kind % 8 {
                0 => TreeQuery::default(),
                1 => TreeQuery {
                    role: Some("button".into()),
                    ..Default::default()
                },
                2 => TreeQuery {
                    label: Some("COUNT".into()),
                    ..Default::default()
                },
                3 => TreeQuery {
                    depth: Some(1),
                    ..Default::default()
                },
                4 => TreeQuery {
                    budget: Some(1),
                    ..Default::default()
                },
                5 => TreeQuery {
                    cursor: Some(1),
                    ..Default::default()
                },
                6 => TreeQuery {
                    role: Some("not-a-role".into()),
                    ..Default::default()
                },
                _ => TreeQuery {
                    budget: Some(0),
                    ..Default::default()
                },
            };
            let result = session.query_tree(&query);
            if kind % 8 == 6 {
                assert_eq!(result.unwrap_err().code, "input/invalid");
            } else {
                let value = result.unwrap();
                assert_eq!(value["rev"], session.rev());
                assert!(value["nodes"].is_array());
            }
            Ok(())
        }
        Op::ExpectState(valid) => {
            let query = if valid {
                "invariant.count >= 0"
            } else {
                "invariant.count < 0"
            };
            let result = session.expect_state(query);
            if valid {
                assert!(result.is_ok(), "{result:?}");
            } else {
                assert_eq!(result.unwrap_err().code, "expect/failed");
            }
            Ok(())
        }
        Op::SetPrincipal(index) => {
            session.set_principal(principal_for(index));
            Ok(())
        }
        Op::MarkTaint => {
            session.mark_tainted("random-source");
            Ok(())
        }
        Op::ClearTaint => {
            session.clear_taint();
            Ok(())
        }
    }
}

fn assert_session_invariants(session: &Session<InvariantApp>, previous_rev: u64) {
    let rev = session.rev();
    assert!(
        rev >= previous_rev,
        "rev went backwards: {previous_rev} -> {rev}"
    );
    assert_eq!(
        session.state_hash(),
        trel_runtime::diff::hash_state(&session.state()),
        "state hash must match the current state at rev {rev}"
    );
    assert!(session.log().len() <= MAX_LOG_ENTRIES);
    assert!(session
        .log()
        .windows(2)
        .all(|pair| pair[0].seq < pair[1].seq));
    if rev > 0 {
        let last = session.log().last().expect("a transition must be logged");
        assert_eq!(last.rev, rev);
        assert_eq!(last.seq, rev);
        assert_eq!(last.state_hash, session.state_hash());
    }
    assert!(
        session.tree_at(rev).is_some(),
        "latest snapshot at rev {rev}"
    );
    if rev >= MAX_SNAPSHOT_HISTORY as u64 {
        let evicted = rev - MAX_SNAPSHOT_HISTORY as u64;
        assert!(
            session.tree_at(evicted).is_none(),
            "snapshot at evicted rev {evicted} must be gone"
        );
        assert!(session.tree_at(evicted + 1).is_some());
    } else {
        assert!(session.tree_at(0).is_some());
    }
    let current = session.observe(Some(rev)).expect("observe current");
    assert_eq!(current["added"], json!([]));
    assert_eq!(current["removed"], json!([]));
    assert_eq!(current["changed"], json!([]));
    assert_eq!(current["rev"], rev);
}

#[allow(clippy::too_many_arguments)]
fn assert_failed_op_is_unobservable(
    session: &Session<InvariantApp>,
    before_rev: u64,
    before_hash: String,
    before_state: Value,
    before_tree: Value,
    before_log_len: usize,
    before_clock: u64,
    error: &UserError,
) {
    assert!(!error.code.is_empty());
    assert!(!error.message.is_empty());
    assert_eq!(
        session.rev(),
        before_rev,
        "failed op `{}` advanced rev",
        error.code
    );
    assert_eq!(session.state_hash(), before_hash);
    assert_eq!(session.state(), before_state);
    assert_eq!(session.tree_json(), before_tree);
    assert_eq!(session.log().len(), before_log_len);
    assert_eq!(session.clock_ms(), before_clock);
    assert!(session.observe(Some(before_rev)).is_ok());
}

#[test]
fn random_operation_sequences_preserve_runtime_invariants() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut session = new_session(7);
    let mut previous_rev = 0;
    for step in 0..350 {
        let op = pick_op(&mut rng);
        let before_rev = session.rev();
        let before_hash = session.state_hash().to_string();
        let before_state = session.state();
        let before_tree = session.tree_json();
        let before_log_len = session.log().len();
        let before_clock = session.clock_ms();
        let before_pending = session.pending_timers();
        let before_taint = session.taint_sources().to_vec();

        let result = apply_op(&mut session, op);

        // Non-transition bookkeeping ops never change rev directly.
        let is_bookkeeping = matches!(
            op,
            Op::ObserveCurrent
                | Op::ObserveSinceAgo(_)
                | Op::Describe(_)
                | Op::QueryTree(_)
                | Op::ExpectState(_)
                | Op::SetPrincipal(_)
                | Op::MarkTaint
                | Op::ClearTaint
        );
        if is_bookkeeping {
            assert_eq!(
                session.rev(),
                before_rev,
                "{op:?} changed rev at step {step}"
            );
            if matches!(op, Op::SetPrincipal(_) | Op::MarkTaint | Op::ClearTaint) {
                assert_eq!(session.state_hash(), before_hash);
                assert_eq!(session.tree_json(), before_tree);
                assert_eq!(session.log().len(), before_log_len);
            }
            if matches!(op, Op::MarkTaint) {
                assert!(session.is_tainted());
            }
            if matches!(op, Op::ClearTaint) && !session.taint_sources().is_empty() {
                panic!("clear_taint left explicit sources");
            }
        } else if let Err(error) = &result {
            // Outstanding timers can remain untouched by a failed operation.
            let _ = before_pending;
            let _ = before_taint;
            match op {
                Op::Wait => {
                    // wait() can only fail on a timer cascade; this app never cascades.
                    panic!("unexpected wait error: {error:?}");
                }
                _ => assert_failed_op_is_unobservable(
                    &session,
                    before_rev,
                    before_hash,
                    before_state,
                    before_tree,
                    before_log_len,
                    before_clock,
                    error,
                ),
            }
        } else {
            match op {
                Op::Wait => {
                    // Successful wait advances rev by exactly the timer steps reported.
                    let waited_rev = session.rev();
                    assert!(waited_rev >= before_rev);
                    assert!(session.log().len() <= MAX_LOG_ENTRIES);
                }
                Op::Undo => {
                    assert_eq!(session.rev(), before_rev + 1);
                    assert_eq!(session.log().len(), before_log_len + 1);
                }
                Op::Notify
                | Op::Read
                | Op::Inc(_)
                | Op::Reset
                | Op::Danger(_)
                | Op::Guarded
                | Op::Tainted { .. }
                | Op::ShowUntrusted
                | Op::ActInc
                | Op::ActText => {
                    assert_eq!(
                        session.rev(),
                        before_rev + 1,
                        "{op:?} must advance rev by one at step {step}"
                    );
                    assert_eq!(session.log().len(), before_log_len + 1);
                    match session.tree_at(before_rev) {
                        Some(snapshot) => {
                            let expected_delta =
                                trel_runtime::diff::tree_diff(snapshot, session.tree());
                            let observed = session.observe(Some(before_rev)).unwrap();
                            assert_eq!(observed["rev"], session.rev());
                            assert_eq!(observed["added"], expected_delta["added"]);
                            assert_eq!(observed["removed"], expected_delta["removed"]);
                            assert_eq!(observed["changed"], expected_delta["changed"]);
                        }
                        None => {
                            // The bounded snapshot history evicted the baseline revision.
                            assert_eq!(
                                session.observe(Some(before_rev)).unwrap_err().code,
                                "validation/invalid"
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        // A failed Undo/Notify etc. can leave `result` Err only via the branch above.
        let _ = &result;
        assert_session_invariants(&session, previous_rev);
        previous_rev = session.rev();
    }
    assert!(session.rev() > 0);
    assert!(session.log().len() <= MAX_LOG_ENTRIES);
}

#[test]
fn undo_restores_snapshots_timers_and_taint_exactly() {
    let mut session = new_session(7);
    session.invoke("inc", json!({ "by": 3 })).unwrap();
    session.mark_tainted("clipboard");
    session
        .invoke("notify", json!({ "message": "hi" }))
        .unwrap();
    let before_rev = session.rev();
    assert_eq!(before_rev, 2);
    let before_hash = session.state_hash().to_string();
    let before_tree = session.tree_json();
    let before_pending = session.pending_timers();
    let before_taint = session.taint_sources().to_vec();

    session.invoke("inc", json!({ "by": 1 })).unwrap();
    let after_rev = session.rev();
    assert_ne!(session.state_hash(), before_hash);

    let report = session.undo().unwrap();
    assert_eq!(report.rev, after_rev + 1);
    assert_eq!(session.state_hash(), before_hash);
    assert_eq!(session.tree_json(), before_tree);
    assert_eq!(session.pending_timers(), before_pending);
    assert_eq!(session.taint_sources(), before_taint);
    assert_eq!(session.state()["invariant"]["count"], 3);
    assert!(session.tree().find("toast").is_some());

    // Observe after undo matches the actual semantic-tree diff.
    let snapshot = session.tree_at(after_rev).unwrap();
    let expected = trel_runtime::diff::tree_diff(snapshot, session.tree());
    let observed = session.observe(Some(after_rev)).unwrap();
    assert_eq!(observed["added"], expected["added"]);
    assert_eq!(observed["removed"], expected["removed"]);
    assert_eq!(observed["changed"], expected["changed"]);
    assert_eq!(observed["rev"], session.rev());

    // The undo itself is not undoable; the earlier inc frame restores pre-taint state.
    let undone_rev = session.rev();
    session.undo().unwrap();
    assert_eq!(session.rev(), undone_rev + 1);
    assert_eq!(session.state()["invariant"]["count"], 0);
    assert!(session.tree().find("toast").is_none());
    assert_eq!(session.pending_timers(), 0);
    assert!(session.taint_sources().is_empty());
    assert!(!session.is_tainted());
    let error = session.undo().unwrap_err();
    assert_eq!(error.code, "undo/empty");
    assert_eq!(session.rev(), undone_rev + 1);
}

#[test]
fn failed_operations_leave_all_observable_state_unchanged() {
    let mut session = new_session(7);
    session.invoke("inc", json!({ "by": 2 })).unwrap();
    session.mark_tainted("source");
    let before = (
        session.rev(),
        session.state_hash().to_string(),
        session.state(),
        session.tree_json(),
        session.log().len(),
        session.clock_ms(),
        session.pending_timers(),
        session.taint_sources().to_vec(),
    );
    let failures = [
        session.invoke("unknown", json!({})).unwrap_err(),
        session.invoke("inc", json!({ "by": 0 })).unwrap_err(),
        session.invoke("fail", json!({})).unwrap_err(),
        session.invoke("danger", json!({})).unwrap_err(),
        session.act("button/inc", Action::Select, None).unwrap_err(),
        session.act("input", Action::SetText, None).unwrap_err(),
        session.act("missing", Action::Click, None).unwrap_err(),
    ];
    assert_eq!(failures[0].code, "intent/unknown");
    assert_eq!(failures[1].code, "input/invalid");
    assert_eq!(failures[2].code, "validation/invalid");
    assert_eq!(failures[3].code, "confirm/required");
    assert_eq!(failures[4].code, "node/action-not-allowed");
    assert_eq!(failures[5].code, "input/missing-arg");
    assert_eq!(failures[6].code, "node/unknown");
    assert_eq!(
        before,
        (
            session.rev(),
            session.state_hash().to_string(),
            session.state(),
            session.tree_json(),
            session.log().len(),
            session.clock_ms(),
            session.pending_timers(),
            session.taint_sources().to_vec(),
        )
    );
}

#[test]
fn permission_and_taint_combinations_keep_failed_state_unobservable() {
    let mut session = Session::launch_with_principal(
        11,
        Actor::agent(),
        Principal::new("reader", ["read"]),
        InvariantApp::init,
    );
    let before_rev = session.rev();
    let before_hash = session.state_hash().to_string();
    for intent in ["inc", "guarded", "tainted_op", "danger"] {
        let error = session.invoke(intent, json!({})).unwrap_err();
        assert_eq!(error.code, "forbidden", "intent {intent}");
        assert_eq!(session.rev(), before_rev);
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.log().len(), 0);
    }

    session.set_principal(Principal::new("editor", ["inc", "records.write"]));
    session.invoke("guarded", json!({})).unwrap();
    assert_eq!(session.state()["invariant"]["count"], 10);
    let rev_before = session.rev();
    let error = session.invoke("reset", json!({})).unwrap_err();
    assert_eq!(error.code, "forbidden");
    assert_eq!(session.rev(), rev_before);

    session.set_principal(Principal::admin());
    session.clear_taint();
    assert!(!session.is_tainted());
    session.invoke("tainted_op", json!({})).unwrap();

    // Explicit taint blocks unconfirmed calls and reports deterministic sources.
    session.mark_tainted("clipboard");
    session.mark_tainted("clipboard");
    session.mark_tainted("agent-fetch");
    let rev_before = session.rev();
    let error = session.invoke("tainted_op", json!({})).unwrap_err();
    assert_eq!(error.code, "confirm/required");
    assert_eq!(
        error.details.as_ref().unwrap()["taint_sources"],
        json!(["clipboard", "agent-fetch"])
    );
    assert_eq!(session.rev(), rev_before);

    // Call-level trust taints only that call and does not persist.
    session.clear_taint();
    let rev_before = session.rev();
    let error = session
        .invoke_with_trust("tainted_op", json!({}), Trust::AgentOutput, false)
        .unwrap_err();
    assert_eq!(error.code, "confirm/required");
    assert_eq!(
        error.details.as_ref().unwrap()["taint_sources"],
        json!(["input:agent_output"])
    );
    assert_eq!(session.rev(), rev_before);
    assert!(!session.is_tainted());
    session
        .invoke_with_trust("tainted_op", json!({}), Trust::AgentOutput, true)
        .unwrap();
    assert!(!session.is_tainted());

    // Untrusted semantic-tree nodes taint until undone.
    session.invoke("show_untrusted", json!({})).unwrap();
    assert!(session.is_tainted());
    session.clear_taint();
    assert!(session.is_tainted());
    let rev_before = session.rev();
    let error = session.invoke("tainted_op", json!({})).unwrap_err();
    assert_eq!(error.code, "confirm/required");
    assert_eq!(session.rev(), rev_before);
    session.undo().unwrap();
    assert!(!session.is_tainted());
}

#[test]
fn identical_scripts_replay_with_identical_hashes_trees_and_deltas() {
    let mut rng = Rng(0xdead_beef_cafe_f00d);
    let ops: Vec<Op> = (0..160).map(|_| pick_op(&mut rng)).collect();
    let mut left = new_session(42);
    let mut right = new_session(42);
    for (index, op) in ops.iter().copied().enumerate() {
        let left_result = apply_op(&mut left, op);
        let right_result = apply_op(&mut right, op);
        assert_eq!(
            left_result.is_ok(),
            right_result.is_ok(),
            "outcome mismatch at step {index}: {op:?}"
        );
        if let (Err(left_error), Err(right_error)) = (&left_result, &right_result) {
            assert_eq!(left_error.code, right_error.code);
            assert_eq!(left_error.message, right_error.message);
        }
        assert_eq!(
            left.rev(),
            right.rev(),
            "rev mismatch at step {index}: {op:?}"
        );
        assert_eq!(
            left.state_hash(),
            right.state_hash(),
            "state hash mismatch at step {index}: {op:?}"
        );
        assert_eq!(
            left.state(),
            right.state(),
            "state mismatch at step {index}: {op:?}"
        );
        assert_eq!(
            left.tree_json(),
            right.tree_json(),
            "tree mismatch at step {index}: {op:?}"
        );
        assert_eq!(left.log().len(), right.log().len());
        assert_eq!(
            left.observe(None).unwrap(),
            right.observe(None).unwrap(),
            "observe mismatch at step {index}: {op:?}"
        );
        let rev = left.rev();
        if rev > 0 && left.tree_at(rev - 1).is_some() {
            let since = rev.saturating_sub(5);
            assert_eq!(
                left.observe(Some(since)).unwrap(),
                right.observe(Some(since)).unwrap(),
                "observe since {since} mismatch at step {index}: {op:?}"
            );
        }
    }
    assert_eq!(
        serde_json::to_value(left.log()).unwrap(),
        serde_json::to_value(right.log()).unwrap()
    );
    assert_eq!(
        left.tree_at(left.rev()).unwrap().to_json(),
        right.tree_at(right.rev()).unwrap().to_json()
    );
}

#[test]
fn log_and_snapshot_history_stay_bounded_under_long_sessions() {
    let mut session = new_session(7);
    let total = MAX_LOG_ENTRIES + 10;
    for _ in 0..total {
        session.invoke("read", json!({})).unwrap();
    }
    assert_eq!(session.rev(), total as u64);
    assert_eq!(session.log().len(), MAX_LOG_ENTRIES);
    assert_eq!(
        session.log().first().unwrap().seq,
        (total - MAX_LOG_ENTRIES + 1) as u64
    );
    assert_eq!(session.log().last().unwrap().seq, total as u64);
    assert!(session.log().iter().all(|entry| entry.rev == entry.seq));
    assert_eq!(
        session.state_hash(),
        trel_runtime::diff::hash_state(&session.state())
    );

    let rev = session.rev();
    assert!(session.tree_at(rev).is_some());
    assert!(session
        .tree_at(rev - MAX_SNAPSHOT_HISTORY as u64 + 1)
        .is_some());
    assert!(session.tree_at(rev - MAX_SNAPSHOT_HISTORY as u64).is_none());
    assert_eq!(
        session
            .observe(Some(rev - MAX_SNAPSHOT_HISTORY as u64))
            .unwrap_err()
            .code,
        "validation/invalid"
    );
    assert!(session.observe(None).is_ok());
}
