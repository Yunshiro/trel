//! Minimal native app wired to a deterministic `trel-runtime::Session`.
//!
//! The renderer reports actions/text changes to a queue; a foreground task
//! drains that queue into `Session::act` and publishes `Session::tree()`
//! back to the view with `TrelView::set_tree`. Undo/redo work the same way
//! because the session tree is the single rendered source of truth.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example session_counter`

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_render_gpui::{open_window, ActionEvent, RenderOptions, TextChangeEvent};
use trel_runtime::*;

enum RendererEvent {
    Action(ActionEvent),
    Text(TextChangeEvent),
}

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

fn main() {
    let application = gpui_platform::application();
    application.run(|cx| {
        let session = Rc::new(RefCell::new(Session::launch(7, CounterApp::init)));
        let queue: Rc<RefCell<VecDeque<RendererEvent>>> = Rc::new(RefCell::new(VecDeque::new()));
        let options = {
            let action_queue = Rc::clone(&queue);
            let text_queue = Rc::clone(&queue);
            RenderOptions::default()
                .title("Trel Session Counter")
                .size(480.0, 340.0)
                .on_action(move |event| {
                    action_queue
                        .borrow_mut()
                        .push_back(RendererEvent::Action(event))
                })
                .on_text_change(move |event| {
                    text_queue
                        .borrow_mut()
                        .push_back(RendererEvent::Text(event))
                })
        };
        let tree = session.borrow().tree().clone();
        let task = open_window(cx, tree, options);
        cx.spawn(async move |cx| {
            let handle = match task.await {
                Ok(handle) => handle,
                Err(error) => {
                    eprintln!("failed to open window: {error}");
                    return;
                }
            };
            let _ = handle.update(cx, |_view, window, cx| {
                cx.spawn_in(window, async move |this, cx| loop {
                    const FRAME: Duration = Duration::from_millis(16);
                    cx.background_executor().timer(FRAME).await;
                    let events: Vec<RendererEvent> = queue.borrow_mut().drain(..).collect();
                    if events.is_empty() {
                        continue;
                    }
                    for event in events {
                        let result = match event {
                            RendererEvent::Action(action) => {
                                session
                                    .borrow_mut()
                                    .act(&action.node_id, action.action, None)
                            }
                            RendererEvent::Text(change) if change.composing => continue,
                            RendererEvent::Text(change) => session.borrow_mut().act(
                                &change.node_id,
                                Action::SetText,
                                Some(&change.text),
                            ),
                        };
                        if let Err(error) = result {
                            eprintln!("session transition failed: {error}");
                        }
                    }
                    let tree = session.borrow().tree().clone();
                    if this.update(cx, |view, cx| view.set_tree(tree, cx)).is_err() {
                        break;
                    }
                })
                .detach();
            });
        })
        .detach();
        cx.activate(true);
    });
}
