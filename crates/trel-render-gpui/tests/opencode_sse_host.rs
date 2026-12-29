//! Tests for the real tokio + OpenCode-style SSE async host recipe:
//!
//! - pure incremental SSE parser tests (arbitrary chunk boundaries, split
//!   UTF-8, CRLF/LF, comments, multi-line data, `retry:`, `[DONE]`, size caps);
//! - pure OpenCode event mapping and stateful cumulative-text deduplication;
//! - reconnect backoff behavior;
//! - a local `tokio::net::TcpListener` mock HTTP chunked SSE server feeding a
//!   real `Session<StreamApp>` on the test/GPUI thread through a bounded tokio
//!   channel, preserving a focused text input draft + IME composition across
//!   streamed `TrelView::set_tree` updates, batching <=64 events, and rollback;
//! - a close-delimited close + reconnect/resume test honoring `retry:` hints.

#[path = "../examples/support/opencode_sse.rs"]
mod opencode_sse;
mod support;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::EntityInputHandler;
use opencode_sse::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use support::Driver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;
use trel_render_gpui::{ActionEvent, RenderOptions, TextChangeEvent};
use trel_runtime::*;

const MAX_BATCH: usize = 64;

// ---------------------------------------------------------------------------
// Pure parser / mapping / backoff tests
// ---------------------------------------------------------------------------

fn feed_all(parser: &mut SseParser, chunks: &[&[u8]]) -> Vec<SseItem> {
    let mut items = Vec::new();
    for chunk in chunks {
        items.extend(parser.feed(chunk));
    }
    items
}

#[test]
fn sse_parser_handles_split_utf8_crlf_lf_comments_multiline_data_retry_and_done() {
    let utf8_data = r#"{"type":"message.part.updated","properties":{"part":{"id":"p1","type":"text","text":"héllo 世界 🚀"}}}"#;
    let stream = format!(
        ": keepalive\r\nretry: 1500\r\nid: 42\r\nevent: message.part.updated\r\ndata: {utf8_data}\r\n\r\nevent: custom\ndata: line1\ndata: line2\n\ndata: [DONE]\n\n"
    );
    let bytes = stream.as_bytes();
    let expected = Vec::<SseItem>::from([
        SseItem::Retry(1500),
        SseItem::Event(SseEvent {
            event: Some("message.part.updated".to_string()),
            data: utf8_data.to_string(),
            id: Some("42".to_string()),
        }),
        SseItem::Event(SseEvent {
            event: Some("custom".to_string()),
            data: "line1\nline2".to_string(),
            id: None,
        }),
        SseItem::Done,
    ]);

    // Single chunk.
    let mut parser = SseParser::new();
    assert_eq!(parser.feed(bytes), expected);
    assert_eq!(parser.retry_hint_ms(), Some(1500));

    // One byte at a time: line endings, JSON and multi-byte UTF-8 codepoints
    // all straddle chunk boundaries.
    let mut parser = SseParser::new();
    let one_byte_chunks: Vec<&[u8]> = bytes.chunks(1).collect();
    assert_eq!(feed_all(&mut parser, &one_byte_chunks), expected);
    assert_eq!(parser.retry_hint_ms(), Some(1500));

    // Irregular small chunks.
    let mut parser = SseParser::new();
    let chunked: Vec<&[u8]> = bytes.chunks(7).collect();
    assert_eq!(feed_all(&mut parser, &chunked), expected);
}

