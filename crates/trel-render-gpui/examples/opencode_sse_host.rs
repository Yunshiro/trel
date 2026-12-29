//! Real async host example: a tokio runtime in a background thread owns an
//! HTTP/1.1 SSE client for an OpenCode-style `/event` stream, maps events to
//! plain `SignalEvent`s and sends them over a bounded `tokio::sync::mpsc`
//! channel. The GPUI main thread keeps `Session`/`App` in `Rc<RefCell<_>>`,
//! drains up to 64 events on a ~16ms tick, commits them through
//! `Session::signal_batch`, republishes `session.tree()` after success or
//! rollback, and calls `TrelView::set_tree` on the same thread.
//!
//! The shared SSE/HTTP/mapping helper lives in
//! `examples/support/opencode_sse.rs` and is also exercised by
//! `tests/opencode_sse_host.rs` against a local mock server.
//!
//! Run with (defaults to `http://127.0.0.1:4096/event`):
//! `cargo run -p trel-render-gpui --example opencode_sse_host`
//! or point it at another plain-HTTP endpoint:
//! `TREL_SSE_URL=http://127.0.0.1:8080/event cargo run -p trel-render-gpui --example opencode_sse_host`

#[path = "support/opencode_sse.rs"]
mod opencode_sse;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use opencode_sse::{spawn_sse_host, DEFAULT_SSE_URL, SSE_CHANNEL_CAPACITY};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;
use trel_render_gpui::{open_window, ActionEvent, RenderOptions};
use trel_runtime::*;

/// Upper bound on events drained into one `Session::signal_batch` call. The
/// runtime limit is `MAX_SIGNAL_BATCH` (256); keeping a smaller batch bounds
/// per-frame work.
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
            Node::new("app", Role::Window, "OpenCode SSE Host").child(
                Node::new("stream", Role::Screen, "OpenCode SSE Host")
                    .child(Node::new(
                        "stream/title",
                        Role::Heading,
                        "Tokio OpenCode SSE host",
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
            "screen": "OpenCode SSE Host",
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
            HostEvent::Signal { name, payload }
                if name == "stream.snapshot" || name == "stream.replace" =>
            {
                if let Some(text) = payload.get("text").and_then(Value::as_str) {
                    self.message = text.to_string();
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

fn main() {
    let url = std::env::var("TREL_SSE_URL").unwrap_or_else(|_| DEFAULT_SSE_URL.to_string());
    eprintln!("connecting to OpenCode SSE endpoint {url}");
    let application = gpui_platform::application();
    application.run(|cx| {
        let session = Rc::new(RefCell::new(Session::launch(11, StreamApp::init)));
        let (tx, rx) = mpsc::channel::<SignalEvent>(SSE_CHANNEL_CAPACITY);
        let rx = Rc::new(RefCell::new(rx));
        let stop = Arc::new(AtomicBool::new(false));
        // The tokio multi-thread runtime lives on a background std thread so
        // GPUI keeps ownership of the main thread. The thread exits when the
        // stop flag is set or the receiver is dropped.
        let _host_thread = spawn_sse_host(url, tx, Arc::clone(&stop));
        let action_queue: Rc<RefCell<VecDeque<ActionEvent>>> =
            Rc::new(RefCell::new(VecDeque::new()));
        let options = {
            let action_queue = Rc::clone(&action_queue);
            let stop = Arc::clone(&stop);
            RenderOptions::default()
                .title("Trel OpenCode SSE Host")
                .size(620.0, 440.0)
                .on_action(move |event: ActionEvent| {
                    if event.node_id == "stream/stop" {
                        stop.store(true, Ordering::Relaxed);
                    }
                    action_queue.borrow_mut().push_back(event);
                })
        };
        let tree = session.borrow().tree().clone();
        let task = open_window(cx, tree, options);
        let stop_for_task = Arc::clone(&stop);
        cx.spawn(async move |cx| {
            let handle = match task.await {
                Ok(handle) => handle,
                Err(error) => {
                    stop_for_task.store(true, Ordering::Relaxed);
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

                        // Drain the bounded tokio channel without blocking the UI thread.
                        batch.clear();
                        {
                            let mut receiver = rx.borrow_mut();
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
                            if let Err(error) = session.borrow_mut().act(
                                &action.node_id,
                                action.action,
                                action.arg.as_deref(),
                            ) {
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
                            // The window/view was dropped: stop the network task and
                            // leave the foreground loop.
                            stop_for_task.store(true, Ordering::Relaxed);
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
