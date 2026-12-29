//! End-to-end integration between `trel-runtime::Session` and the native GPUI
//! renderer.
//!
//! This proves the host loop the native renderer expects actually works:
//! a rendered action callback feeds `Session::act`, the host publishes
//! `Session::tree()` back through `TrelView::set_tree`, and undo/redo updates
//! the rendered tree the same way. Everything runs on GPUI's mock platform
//! (no GPU/display required).

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use support::Driver;
use trel_render_gpui::{ActionEvent, RenderOptions, TextChangeEvent};
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CounterApp {
    count: i64,
    note: String,
}

impl AppInit for CounterApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self {
            count: 0,
            note: String::new(),
        }
    }
}

impl App for CounterApp {
    fn name(&self) -> &'static str {
        "Counter"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(
            Node::new("app", Role::Window, "Counter").child(
                Node::new("counter", Role::Screen, "Counter")
                    .child(Node::new("counter/title", Role::Heading, "Counter"))
                    .child(
                        Node::new(
                            "counter/value",
                            Role::Text,
                            format!("Count: {}", self.count),
                        )
                        .value(self.count.to_string()),
                    )
                    .child(
                        Node::new("counter/inc", Role::Button, "Increment")
                            .description("primary")
                            .action(Action::Click),
                    )
                    .child(
                        Node::new("counter/reset", Role::Button, "Reset")
                            .action(Action::Click)
                            .enabled(self.count != 0),
                    )
                    .child(
                        Node::new("counter/note", Role::TextInput, "Note")
                            .value(self.note.clone())
                            .action(Action::SetText),
                    ),
            ),
        )
    }

    fn describe(&self) -> Value {
        json!({ "screen": "Counter", "count": self.count })
    }

    fn state(&self) -> Value {
        json!({ "count": self.count, "note": self.note })
    }

    fn snapshot(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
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
        arg: Option<&str>,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match (node, action) {
            ("counter/inc", Action::Click) => {
                self.count += 1;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            ("counter/reset", Action::Click) => {
                self.count = 0;
                Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
            }
            ("counter/note", Action::SetText) => {
                self.note = arg.unwrap_or_default().to_string();
                Ok(TransitionOutcome::ok(json!({ "note": self.note })).undoable(true))
            }
            _ => Err(UserError::action_not_allowed(
                node,
                action,
                &[Action::Click, Action::SetText],
            )),
        }
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }
}

struct Host {
    session: Rc<RefCell<Session<CounterApp>>>,
    actions: Rc<RefCell<Vec<ActionEvent>>>,
    text_changes: Rc<RefCell<Vec<TextChangeEvent>>>,
}

impl Host {
    fn new() -> Self {
        Self {
            session: Rc::new(RefCell::new(Session::launch(7, CounterApp::init))),
            actions: Rc::new(RefCell::new(Vec::new())),
            text_changes: Rc::new(RefCell::new(Vec::new())),
        }
    }

    fn options(&self) -> RenderOptions {
        let actions = Rc::clone(&self.actions);
        let text_changes = Rc::clone(&self.text_changes);
        RenderOptions::default()
            .on_action(move |event| actions.borrow_mut().push(event))
            .on_text_change(move |event| text_changes.borrow_mut().push(event))
    }

    /// Applies queued renderer events to the session and republishes its tree.
    fn pump(&self, driver: &mut Driver) {
        let actions: Vec<ActionEvent> = self.actions.borrow_mut().drain(..).collect();
        for event in actions {
            self.session
                .borrow_mut()
                .act(&event.node_id, event.action, None)
                .unwrap_or_else(|error| panic!("session act failed: {error}"));
        }
        let changes: Vec<TextChangeEvent> = self.text_changes.borrow_mut().drain(..).collect();
        for change in changes {
            if change.composing {
                continue;
            }
            self.session
                .borrow_mut()
                .act(&change.node_id, Action::SetText, Some(&change.text))
                .unwrap_or_else(|error| panic!("session set-text failed: {error}"));
        }
        let tree = self.session.borrow().tree().clone();
        driver
            .view
            .update(&mut driver.cx, |view, cx| view.set_tree(tree, cx));
        driver.draw();
        let published = self.session.borrow().tree().clone();
        let rendered = driver
            .view
            .update(&mut driver.cx, |view, _| view.tree().clone());
        assert_eq!(
            rendered, published,
            "TrelView must render exactly the session tree the host publishes"
        );
    }
}

fn node_value(driver: &mut Driver, node_id: &str) -> Option<String> {
    driver.view.update(&mut driver.cx, |view, _| {
        view.tree()
            .find(node_id)
            .and_then(|node| node.value.clone())
    })
}

#[test]
fn session_actions_text_edits_and_undo_drive_the_native_view() {
    let host = Host::new();
    let initial = host.session.borrow().tree().clone();
    let mut driver = Driver::open(initial, &host.options());
    driver.cx.update(|window, _| window.activate_window());
    driver.draw_until_settled();

    assert_eq!(
        node_value(&mut driver, "counter/value").as_deref(),
        Some("0")
    );

    driver.click_node("counter/inc");
    host.pump(&mut driver);
    assert_eq!(
        node_value(&mut driver, "counter/value").as_deref(),
        Some("1")
    );
    assert!(
        host.session
            .borrow()
            .tree()
            .find("counter/reset")
            .expect("reset button")
            .state
            .enabled
    );

    driver.click_node("counter/inc");
    host.pump(&mut driver);
    assert_eq!(
        node_value(&mut driver, "counter/value").as_deref(),
        Some("2")
    );
    assert_eq!(host.session.borrow().state()["count"], json!(2));

    // Text edits arrive as on_text_change events and go through Session::act.
    driver.click_node("counter/note");
    driver.keystrokes("hi");
    host.pump(&mut driver);
    assert_eq!(host.session.borrow().state()["note"], json!("hi"));
    assert_eq!(
        node_value(&mut driver, "counter/note").as_deref(),
        Some("hi")
    );

    // Runtime undo/redo keeps the rendered tree in sync with the session.
    host.session.borrow_mut().undo().expect("undo note edit");
    let tree = host.session.borrow().tree().clone();
    driver
        .view
        .update(&mut driver.cx, |view, cx| view.set_tree(tree, cx));
    driver.draw();
    assert_eq!(host.session.borrow().state()["note"], json!(""));
    assert_eq!(node_value(&mut driver, "counter/note").as_deref(), Some(""));
    assert_eq!(
        host.session
            .borrow()
            .tree()
            .find("counter/value")
            .unwrap()
            .value
            .as_deref(),
        Some("2"),
        "undo only reverts the last transition"
    );

    host.session.borrow_mut().redo().expect("redo note edit");
    let tree = host.session.borrow().tree().clone();
    driver
        .view
        .update(&mut driver.cx, |view, cx| view.set_tree(tree, cx));
    driver.draw();
    assert_eq!(host.session.borrow().state()["note"], json!("hi"));
    assert_eq!(
        node_value(&mut driver, "counter/note").as_deref(),
        Some("hi")
    );
}