#[test]
fn sse_parser_ignores_comments_and_invalid_retry_and_bounds_size() {
    let mut parser = SseParser::new();
    let items = parser.feed(b": comment only\nretry: nope\nretry: 25\ndata\n\n");
    assert_eq!(
        items,
        vec![
            SseItem::Retry(25),
            SseItem::Event(SseEvent {
                event: None,
                data: String::new(),
                id: None,
            })
        ]
    );
    assert_eq!(parser.retry_hint_ms(), Some(25));

    // An oversized line is discarded, and the parser recovers at the next
    // event boundary.
    let mut parser = SseParser::new();
    let mut oversized = vec![b'x'; MAX_SSE_LINE_BYTES + 8];
    oversized.extend_from_slice(b"\ndata: dropped\n\nevent: ok\ndata: recovered\n\n");
    let items = parser.feed(&oversized);
    assert_eq!(
        items,
        vec![SseItem::Event(SseEvent {
            event: Some("ok".to_string()),
            data: "recovered".to_string(),
            id: None,
        })]
    );

    // Oversized accumulated event data is dropped and the next event parses.
    let mut parser = SseParser::new();
    let line = format!("data: {}\n", "y".repeat(4096));
    for _ in 0..(MAX_SSE_EVENT_BYTES / 4096 + 2) {
        assert!(parser.feed(line.as_bytes()).is_empty());
    }
    assert!(parser.feed(b"\n").is_empty());
    let items = parser.feed(b"data: after\n\n");
    assert_eq!(
        items,
        vec![SseItem::Event(SseEvent {
            event: None,
            data: "after".to_string(),
            id: None,
        })]
    );
}

