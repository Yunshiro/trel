//! Async host ingestion example: background producer thread -> channel -> foreground
//! `Session::signal_batch` -> `TrelView::set_tree`.
//!
//! `Session`/`App` are foreground-owned (`App: 'static`, no `Send` requirement), so the
//! session lives in an `Rc<RefCell<_>>` on the GPUI main thread. A background thread
//! simulates an OpenCode SSE reader and sends JSON-like `SignalEvent`s over
//! `std::sync::mpsc`; a 16ms foreground task drains and batches them into
//! `Session::signal_batch` (the runtime accepts 1..=256 events per call; this example
//! caps each batch at 64 and leaves the rest for the next tick).
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example async_host`

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_render_gpui::{open_window, ActionEvent, RenderOptions};
use trel_runtime::*;

/// Upper bound on events drained into one `Session::signal_batch` call. The runtime
/// limit is `MAX_SIGNAL_BATCH` (256); keeping a smaller batch bounds per-frame work.
const MAX_BATCH: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StreamApp {
    message: String,
    status: String,
}

impl StreamApp {
    fn new() -> Self {
        Self {
            message: String::new(),
            status: "streaming".to_string(),
        }
    }
}

impl AppInit for StreamApp {
    fn init(_cx: &mut Ctx<'_>) -> Self {
        Self::new()
    }
}

impl App for StreamApp {
    fn name(&self) -> &'static str {
        "Stream"
    }

    fn view(&self) -> SemanticTree {
        let chars = self.message.chars().count();
        let body = if self.message.is_empty() {
            "(waiting for stream...)".to_string()
        } else {
            self.message.clone()
        };
        SemanticTree::new(
            Node::new("app", Role::Window, "Async Host").child(
                Node::new("stream", Role::Screen, "Async Host")
                    .child(Node::new(
                        "stream/title",
                        Role::Heading,
                        "Async host events",
                    ))
                    .child(
                        Node::new(
                            "stream/status",
                            Role::Status,
                            format!("Status: {}", self.status),
                        )
                        .value(self.status.clone()),
                    )
                    .child(Node::new("stream/message", Role::Text, body))
                    .child(
                        Node::new("stream/stats", Role::Text, format!("{chars} characters"))
                            .value(chars.to_string()),
                    )
                    .child(
                        Node::new("stream/stop", Role::Button, "Stop")
                            .description("primary")
                            .action(Action::Click),
                    ),
            ),
        )
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Async Host",
            "state": { "status": self.status, "chars": self.message.chars().count() },
        })
    }

    fn state(&self) -> Value {
        json!({ "message": self.message, "status": self.status })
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
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::unknown_intent(intent))
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        match (node, action) {
            ("stream/stop", Action::Click) => {
                self.status = "stopped".to_string();
                Ok(TransitionOutcome::ok(json!({ "status": self.status })))
            }
            _ => Err(UserError::action_not_allowed(
                node,
                action,
                &[Action::Click],
            )),
        }
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        match event {
            HostEvent::Signal { name, payload } if name == "stream.delta" => {
                if let Some(text) = payload.get("text").and_then(Value::as_str) {
                    self.message.push_str(text);
                }
                let chars = self.message.chars().count();
                Ok(TransitionOutcome::ok(json!({ "chars": chars }))
                    .with_delta(json!({ "chars": chars })))
            }
            HostEvent::Signal { name, .. } if name == "stream.done" => {
                self.status = "done".to_string();
                Ok(TransitionOutcome::ok(json!({ "status": self.status })))
            }
            HostEvent::Signal { name, payload } if name == "stream.error" => {
                let message = payload
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                self.status = format!("error: {message}");
                Ok(TransitionOutcome::ok(json!({ "status": self.status })))
            }
            // Unknown signals and host events are ignored without touching state.
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

/// Background producer simulating an SSE reader: it owns no `Session` state and only
/// sends plain `SignalEvent` values over a channel.
fn spawn_producer(tx: mpsc::Sender<SignalEvent>, stop: Arc<AtomicBool>) {
    thread::spawn(move || {
        const CHUNKS: [&str; 18] = [
            "Streaming ",
            "assistant ",
            "tokens ",
            "over ",
            "a ",
            "std::sync::mpsc ",
            "channel ",
            "from ",
            "a ",
            "background ",
            "thread; ",
            "the ",
            "foreground ",
            "batches ",
            "them ",
            "every ",
            "16 ms",
            ".\n",
        ];
        for chunk in CHUNKS {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let event = SignalEvent::new("stream.delta", json!({ "text": chunk }));
            if tx.send(event).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = tx.send(SignalEvent::new(
            "stream.done",
            json!({ "chunks": CHUNKS.len() }),
        ));
    });
}

fn main() {
    let application = gpui_platform::application();
    application.run(|cx| {
        let session = Rc::new(RefCell::new(Session::launch(11, StreamApp::init)));
        let (tx, rx) = mpsc::channel::<SignalEvent>();
        let rx = Rc::new(RefCell::new(rx));
        let stop = Arc::new(AtomicBool::new(false));
        spawn_producer(tx, Arc::clone(&stop));
        let action_queue: Rc<RefCell<VecDeque<ActionEvent>>> =
            Rc::new(RefCell::new(VecDeque::new()));
        let options = {
            let action_queue = Rc::clone(&action_queue);
            let stop = Arc::clone(&stop);
            RenderOptions::default()
                .title("Trel Async Host")
                .size(620.0, 440.0)
                .on_action(move |event: ActionEvent| {
                    stop.store(true, Ordering::Relaxed);
                    action_queue.borrow_mut().push_back(event);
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
                cx.spawn_in(window, async move |this, cx| {
                    const FRAME: Duration = Duration::from_millis(16);
                    let mut batch: Vec<SignalEvent> = Vec::with_capacity(MAX_BATCH);
                    loop {
                        cx.background_executor().timer(FRAME).await;

                        // Drain the background channel without blocking the UI thread.
                        {
                            let receiver = rx.borrow();
                            while batch.len() < MAX_BATCH {
                                match receiver.try_recv() {
                                    Ok(event) => batch.push(event),
                                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                                }
                            }
                        }

                        let mut dirty = false;
                        let actions: Vec<ActionEvent> =
                            action_queue.borrow_mut().drain(..).collect();
                        for action in actions {
                            if let Err(error) =
                                session
                                    .borrow_mut()
                                    .act(&action.node_id, action.action, None)
                            {
                                eprintln!("action failed: {error}");
                            }
                            dirty = true;
                        }

                        if !batch.is_empty() {
                            let events = std::mem::take(&mut batch);
                            match session.borrow_mut().signal_batch(events) {
                                Ok(_report) => dirty = true,
                                Err(error) => {
                                    // `signal_batch` already rolled the whole batch back
                                    // (app state, RNG, timers, log and revision unchanged);
                                    // republish the unchanged tree and surface the error.
                                    eprintln!("signal batch rejected and rolled back: {error}");
                                    dirty = true;
                                }
                            }
                        }

                        let next_tree = dirty.then(|| session.borrow().tree().clone());
                        let published = this.update(cx, |view, cx| {
                            if let Some(tree) = next_tree {
                                view.set_tree(tree, cx);
                            }
                        });
                        if published.is_err() {
                            // The window/view was dropped: stop the foreground loop.
                            break;
                        }
                    }
                })
                .detach();
            });
        })
        .detach();
        cx.activate(true);
    });
}
