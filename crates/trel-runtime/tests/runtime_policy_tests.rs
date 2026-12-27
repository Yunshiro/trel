use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PolicyApp {
    count: i64,
    show_untrusted: bool,
    init_principal: String,
}

impl AppInit for PolicyApp {
    fn init(cx: &mut Ctx) -> Self {
        Self {
            count: 0,
            show_untrusted: false,
            init_principal: cx.principal().id().to_string(),
        }
    }
}

impl App for PolicyApp {
    fn name(&self) -> &'static str {
        "Policy"
    }

    fn view(&self) -> SemanticTree {
        let mut children =
            vec![Node::new("count", Role::Text, "Count").value(self.count.to_string())];
        if self.show_untrusted {
            children.push(
                Node::new("untrusted-note", Role::Text, "Untrusted note")
                    .origin(Origin::user_content("notes:external")),
            );
        }
        SemanticTree::new(Node::new("app", Role::Window, "Policy").children(children))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Policy",
            "state": {
                "count": self.count,
                "show_untrusted": self.show_untrusted,
                "init_principal": self.init_principal
            }
        })
    }

    fn state(&self) -> Value {
        json!({
            "policy": {
                "count": self.count,
                "show_untrusted": self.show_untrusted,
                "init_principal": self.init_principal
            }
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
            IntentSpec::new("read", "Read", "Read the counter.")
                .schema(json!({ "type": "object" })),
            IntentSpec::new("write", "Write", "Increment the counter.")
                .schema(json!({ "type": "object" }))
                .risk(Risk::Write)
                .undoable(true)
                .capability("records.write"),
            IntentSpec::new("guarded", "Guarded", "Requires its own capability.")
                .schema(json!({ "type": "object" }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new(
                "tainted_op",
                "Tainted op",
                "Requires confirmation when tainted.",
            )
            .schema(json!({ "type": "object" }))
            .risk(Risk::Write)
            .confirm(Confirm::WhenTainted)
            .undoable(true),
            IntentSpec::new("reveal_untrusted", "Reveal", "Show user content.")
                .schema(json!({ "type": "object" }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new("danger", "Danger", "Always requires confirmation.")
                .schema(json!({ "type": "object" }))
                .risk(Risk::Destructive)
                .confirm(Confirm::Always)
                .undoable(true),
            IntentSpec::new("whoami", "Who am I", "Report caller principal and actor.")
                .schema(json!({ "type": "object" })),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "read" => Ok(TransitionOutcome::ok(json!({ "count": self.count }))),
            "write" => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            "guarded" => {
                self.count += 10;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            "tainted_op" => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            "reveal_untrusted" => {
                self.show_untrusted = true;
                Ok(TransitionOutcome::ok(json!({ "shown": true })).undoable(true))
            }
            "danger" => {
                self.count = 0;
                Ok(TransitionOutcome::ok(json!({ "count": 0 })).undoable(true))
            }
            "whoami" => Ok(TransitionOutcome::ok(json!({
                "principal": cx.principal().id(),
                "can_write": cx.principal().has("records.write"),
                "actor": cx.actor().as_str(),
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

fn policy_session(principal: Principal) -> Session<PolicyApp> {
    Session::launch_with_principal(11, Actor::agent(), principal, PolicyApp::init)
}

#[test]
fn default_constructors_keep_admin_and_share_principal_with_ctx() {
    let launched = Session::launch(11, PolicyApp::init);
    assert_eq!(launched.principal().id(), "local");
    assert!(launched.principal().has("anything"));
    assert_eq!(launched.state()["policy"]["init_principal"], "local");

    let mut as_test = Session::launch_as(11, Actor::test(), PolicyApp::init);
    assert!(as_test.principal().has("records.write"));
    let who = as_test.invoke("whoami", json!({})).unwrap();
    assert_eq!(who.result["principal"], "local");
    assert_eq!(who.result["actor"], "test");
    assert!(who.result["can_write"].as_bool().unwrap());

    // Admin can invoke every intent, including restricted ones.
    as_test.invoke("write", json!({})).unwrap();
    as_test.invoke("guarded", json!({})).unwrap();
    as_test.invoke("tainted_op", json!({})).unwrap();
    as_test.invoke_confirmed("danger", json!({}), true).unwrap();
}

#[test]
fn restricted_principal_is_denied_unless_capability_matches() {
    let mut s = policy_session(Principal::new("reader", ["read", "whoami"]));
    assert_eq!(s.principal().id(), "reader");
    assert_eq!(s.state()["policy"]["init_principal"], "reader");

    let who = s.invoke("whoami", json!({})).unwrap();
    assert_eq!(who.result["principal"], "reader");
    assert!(!who.result["can_write"].as_bool().unwrap());

    s.invoke("read", json!({})).unwrap();

    let error = s.invoke("write", json!({})).unwrap_err();
    assert_eq!(error.code, "forbidden");
    assert_eq!(error.details.as_ref().unwrap()["intent"], "write");
    assert_eq!(
        error.details.as_ref().unwrap()["capability"],
        "records.write"
    );
    assert_eq!(error.details.as_ref().unwrap()["principal"], "reader");
    assert_eq!(s.rev(), 2);
    assert_eq!(s.state()["policy"]["count"], 0);
    assert_eq!(s.log().len(), 2);

    // Permission is checked before confirmation.
    let error = s.invoke("danger", json!({})).unwrap_err();
    assert_eq!(error.code, "forbidden");
    assert_eq!(error.details.as_ref().unwrap()["capability"], "danger");

    // Default capability is the intent name; an override only grants the mapped capability.
    let mut editor = policy_session(Principal::new("editor", ["records.write"]));
    editor.invoke("write", json!({})).unwrap();
    let error = editor.invoke("guarded", json!({})).unwrap_err();
    assert_eq!(error.code, "forbidden");
    assert_eq!(error.details.as_ref().unwrap()["capability"], "guarded");

    // Principals can be switched at runtime.
    s.set_principal(Principal::new("editor", ["records.write"]));
    s.invoke("write", json!({})).unwrap();
    assert_eq!(s.state()["policy"]["count"], 1);
}

#[test]
fn when_tainted_requires_confirmation_only_with_taint() {
    let mut s = policy_session(Principal::admin());

    // Un-tainted: no confirmation needed.
    s.invoke("tainted_op", json!({})).unwrap();
    assert_eq!(s.state()["policy"]["count"], 1);

    s.mark_tainted("clipboard");
    s.mark_tainted("clipboard");
    s.mark_tainted("external-fetch");
    assert_eq!(s.taint_sources(), &["clipboard", "external-fetch"]);
    assert!(s.is_tainted());

    let rev_before = s.rev();
    let error = s.invoke("tainted_op", json!({})).unwrap_err();
    assert_eq!(error.code, "confirm/required");
    let details = error.details.as_ref().unwrap();
    assert_eq!(details["intent"], "tainted_op");
    assert_eq!(details["confirm"], "when_tainted");
    assert_eq!(details["tainted"], true);
    assert_eq!(
        details["taint_sources"],
        json!(["clipboard", "external-fetch"])
    );
    assert_eq!(s.rev(), rev_before);
    assert_eq!(s.state()["policy"]["count"], 1);

    // Confirmed calls pass while still tainted.
    s.invoke_confirmed("tainted_op", json!({}), true).unwrap();
    assert_eq!(s.state()["policy"]["count"], 2);

    // Never intents ignore taint; Always intents still require confirmation.
    s.invoke("read", json!({})).unwrap();
    let error = s.invoke("danger", json!({})).unwrap_err();
    assert_eq!(error.code, "confirm/required");
    assert_eq!(error.details.as_ref().unwrap()["confirm"], "always");

    s.clear_taint();
    assert!(!s.is_tainted());
    s.invoke("tainted_op", json!({})).unwrap();
    assert_eq!(s.state()["policy"]["count"], 3);
}

#[test]
fn when_tainted_considers_input_trust_and_tree_origin() {
    let mut s = policy_session(Principal::admin());

    let error = s
        .invoke_with_trust("tainted_op", json!({}), Trust::AgentOutput, false)
        .unwrap_err();
    assert_eq!(error.code, "confirm/required");
    let details = error.details.as_ref().unwrap();
    assert_eq!(details["confirm"], "when_tainted");
    assert_eq!(details["taint_sources"], json!(["input:agent_output"]));
    // Call-level input trust does not persist on the session.
    assert!(!s.is_tainted());

    let error = s
        .invoke_with_trust("tainted_op", json!({}), Trust::UserContent, false)
        .unwrap_err();
    assert_eq!(error.code, "confirm/required");
    assert_eq!(
        error.details.as_ref().unwrap()["taint_sources"],
        json!(["input:user_content"])
    );

    // Trusted input origins do not taint the call.
    s.invoke_with_trust("tainted_op", json!({}), Trust::Chrome, false)
        .unwrap();
    s.invoke_with_trust("tainted_op", json!({}), Trust::AppData, false)
        .unwrap();
    // Confirmed tainted input is allowed.
    s.invoke_with_trust("tainted_op", json!({}), Trust::UserContent, true)
        .unwrap();

    // A node carrying untrusted origin taints the session.
    s.invoke("reveal_untrusted", json!({})).unwrap();
    assert!(s.is_tainted());
    let rev_before = s.rev();
    let error = s.invoke("tainted_op", json!({})).unwrap_err();
    assert_eq!(error.code, "confirm/required");
    assert_eq!(
        error.details.as_ref().unwrap()["taint_sources"],
        json!(["node:untrusted-note:user_content"])
    );
    assert_eq!(s.rev(), rev_before);
    s.invoke_confirmed("tainted_op", json!({}), true).unwrap();
    // Tree-derived taint cannot be cleared by clearing explicit sources; undo removes the node.
    s.clear_taint();
    assert!(s.is_tainted());
    s.undo().unwrap(); // reverts the confirmed tainted_op; reveal_untrusted is still in effect
    assert!(s.is_tainted());
    s.undo().unwrap(); // reverts reveal_untrusted
    assert!(!s.is_tainted());
}

#[test]
fn undo_restores_taint_state_with_the_snapshot() {
    let mut s = policy_session(Principal::admin());

    s.invoke("tainted_op", json!({})).unwrap();
    assert_eq!(s.state()["policy"]["count"], 1);

    s.mark_tainted("after-op");
    assert!(s.is_tainted());
    s.undo().unwrap();
    assert_eq!(s.state()["policy"]["count"], 0);
    assert!(!s.is_tainted());
    assert!(s.taint_sources().is_empty());
    // Untainted again, so confirmation is not required.
    s.invoke("tainted_op", json!({})).unwrap();

    s.mark_tainted("before-op");
    s.invoke_confirmed("tainted_op", json!({}), true).unwrap();
    assert_eq!(s.state()["policy"]["count"], 2);
    s.clear_taint();
    assert!(!s.is_tainted());
    s.undo().unwrap();
    assert_eq!(s.state()["policy"]["count"], 1);
    assert!(s.is_tainted());
    assert_eq!(s.taint_sources(), &["before-op"]);
}

#[test]
fn intent_spec_capability_defaults_and_is_serde_compatible() {
    let plain = IntentSpec::new("tasks_delete", "Delete", "Delete tasks.")
        .risk(Risk::Destructive)
        .confirm(Confirm::Always);
    assert_eq!(plain.capability, None);
    assert_eq!(plain.required_capability(), "tasks_delete");
    let serialized = serde_json::to_value(&plain).unwrap();
    assert!(serialized.get("capability").is_none());

    let overridden = plain.clone().capability("tasks.manage");
    assert_eq!(overridden.required_capability(), "tasks.manage");
    let serialized = serde_json::to_value(&overridden).unwrap();
    assert_eq!(serialized["capability"], "tasks.manage");

    // Older manifests without the optional field still deserialize.
    let legacy = json!({
        "name": "tasks_delete",
        "title": "Delete",
        "description": "Delete tasks.",
        "inputSchema": { "type": "object" },
        "risk": "destructive",
        "confirm": "always",
        "undoable": true,
        "mapsTo": "screens.Tasks#delete"
    });
    let parsed: IntentSpec = serde_json::from_value(legacy).unwrap();
    assert_eq!(parsed.capability, None);
    assert_eq!(parsed.required_capability(), "tasks_delete");
}