#[test]
fn stateless_mapping_handles_deltas_completion_errors_malformed_and_done_sentinel() {
    let delta = opencode_event_to_signals(
        None,
        r#"{"type":"message.part.delta","properties":{"sessionID":"s1","messageID":"m1","partID":"p1","field":"text","delta":"Hi"}}"#,
    );
    assert_eq!(delta.len(), 1);
    assert_eq!(delta[0].name, "stream.delta");
    assert_eq!(delta[0].payload["text"], json!("Hi"));
    assert_eq!(delta[0].payload["part_id"], json!("p1"));
    assert_eq!(delta[0].payload["message_id"], json!("m1"));
    assert_eq!(delta[0].payload["session_id"], json!("s1"));

    // Non-text fields and malformed payloads are ignored.
    assert!(opencode_event_to_signals(
        None,
        r#"{"type":"message.part.delta","properties":{"partID":"p1","field":"reasoning","delta":"x"}}"#
    )
    .is_empty());
    assert!(opencode_event_to_signals(None, "{not json").is_empty());
    assert!(opencode_event_to_signals(None, "[]").is_empty());
    assert!(opencode_event_to_signals(
        None,
        r#"{"type":"message.part.delta","properties":{"delta":42}}"#
    )
    .is_empty());
    assert!(opencode_event_to_signals(
        None,
        r#"{"type":"message.part.updated","properties":{"part":{"id":"p1","type":"tool","text":"x"}}}"#
    )
    .is_empty());
    assert!(
        opencode_event_to_signals(None, r#"{"type":"server.heartbeat","properties":{}}"#)
            .is_empty()
    );

    // Cumulative part updates are snapshots for the stateless mapper.
    let snapshot = opencode_event_to_signals(
        Some("message.part.updated"),
        r#"{"type":"message.part.updated","properties":{"part":{"id":"p1","type":"text","text":"Hello"}}}"#,
    );
    assert_eq!(snapshot.len(), 1);
    assert_eq!(snapshot[0].name, "stream.snapshot");
    assert_eq!(snapshot[0].payload["text"], json!("Hello"));
    assert_eq!(snapshot[0].payload["part_id"], json!("p1"));

    // SSE event name is a fallback when the JSON lacks `type`.
    let done_by_event = opencode_event_to_signals(Some("session.idle"), r#"{"properties":{}}"#);
    assert_eq!(done_by_event.len(), 1);
    assert_eq!(done_by_event[0].name, "stream.done");
    assert_eq!(done_by_event[0].payload["reason"], json!("session.idle"));

    let done_by_type =
        opencode_event_to_signals(None, r#"{"type":"message.completed","properties":{}}"#);
    assert_eq!(done_by_type.len(), 1);
    assert_eq!(done_by_type[0].name, "stream.done");
    assert_eq!(
        done_by_type[0].payload["reason"],
        json!("message.completed")
    );

    let done_sentinel = opencode_event_to_signals(None, "[DONE]");
    assert_eq!(done_sentinel.len(), 1);
    assert_eq!(done_sentinel[0].name, "stream.done");
    assert_eq!(done_sentinel[0].payload["reason"], json!("[DONE]"));

    let error = opencode_event_to_signals(
        None,
        r#"{"type":"session.error","properties":{"error":{"name":"ProviderAuthError","data":{"message":"bad api key"}}}}"#,
    );
    assert_eq!(error.len(), 1);
    assert_eq!(error[0].name, "stream.error");
    assert_eq!(error[0].payload["message"], json!("bad api key"));

    let error_by_name = opencode_event_to_signals(
        None,
        r#"{"type":"session.error","properties":{"error":{"name":"MessageAbortedError"}}}"#,
    );
    assert_eq!(
        error_by_name[0].payload["message"],
        json!("MessageAbortedError")
    );

    let error_fallback =
        opencode_event_to_signals(None, r#"{"type":"session.error","properties":{}}"#);
    assert_eq!(error_fallback[0].payload["message"], json!("session error"));
}

fn updated_event(part_id: &str, text: &str) -> String {
    json!({
        "type": "message.part.updated",
        "properties": {
            "part": { "id": part_id, "type": "text", "text": text }
        }
    })
    .to_string()
}

fn delta_event(part_id: &str, delta: &str) -> String {
    json!({
        "type": "message.part.delta",
        "properties": { "partID": part_id, "field": "text", "delta": delta }
    })
    .to_string()
}

fn signal_pairs(signals: &[SignalEvent]) -> Vec<(String, String)> {
    signals
        .iter()
        .map(|signal| {
            (
                signal.name.clone(),
                signal.payload["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

#[test]
fn cumulative_part_updates_emit_only_new_suffixes_and_delta_events_do_not_double_append() {
    let mut decoder = OpenCodeDecoder::new();

    // Cumulative updated text: only newly appended suffixes are emitted.
    assert_eq!(
        signal_pairs(&decoder.map(None, &updated_event("p1", "Hel"))),
        vec![("stream.delta".to_string(), "Hel".to_string())]
    );
    assert_eq!(
        signal_pairs(&decoder.map(None, &updated_event("p1", "Hello"))),
        vec![("stream.delta".to_string(), "lo".to_string())]
    );
    // Repeating the same cumulative text is a no-op.
    assert!(decoder.map(None, &updated_event("p1", "Hello")).is_empty());

    // Incremental delta events append directly.
    assert_eq!(
        signal_pairs(&decoder.map(None, &delta_event("p1", " world"))),
        vec![("stream.delta".to_string(), " world".to_string())]
    );
    // The next cumulative snapshot matches what we already emitted: no-op.
    assert!(decoder
        .map(None, &updated_event("p1", "Hello world"))
        .is_empty());
    // A later cumulative snapshot emits only the new tail.
    assert_eq!(
        signal_pairs(&decoder.map(None, &updated_event("p1", "Hello world!"))),
        vec![("stream.delta".to_string(), "!".to_string())]
    );

    // A stale delta that merely repeats the suffix just delivered by a
    // cumulative snapshot is dropped once; a genuinely repeated delta after
    // that is still delivered.
    let with_delta = json!({
        "type": "message.part.updated",
        "properties": {
            "part": { "id": "p1", "type": "text", "text": "Hello world!?" },
            "delta": "?"
        }
    })
    .to_string();
    assert_eq!(
        signal_pairs(&decoder.map(None, &with_delta)),
        vec![("stream.delta".to_string(), "?".to_string())]
    );
    assert!(decoder.map(None, &delta_event("p1", "?")).is_empty());
    assert_eq!(
        signal_pairs(&decoder.map(None, &delta_event("p1", "?"))),
        vec![("stream.delta".to_string(), "?".to_string())]
    );

    // Out-of-order delta before the cumulative snapshot that includes it.
    let mut decoder = OpenCodeDecoder::new();
    assert_eq!(
        signal_pairs(&decoder.map(None, &delta_event("p2", "abc"))),
        vec![("stream.delta".to_string(), "abc".to_string())]
    );
    assert!(decoder.map(None, &updated_event("p2", "abc")).is_empty());

    // Older/out-of-order cumulative snapshots that are a prefix of what was
    // already emitted are ignored instead of rolling back the stream.
    assert!(decoder.map(None, &updated_event("p2", "ab")).is_empty());

    // A non-prefix rewrite maps to stream.replace with the full new text.
    let replaced = decoder.map(None, &updated_event("p2", "NEW"));
    assert_eq!(replaced.len(), 1);
    assert_eq!(replaced[0].name, "stream.replace");
    assert_eq!(replaced[0].payload["text"], json!("NEW"));

    // Completion, errors, [DONE], and unknown events.
    let done = decoder.map(None, r#"{"type":"session.idle","properties":{}}"#);
    assert_eq!(done[0].name, "stream.done");
    let error = decoder.map(
        None,
        r#"{"type":"session.error","properties":{"message":"boom"}}"#,
    );
    assert_eq!(error[0].name, "stream.error");
    assert_eq!(error[0].payload["message"], json!("boom"));
    let sentinel = decoder.map(None, "[DONE]");
    assert_eq!(sentinel[0].name, "stream.done");
    assert!(decoder.map(None, "not json").is_empty());
    // Completion cleared per-part state, so a new stream starts from scratch.
    assert_eq!(
        signal_pairs(&decoder.map(None, &updated_event("p1", "fresh"))),
        vec![("stream.delta".to_string(), "fresh".to_string())]
    );
}

#[test]
fn reconnect_backoff_is_bounded_honors_retry_hints_and_resets_after_progress() {
    let ms = Duration::from_millis;
    let mut backoff = ReconnectBackoff::new(ms(100), ms(350));
    assert_eq!(backoff.next_delay(), ms(100));
    assert_eq!(backoff.next_delay(), ms(200));
    assert_eq!(backoff.next_delay(), ms(350));
    assert_eq!(backoff.next_delay(), ms(350));

    backoff.on_progress();
    assert_eq!(backoff.next_delay(), ms(100));

    // A retry hint becomes the new base delay and still doubles.
    backoff.set_retry_hint_ms(150);
    assert_eq!(backoff.next_delay(), ms(150));
    assert_eq!(backoff.next_delay(), ms(300));
    assert_eq!(backoff.next_delay(), ms(350));

    // Hints are clamped to at least 10ms and at most the configured max.
    backoff.set_retry_hint_ms(1);
    assert_eq!(backoff.next_delay(), ms(10));
    backoff.set_retry_hint_ms(100_000);
    assert_eq!(backoff.next_delay(), ms(350));

    backoff.set_retry_hint_ms(25);
    backoff.reset();
    assert_eq!(backoff.next_delay(), ms(100));

    // URL validation: plain http only, defaults and ports parsed.
    let url = parse_http_url("http://127.0.0.1:4096/event?x=1").expect("url");
    assert_eq!(url.host, "127.0.0.1");
    assert_eq!(url.port, 4096);
    assert_eq!(url.path, "/event?x=1");
    assert_eq!(url.host_header, "127.0.0.1:4096");
    let default_port = parse_http_url("http://localhost").expect("url");
    assert_eq!(default_port.port, 80);
    assert_eq!(default_port.path, "/");
    assert!(parse_http_url("https://localhost/event").is_err());
    assert!(parse_http_url("http://user:pass@localhost/event").is_err());
    assert!(parse_http_url("not a url").is_err());
}

// ---------------------------------------------------------------------------
// Streaming test App
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StreamApp {
    message: String,
    status: String,
    input: String,
}

impl StreamApp {
    fn new() -> Self {
        Self {
            message: String::new(),
            status: "streaming".to_string(),
            input: String::new(),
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
                    .child(Node::new("stream/message", Role::Text, body.clone()).value(body))
                    .child(
                        Node::new("stream/stats", Role::Text, format!("{chars} characters"))
                            .value(chars.to_string()),
                    )
                    .child(
                        Node::new("stream/input", Role::TextInput, "Draft")
                            .value(self.input.clone())
                            .action(Action::SetText),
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
        json!({ "message": self.message, "status": self.status, "input": self.input })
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
        arg: Option<&str>,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        match (node, action) {
            ("stream/input", Action::SetText) => {
                self.input = arg.unwrap_or_default().to_string();
                Ok(TransitionOutcome::ok(json!({ "input": self.input })).undoable(true))
            }
            ("stream/stop", Action::Click) => {
                self.status = "stopped".to_string();
                Ok(TransitionOutcome::ok(json!({ "status": self.status })))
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
        event: HostEvent,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        match event {
            HostEvent::Signal { name, payload } if name == "stream.delta" => {
                let text = payload.get("text").and_then(Value::as_str).unwrap_or("");
                if text.contains("<<reject>>") {
                    return Err(UserError::invalid_input("test rejected stream token"));
                }
                self.message.push_str(text);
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
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

struct Host {
    session: Rc<RefCell<Session<StreamApp>>>,
    actions: Rc<RefCell<Vec<ActionEvent>>>,
    text_changes: Rc<RefCell<Vec<TextChangeEvent>>>,
}

impl Host {
    fn new() -> Self {
        Self {
            session: Rc::new(RefCell::new(Session::launch(7, StreamApp::init))),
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

    fn publish(&self, driver: &mut Driver) {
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

fn focused(driver: &mut Driver) -> Option<String> {
    driver.view.update(&mut driver.cx, |view, _| {
        view.focused_node_id().map(str::to_string)
    })
}

fn marked_range(driver: &mut Driver) -> Option<std::ops::Range<usize>> {
    let view = driver.view.clone();
    driver
        .cx
        .update(|window, cx| view.update(cx, |view, cx| view.marked_text_range(window, cx)))
}

// ---------------------------------------------------------------------------
// Mock HTTP/1.1 SSE server helpers
// ---------------------------------------------------------------------------

async fn read_request_head(socket: &mut TcpStream) -> String {
    let mut request = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        let count = socket.read(&mut buf).await.expect("read request");
        if count == 0 {
            panic!("connection closed before HTTP request headers completed");
        }
        request.extend_from_slice(&buf[..count]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        assert!(request.len() < 64 * 1024, "HTTP request too large");
    }
    String::from_utf8_lossy(&request).into_owned()
}

fn split_response_chunks(bytes: &[u8]) -> Vec<Vec<u8>> {
    const SIZES: [usize; 10] = [1, 2, 3, 5, 8, 13, 29, 61, 173, 509];
    let mut chunks = Vec::new();
    let mut position = 0usize;
    let mut index = 0usize;
    while position < bytes.len() {
        let size = SIZES[index % SIZES.len()];
        let end = (position + size).min(bytes.len());
        chunks.push(bytes[position..end].to_vec());
        position = end;
        index += 1;
    }
    chunks
}

async fn serve_chunked(mut socket: TcpStream, chunks: Vec<Vec<u8>>) {
    let request = read_request_head(&mut socket).await;
    let lower = request.to_ascii_lowercase();
    assert!(
        lower.starts_with("get /event http/1.1\r\n"),
        "unexpected request line: {request}"
    );
    assert!(
        lower.contains("accept: text/event-stream"),
        "missing SSE Accept header: {request}"
    );
    socket
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nCache-Control: no-cache\r\n\r\n",
        )
        .await
        .expect("write response headers");
    socket.flush().await.expect("flush headers");
    for chunk in chunks {
        let header = format!("{:x}\r\n", chunk.len());
        socket
            .write_all(header.as_bytes())
            .await
            .expect("write chunk size");
        socket.write_all(&chunk).await.expect("write chunk data");
        socket.write_all(b"\r\n").await.expect("write chunk crlf");
        socket.flush().await.expect("flush chunk");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    // The client may stop as soon as it sees `[DONE]` in the last chunk.
    let _ = socket.write_all(b"0\r\n\r\n").await;
    let _ = socket.flush().await;
}

// ---------------------------------------------------------------------------
// End-to-end: tokio chunked server -> Session -> GPUI TrelView
// ---------------------------------------------------------------------------

#[test]
fn chunked_sse_updates_session_batches_and_preserves_focused_draft_and_ime() {
    // Build ~71 signals: 1 initial cumulative update + 39 cumulative suffix
    // updates + 30 incremental deltas + 1 [DONE]. That exceeds one 64-event
    // foreground batch and stays below the 256-event channel capacity.
    let mut expected = String::from("START ");
    let mut cumulative = String::from("START ");
    let mut raw = String::from(": heartbeat\nretry: 25\n\n");
    raw.push_str(&format!(
        "event: message.part.updated\ndata: {}\n\n",
        json!({
            "type": "message.part.updated",
            "properties": { "part": { "id": "part-1", "type": "text", "text": cumulative } }
        })
    ));
    for index in 0..39 {
        let token = if index == 7 {
            "世界🚀 ".to_string()
        } else {
            format!("c{index} ")
        };
        cumulative.push_str(&token);
        expected.push_str(&token);
        raw.push_str(&format!(
            "event: message.part.updated\ndata: {}\n\n",
            json!({
                "type": "message.part.updated",
                "properties": { "part": { "id": "part-1", "type": "text", "text": cumulative } }
            })
        ));
    }
    for index in 0..30 {
        let token = format!("d{index} ");
        expected.push_str(&token);
        raw.push_str(&format!(
            "event: message.part.delta\ndata: {}\n\n",
            json!({
                "type": "message.part.delta",
                "properties": { "partID": "part-1", "field": "text", "delta": token }
            })
        ));
    }
    raw.push_str("data: [DONE]\n\n");
    let chunks = split_response_chunks(raw.as_bytes());
    assert!(chunks.len() > 20, "expected many small HTTP chunks");

    let (tx, mut rx) = mpsc::channel::<SignalEvent>(SSE_CHANNEL_CAPACITY);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<String>();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let background = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        runtime.block_on(async move {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("local addr");
            let url = format!("http://{addr}/event");
            ready_tx.send(url.clone()).expect("send url");
            let server = tokio::spawn(async move {
                let (socket, _) = listener.accept().await.expect("accept");
                serve_chunked(socket, chunks).await;
            });
            let mut decoder = OpenCodeDecoder::new();
            let mut backoff = ReconnectBackoff::default();
            let outcome = tokio::time::timeout(
                Duration::from_secs(5),
                stream_sse_once(&url, &tx, &stop_bg, &mut decoder, &mut backoff),
            )
            .await
            .expect("client timed out")
            .expect("client stream");
            assert_eq!(outcome, StreamEnd::Done);
            server.await.expect("server task");
            // `tx` is dropped when this async block completes.
        });
        runtime.shutdown_timeout(Duration::from_millis(200));
        let _ = done_tx.send(());
    });

    let url = ready_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("server URL");
    assert!(url.starts_with("http://127.0.0.1:"));

    let host = Host::new();
    let initial = host.session.borrow().tree().clone();
    let mut driver = Driver::open(initial, &host.options());
    driver.cx.update(|window, _| window.activate_window());
    driver.draw_until_settled();

    // Focus the draft input and type + start IME composition; this stays a
    // local EditBuffer draft because the test host does not commit
    // on_text_change while streaming.
    driver.click_node("stream/input");
    assert_eq!(focused(&mut driver).as_deref(), Some("stream/input"));
    driver.keystrokes("draft");
    assert_eq!(driver.text_value("stream/input").as_deref(), Some("draft"));
    let view = driver.view.clone();
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(5..5), "ni", Some(0..2), window, cx);
        });
    });
    driver.draw();
    assert_eq!(
        driver.text_value("stream/input").as_deref(),
        Some("draftni")
    );
    assert_eq!(marked_range(&mut driver), Some(5..7));
    assert!(!host.text_changes.borrow().is_empty());
    assert_eq!(node_value(&mut driver, "stream/input").as_deref(), Some(""));

    // Wait until the background runtime has buffered all 71 signals, then
    // drain on this (GPUI/test) thread in <=64-event batches.
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("background SSE runtime timed out");
    background
        .join()
        .expect("background runtime thread panicked");

    let mut batch_sizes = Vec::new();
    let mut received = 0usize;
    let mut message_started = false;
    loop {
        let mut batch = Vec::with_capacity(MAX_BATCH);
        while batch.len() < MAX_BATCH {
            match rx.try_recv() {
                Ok(event) => batch.push(event),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        if batch.is_empty() {
            break;
        }
        assert!(batch.len() <= MAX_BATCH);
        batch_sizes.push(batch.len());
        received += batch.len();
        host.session
            .borrow_mut()
            .signal_batch(batch)
            .expect("stream batch applies");
        host.publish(&mut driver);
        if !host.session.borrow().state()["message"]
            .as_str()
            .unwrap_or("")
            .is_empty()
        {
            message_started = true;
        }
    }
    assert!(message_started);
    assert_eq!(received, 71);
    assert_eq!(batch_sizes, vec![64, 7]);

    // Streamed text was appended exactly once (cumulative updates converted to
    // suffixes, delta events appended) and published to the view.
    assert_eq!(host.session.borrow().state()["message"], json!(expected));
    assert_eq!(host.session.borrow().state()["status"], json!("done"));
    assert_eq!(
        node_value(&mut driver, "stream/message").as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(
        node_value(&mut driver, "stream/status").as_deref(),
        Some("done")
    );
    assert!(driver.is_node_visible("stream/message"));

    // The focused draft and IME mark survive every streamed set_tree update;
    // the session-side input value was never modified by the stream.
    assert_eq!(focused(&mut driver).as_deref(), Some("stream/input"));
    assert_eq!(
        driver.text_value("stream/input").as_deref(),
        Some("draftni")
    );
    assert_eq!(marked_range(&mut driver), Some(5..7));
    assert_eq!(node_value(&mut driver, "stream/input").as_deref(), Some(""));

    // A rejected batch rolls back atomically in the runtime; the host
    // republishes the unchanged tree and the draft still survives.
    let before_tree = host.session.borrow().tree().clone();
    let before_rev = host.session.borrow().rev();
    let rejected = host.session.borrow_mut().signal_batch(vec![
        SignalEvent::new("stream.delta", json!({ "text": "ok" })),
        SignalEvent::new("stream.delta", json!({ "text": "<<reject>>" })),
    ]);
    assert!(
        rejected.is_err(),
        "second event must reject the whole batch"
    );
    assert_eq!(host.session.borrow().tree(), &before_tree);
    assert_eq!(host.session.borrow().rev(), before_rev);
    host.publish(&mut driver);
    assert_eq!(
        node_value(&mut driver, "stream/message").as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(focused(&mut driver).as_deref(), Some("stream/input"));
    assert_eq!(
        driver.text_value("stream/input").as_deref(),
        Some("draftni")
    );
    assert_eq!(marked_range(&mut driver), Some(5..7));

    // Action callback -> queue -> Session::act -> set_tree for the Stop button.
    driver.click_node("stream/stop");
    let actions: Vec<ActionEvent> = host.actions.borrow_mut().drain(..).collect();
    assert_eq!(actions.len(), 1);
    for action in actions {
        host.session
            .borrow_mut()
            .act(&action.node_id, action.action, action.arg.as_deref())
            .expect("stop action applies");
    }
    host.publish(&mut driver);
    assert_eq!(
        node_value(&mut driver, "stream/status").as_deref(),
        Some("stopped")
    );

    stop.store(true, Ordering::Relaxed);
    drop(rx);
}

// ---------------------------------------------------------------------------
// Close-delimited SSE + reconnect honoring `retry:`
// ---------------------------------------------------------------------------

#[test]
fn close_delimited_stream_reconnects_honors_retry_and_resumes_without_duplicates() {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<String>();
    let connections = Arc::new(AtomicUsize::new(0));
    let connections_server = Arc::clone(&connections);
    let server_thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("server runtime");
        runtime.block_on(async move {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("local addr");
            ready_tx
                .send(format!("http://{addr}/event"))
                .expect("send url");

            // Connection 1: close-delimited response with a retry hint and a
            // partial delta, then EOF without a completion event.
            let (mut first, _) = listener.accept().await.expect("accept 1");
            connections_server.fetch_add(1, Ordering::SeqCst);
            let request = read_request_head(&mut first).await;
            assert!(request.to_ascii_lowercase().contains("accept: text/event-stream"));
            first
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
                )
                .await
                .expect("headers 1");
            first
                .write_all(
                    b"retry: 10\n\nevent: message.part.delta\ndata: {\"type\":\"message.part.delta\",\"properties\":{\"partID\":\"p1\",\"field\":\"text\",\"delta\":\"Hello \"}}\n\n",
                )
                .await
                .expect("event 1");
            first.flush().await.expect("flush 1");
            drop(first);

            // Connection 2: cumulative updated text includes the already
            // streamed prefix; the decoder must only emit the new "world"
            // suffix, then completion.
            let (mut second, _) = listener.accept().await.expect("accept 2");
            connections_server.fetch_add(1, Ordering::SeqCst);
            let request = read_request_head(&mut second).await;
            assert!(request.to_ascii_lowercase().contains("accept: text/event-stream"));
            second
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
                )
                .await
                .expect("headers 2");
            second
                .write_all(
                    b"event: message.part.updated\ndata: {\"type\":\"message.part.updated\",\"properties\":{\"part\":{\"id\":\"p1\",\"type\":\"text\",\"text\":\"Hello world\"}}}\n\n",
                )
                .await
                .expect("event 2a");
            second
                .write_all(
                    b"event: session.idle\ndata: {\"type\":\"session.idle\",\"properties\":{}}\n\n",
                )
                .await
                .expect("event 2b");
            second.flush().await.expect("flush 2");
            // Give the client a moment to consume the completion before EOF.
            tokio::time::sleep(Duration::from_millis(100)).await;
            drop(second);
        });
        runtime.shutdown_timeout(Duration::from_millis(200));
    });

    let url = ready_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("server URL");
    let (tx, mut rx) = mpsc::channel::<SignalEvent>(SSE_CHANNEL_CAPACITY);
    let stop = Arc::new(AtomicBool::new(false));
    let host = spawn_sse_host(url, tx, Arc::clone(&stop));

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut delivered = String::new();
    let mut done = false;
    let mut errors = Vec::new();
    while !done {
        match rx.try_recv() {
            Ok(event) => match event.name.as_str() {
                "stream.delta" => {
                    delivered.push_str(event.payload["text"].as_str().unwrap_or("<missing text>"));
                }
                "stream.replace" | "stream.snapshot" => {
                    delivered = event.payload["text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                }
                "stream.done" => done = true,
                "stream.error" => errors.push(event.payload["message"].clone()),
                _ => {}
            },
            Err(TryRecvError::Empty) => {
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for reconnected SSE completion; delivered={delivered:?}"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(TryRecvError::Disconnected) => {
                panic!("SSE host channel closed before completion; delivered={delivered:?}")
            }
        }
    }
    assert!(errors.is_empty(), "unexpected stream errors: {errors:?}");
    assert_eq!(delivered, "Hello world");
    assert_eq!(connections.load(Ordering::SeqCst), 2);

    stop.store(true, Ordering::Relaxed);
    drop(rx);
    host.join().expect("SSE host thread panicked");
    server_thread.join().expect("server thread panicked");
}
