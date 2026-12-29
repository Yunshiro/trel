//! Shared OpenCode-style SSE client helpers for the async host example and its
//! integration test.
//!
//! This module is deliberately independent of GPUI and of the foreground
//! `Session`: a background tokio runtime owns the TCP connection, parses SSE
//! bytes, maps OpenCode payloads to plain [`SignalEvent`] values and sends them
//! over a bounded `tokio::sync::mpsc` channel. The GPUI/foreground thread only
//! drains that channel and calls `Session::signal_batch`.
//!
//! ## SSE parser
//!
//! [`SseParser`] is incremental at the byte level, so UTF-8 sequences and line
//! endings may be split across arbitrary network chunks. It handles `\n`,
//! `\r\n` and `\r` line endings, `event:`, multi-line `data:` concatenated
//! with `\n`, `id:`, `retry:` (yielded as [`SseItem::Retry`] and remembered in
//! [`SseParser::retry_hint_ms`]), comment lines starting with `:`, blank-line
//! dispatch, and the `[DONE]` sentinel (yielded as [`SseItem::Done`]). Lines
//! longer than [`MAX_SSE_LINE_BYTES`] or events larger than
//! [`MAX_SSE_EVENT_BYTES`] are discarded until the next dispatch boundary so a
//! malformed/malicious stream cannot grow memory without bound.
//!
//! ## Expected OpenCode event shapes
//!
//! The mapper accepts OpenCode's `/event` SSE JSON payloads (the JSON `type`
//! field wins; the SSE `event:` name is used as a fallback):
//!
//! - `message.part.delta` — incremental text:
//!   `{"type":"message.part.delta","properties":{"sessionID":"...","messageID":"...","partID":"...","field":"text","delta":"Hello"}}`
//!   (`field`, when present, must be `"text"`; non-text field updates are
//!   ignored). Maps to `stream.delta` with `{ "text": "Hello", ... }`.
//! - `message.part.updated` — cumulative text (the common OpenCode shape):
//!   `{"type":"message.part.updated","properties":{"part":{"id":"p1","type":"text","text":"Hello"}}}`
//!   Some OpenCode versions also attach `properties.delta` alongside the
//!   updated cumulative `part.text`. For a text part, `part.text` is treated
//!   as the full cumulative text for that part id. [`OpenCodeDecoder`] tracks
//!   the last emitted text per part id and emits only the newly appended
//!   suffix, so receiving `"Hel"`, then `"Hello"`, then `"Hello!"` appends
//!   `"Hel"`, `"lo"`, `"!"` and never duplicates the prefix. Repeating the same
//!   cumulative text is a no-op; a non-prefix rewrite maps to
//!   `stream.replace` with the full new text, while an out-of-order older
//!   cumulative snapshot that is a prefix of what was already emitted is
//!   ignored. A `message.part.delta` that
//!   merely repeats the suffix just delivered by an updated snapshot is
//!   dropped once (best-effort suppression when both event kinds describe the
//!   same chunk). [`opencode_event_to_signals`] is the stateless variant: it
//!   maps a cumulative update to `stream.snapshot` because it has no previous
//!   text to diff against.
//! - `session.idle` / `message.completed` — stream completion, mapped to
//!   `stream.done` (`{ "reason": "session.idle" | "message.completed" }`).
//! - `session.error` — mapped to `stream.error` with
//!   `{ "message": "..." }` extracted from `properties.error.data.message`,
//!   `properties.error.message`, `properties.error.name`, or
//!   `properties.message` (bounded to [`MAX_ERROR_CHARS`] characters).
//! - `data: [DONE]` — mapped to `stream.done` with `{ "reason": "[DONE]" }`
//!   by both the stateless mapper and [`OpenCodeDecoder`].
//! - Unknown event types, malformed JSON and events with missing/wrong-typed
//!   fields produce no signals and never panic.
//!
//! Text deltas carry optional `part_id`, `message_id` and `session_id` fields
//! alongside `text` when the event provided them. Text payloads are bounded
//! indirectly by the SSE event size limit ([`MAX_SSE_EVENT_BYTES`]).
//!
//! ## HTTP and reconnect
//!
//! [`stream_sse_once`] performs a minimal HTTP/1.1 `GET` with
//! `Accept: text/event-stream` over `tokio::net::TcpStream` (no extra HTTP
//! crates). It supports `Transfer-Encoding: chunked`, `Content-Length`, and
//! connection-close delimited bodies, preserves bytes that arrive together
//! with the response headers, and rejects non-`text/event-stream` responses.
//! Only plain `http://` URLs are supported; TLS is out of scope for this
//! example. [`run_sse_client_loop`] reconnects with bounded exponential
//! backoff ([`ReconnectBackoff`], 500ms..=30s by default), honors SSE
//! `retry:` hints (clamped to 10ms..=max), resets backoff after progress, and
//! exits promptly when the shared stop flag is set or the channel closes.
//! [`spawn_sse_host`] runs that loop on a tokio multi-thread runtime owned by
//! a background `std` thread so GPUI keeps the main thread.
//!
//! ## Why this is testable
//!
//! The parser, event decoder and backoff are pure synchronous state machines;
//! the HTTP client can be exercised against a local `tokio::net::TcpListener`
//! without any external network. See `tests/opencode_sse_host.rs`.

#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Map, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::Sender;
use trel_runtime::SignalEvent;

/// Maximum raw bytes accepted for a single SSE line before the line (and its
/// current event) is discarded.
pub const MAX_SSE_LINE_BYTES: usize = 64 * 1024;
/// Maximum accumulated `data:` bytes accepted for a single SSE event.
pub const MAX_SSE_EVENT_BYTES: usize = 256 * 1024;
/// Maximum HTTP response header block size.
pub const MAX_HTTP_HEAD_BYTES: usize = 32 * 1024;
/// Maximum decoded size of one HTTP chunk.
pub const MAX_HTTP_CHUNK_BYTES: usize = 4 * 1024 * 1024;
/// Default capacity of the bounded background -> foreground signal channel.
pub const SSE_CHANNEL_CAPACITY: usize = 256;
/// Default OpenCode server SSE endpoint used by the example.
pub const DEFAULT_SSE_URL: &str = "http://127.0.0.1:4096/event";

const MAX_ERROR_CHARS: usize = 512;
const DEFAULT_PART_KEY: &str = "__default__";
const STOP_POLL: Duration = Duration::from_millis(100);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------------------
// Incremental SSE parser
// ---------------------------------------------------------------------------

/// One dispatched Server-Sent Event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SseEvent {
    /// Value of the `event:` field, if any.
    pub event: Option<String>,
    /// `data:` lines joined with `\n` (never `[DONE]`, which is yielded as
    /// [`SseItem::Done`] instead).
    pub data: String,
    /// Value of the `id:` field observed with this event, if any.
    pub id: Option<String>,
}

/// Outputs produced while feeding bytes into [`SseParser`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SseItem {
    Event(SseEvent),
    Retry(u64),
    Done,
}

/// Incremental, byte-oriented SSE parser with bounded line/event sizes.
#[derive(Clone, Debug, Default)]
pub struct SseParser {
    line: Vec<u8>,
    dropping_line: bool,
    overflow_event: bool,
    skip_lf: bool,
    event_type: Option<String>,
    data: String,
    has_data: bool,
    id: Option<String>,
    retry_hint_ms: Option<u64>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Latest valid `retry:` value observed on this connection.
    pub fn retry_hint_ms(&self) -> Option<u64> {
        self.retry_hint_ms
    }

    /// Resets parser state (for a new connection).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feeds arbitrary network bytes and returns any completed items.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<SseItem> {
        let mut out = Vec::new();
        for &byte in chunk {
            if self.skip_lf {
                self.skip_lf = false;
                if byte == b'\n' {
                    continue;
                }
            }
            match byte {
                b'\n' => self.finish_line(&mut out),
                b'\r' => {
                    self.finish_line(&mut out);
                    self.skip_lf = true;
                }
                _ => {
                    if self.dropping_line {
                        continue;
                    }
                    if self.line.len() >= MAX_SSE_LINE_BYTES {
                        self.line.clear();
                        self.dropping_line = true;
                        self.overflow_event = true;
                    } else {
                        self.line.push(byte);
                    }
                }
            }
        }
        out
    }

    fn finish_line(&mut self, out: &mut Vec<SseItem>) {
        if self.dropping_line {
            self.dropping_line = false;
            self.overflow_event = true;
            return;
        }
        let raw = std::mem::take(&mut self.line);
        let line = String::from_utf8_lossy(&raw).into_owned();
        self.process_line(&line, out);
    }

    fn process_line(&mut self, line: &str, out: &mut Vec<SseItem>) {
        if line.is_empty() {
            if self.overflow_event {
                self.overflow_event = false;
                self.clear_event();
                return;
            }
            let event_type = self.event_type.take();
            let id = self.id.take();
            if !self.has_data {
                return;
            }
            self.has_data = false;
            let data = std::mem::take(&mut self.data);
            if data.trim() == "[DONE]" {
                out.push(SseItem::Done);
            } else {
                out.push(SseItem::Event(SseEvent {
                    event: event_type,
                    data,
                    id,
                }));
            }
            return;
        }
        if line.starts_with(':') {
            return;
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => self.event_type = Some(value.to_string()),
            "data" => {
                if self.overflow_event {
                    return;
                }
                let separator = usize::from(self.has_data);
                if self
                    .data
                    .len()
                    .saturating_add(separator)
                    .saturating_add(value.len())
                    > MAX_SSE_EVENT_BYTES
                {
                    self.overflow_event = true;
                    self.data.clear();
                    self.has_data = false;
                    return;
                }
                if self.has_data {
                    self.data.push('\n');
                } else {
                    self.has_data = true;
                }
                self.data.push_str(value);
            }
            "id" => {
                if !value.contains('\0') {
                    self.id = Some(value.to_string());
                }
            }
            "retry" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
                if let Ok(ms) = value.parse::<u64>() {
                    self.retry_hint_ms = Some(ms);
                    out.push(SseItem::Retry(ms));
                }
            }
            _ => {}
        }
    }

    fn clear_event(&mut self) {
        self.event_type = None;
        self.data.clear();
        self.has_data = false;
        self.id = None;
    }
}

// ---------------------------------------------------------------------------
// OpenCode -> SignalEvent mapping
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct PartMeta {
    part_id: Option<String>,
    message_id: Option<String>,
    session_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum DecodedEvent {
    Delta {
        part_key: String,
        delta: String,
        meta: PartMeta,
    },
    Cumulative {
        part_key: String,
        text: String,
        delta: Option<String>,
        meta: PartMeta,
    },
    Done {
        reason: String,
    },
    Error {
        message: String,
    },
}

fn string_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn extract_error_message(properties: &Value) -> Option<String> {
    let truncate = |text: &str| -> String {
        let mut out = String::new();
        for (index, ch) in text.chars().enumerate() {
            if index >= MAX_ERROR_CHARS {
                out.push('…');
                break;
            }
            out.push(if ch.is_control() && ch != '\n' && ch != '\t' {
                ' '
            } else {
                ch
            });
        }
        out
    };
    if let Some(error) = properties.get("error") {
        if let Some(text) = error.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(truncate(text));
        }
        if let Some(text) = error
            .get("data")
            .and_then(|data| data.get("message"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(truncate(text));
        }
        if let Some(text) = error
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(truncate(text));
        }
        if let Some(name) = error
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(truncate(name));
        }
    }
    properties
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(truncate)
}

fn decode_event(event_name: Option<&str>, data: &str) -> Option<DecodedEvent> {
    if data.trim() == "[DONE]" {
        return Some(DecodedEvent::Done {
            reason: "[DONE]".to_string(),
        });
    }
    let value: Value = serde_json::from_str(data).ok()?;
    let object = value.as_object()?;
    let kind = object
        .get("type")
        .and_then(Value::as_str)
        .filter(|kind| !kind.is_empty())
        .or_else(|| event_name.filter(|name| !name.is_empty()))
        .or_else(|| object.get("event").and_then(Value::as_str))?;
    let properties = object.get("properties").unwrap_or(&Value::Null);
    match kind {
        "message.part.delta" => {
            if let Some(field) = string_field(properties, "field") {
                if field != "text" {
                    return None;
                }
            }
            let delta = string_field(properties, "delta")?;
            let meta = PartMeta {
                part_id: string_field(properties, "partID")
                    .or_else(|| string_field(properties, "partId"))
                    .map(str::to_string),
                message_id: string_field(properties, "messageID")
                    .or_else(|| string_field(properties, "messageId"))
                    .map(str::to_string),
                session_id: string_field(properties, "sessionID")
                    .or_else(|| string_field(properties, "sessionId"))
                    .map(str::to_string),
            };
            let part_key = meta
                .part_id
                .clone()
                .unwrap_or_else(|| DEFAULT_PART_KEY.to_string());
            Some(DecodedEvent::Delta {
                part_key,
                delta: delta.to_string(),
                meta,
            })
        }
        "message.part.updated" => {
            let part = properties.get("part")?;
            if let Some(part_type) = string_field(part, "type") {
                if part_type != "text" {
                    return None;
                }
            }
            let text = part.get("text").and_then(Value::as_str);
            let delta = string_field(properties, "delta").or_else(|| string_field(part, "delta"));
            if text.is_none() && delta.is_none() {
                return None;
            }
            let meta = PartMeta {
                part_id: string_field(part, "id").map(str::to_string),
                message_id: string_field(properties, "messageID")
                    .or_else(|| string_field(properties, "messageId"))
                    .or_else(|| string_field(part, "messageID"))
                    .map(str::to_string),
                session_id: string_field(properties, "sessionID")
                    .or_else(|| string_field(properties, "sessionId"))
                    .or_else(|| string_field(part, "sessionID"))
                    .map(str::to_string),
            };
            let part_key = meta
                .part_id
                .clone()
                .unwrap_or_else(|| DEFAULT_PART_KEY.to_string());
            if let Some(text) = text {
                Some(DecodedEvent::Cumulative {
                    part_key,
                    text: text.to_string(),
                    delta: delta.map(str::to_string),
                    meta,
                })
            } else {
                Some(DecodedEvent::Delta {
                    part_key,
                    delta: delta?.to_string(),
                    meta,
                })
            }
        }
        "session.idle" | "message.completed" => Some(DecodedEvent::Done {
            reason: kind.to_string(),
        }),
        "session.error" => {
            let message =
                extract_error_message(properties).unwrap_or_else(|| "session error".to_string());
            Some(DecodedEvent::Error { message })
        }
        _ => None,
    }
}

fn text_payload(meta: &PartMeta, text: &str) -> Value {
    let mut map = Map::new();
    map.insert("text".to_string(), Value::String(text.to_string()));
    if let Some(part_id) = &meta.part_id {
        map.insert("part_id".to_string(), Value::String(part_id.clone()));
    }
    if let Some(message_id) = &meta.message_id {
        map.insert("message_id".to_string(), Value::String(message_id.clone()));
    }
    if let Some(session_id) = &meta.session_id {
        map.insert("session_id".to_string(), Value::String(session_id.clone()));
    }
    Value::Object(map)
}

/// Stateless mapping from one OpenCode SSE `(event_name, data)` pair to zero
/// or more `SignalEvent`s.
///
/// `message.part.updated` carries cumulative text, so without history this
/// maps it to `stream.snapshot` (full text). Use [`OpenCodeDecoder`] when
/// feeding a streaming UI with `stream.delta` incremental events. `[DONE]`,
/// `session.idle` and `message.completed` map to `stream.done`;
/// `session.error` maps to `stream.error`; malformed/unknown events return an
/// empty vector.
pub fn opencode_event_to_signals(event_name: Option<&str>, data: &str) -> Vec<SignalEvent> {
    match decode_event(event_name, data) {
        Some(DecodedEvent::Delta { delta, meta, .. }) => {
            vec![SignalEvent::new(
                "stream.delta",
                text_payload(&meta, &delta),
            )]
        }
        Some(DecodedEvent::Cumulative { text, meta, .. }) => {
            vec![SignalEvent::new(
                "stream.snapshot",
                text_payload(&meta, &text),
            )]
        }
        Some(DecodedEvent::Done { reason }) => {
            vec![SignalEvent::new("stream.done", json!({ "reason": reason }))]
        }
        Some(DecodedEvent::Error { message }) => {
            vec![SignalEvent::new(
                "stream.error",
                json!({ "message": message }),
            )]
        }
        None => Vec::new(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PartState {
    text: String,
    /// Suffix emitted by the most recent cumulative snapshot, used once to
    /// suppress a stale `message.part.delta` describing the same chunk.
    last_cumulative_suffix: Option<String>,
}

/// Stateful OpenCode decoder that converts cumulative `message.part.updated`
/// snapshots and incremental `message.part.delta` events into non-duplicating
/// `stream.delta` / `stream.replace` signals. See the module docs for the
/// exact mapping rules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenCodeDecoder {
    parts: HashMap<String, PartState>,
}

impl OpenCodeDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears remembered per-part text (e.g. after a stream completes).
    pub fn reset(&mut self) {
        self.parts.clear();
    }

    /// Maps one SSE event into foreground signals.
    pub fn map(&mut self, event_name: Option<&str>, data: &str) -> Vec<SignalEvent> {
        match decode_event(event_name, data) {
            Some(DecodedEvent::Delta {
                part_key,
                delta,
                meta,
            }) => self.apply_delta(&part_key, &delta, &meta),
            Some(DecodedEvent::Cumulative {
                part_key,
                text,
                delta,
                meta,
            }) => self.apply_cumulative(&part_key, &text, delta.as_deref(), &meta),
            Some(DecodedEvent::Done { reason }) => {
                self.reset();
                vec![SignalEvent::new("stream.done", json!({ "reason": reason }))]
            }
            Some(DecodedEvent::Error { message }) => {
                vec![SignalEvent::new(
                    "stream.error",
                    json!({ "message": message }),
                )]
            }
            None => Vec::new(),
        }
    }

    fn apply_delta(&mut self, part_key: &str, delta: &str, meta: &PartMeta) -> Vec<SignalEvent> {
        if delta.is_empty() {
            return Vec::new();
        }
        let state = self.parts.entry(part_key.to_string()).or_default();
        if state.last_cumulative_suffix.as_deref() == Some(delta) {
            state.last_cumulative_suffix = None;
            return Vec::new();
        }
        state.last_cumulative_suffix = None;
        state.text.push_str(delta);
        vec![SignalEvent::new("stream.delta", text_payload(meta, delta))]
    }

    fn apply_cumulative(
        &mut self,
        part_key: &str,
        text: &str,
        event_delta: Option<&str>,
        meta: &PartMeta,
    ) -> Vec<SignalEvent> {
        let state = self.parts.entry(part_key.to_string()).or_default();
        let known = state.text.clone();
        let mut target = text.to_string();
        if target == known {
            if let Some(delta) = event_delta.filter(|delta| !delta.is_empty()) {
                if known.ends_with(delta) {
                    // The snapshot already contains this delta.
                    state.last_cumulative_suffix = None;
                    return Vec::new();
                }
                target.push_str(delta);
            }
        }
        if target == known {
            state.last_cumulative_suffix = None;
            return Vec::new();
        }
        if target.starts_with(&known) {
            let suffix = target[known.len()..].to_string();
            if suffix.is_empty() {
                state.last_cumulative_suffix = None;
                return Vec::new();
            }
            state.text = target;
            state.last_cumulative_suffix = Some(suffix.clone());
            vec![SignalEvent::new(
                "stream.delta",
                text_payload(meta, &suffix),
            )]
        } else if known.starts_with(&target) {
            // Out-of-order/stale snapshot older than what was already emitted.
            state.last_cumulative_suffix = None;
            Vec::new()
        } else {
            state.text = target.clone();
            state.last_cumulative_suffix = None;
            vec![SignalEvent::new(
                "stream.replace",
                text_payload(meta, &target),
            )]
        }
    }
}

// ---------------------------------------------------------------------------
// Reconnect/backoff
// ---------------------------------------------------------------------------

/// Default initial reconnect delay.
pub const DEFAULT_RETRY_INITIAL: Duration = Duration::from_millis(500);
/// Default maximum reconnect delay.
pub const DEFAULT_RETRY_MAX: Duration = Duration::from_secs(30);
/// Lower bound for server-provided `retry:` hints.
pub const MIN_RETRY_DELAY: Duration = Duration::from_millis(10);

/// Bounded exponential reconnect backoff honoring SSE `retry:` hints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconnectBackoff {
    initial: Duration,
    max: Duration,
    next: Duration,
    hint: Option<Duration>,
}

impl ReconnectBackoff {
    /// `initial` and `max` are clamped to at least [`MIN_RETRY_DELAY`] and
    /// `initial <= max`.
    pub fn new(initial: Duration, max: Duration) -> Self {
        let max = max.max(MIN_RETRY_DELAY);
        let initial = initial.clamp(MIN_RETRY_DELAY, max);
        Self {
            initial,
            max,
            next: initial,
            hint: None,
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(DEFAULT_RETRY_INITIAL, DEFAULT_RETRY_MAX)
    }

    /// Records a server `retry:` hint in milliseconds, clamped to
    /// `10ms..=max`; the next delay uses it as the new base delay.
    pub fn set_retry_hint_ms(&mut self, ms: u64) {
        let hint = Duration::from_millis(ms).clamp(MIN_RETRY_DELAY, self.max);
        self.hint = Some(hint);
        self.next = hint;
    }

    /// Returns the next reconnect delay and advances the exponential step.
    pub fn next_delay(&mut self) -> Duration {
        let delay = self.hint.take().unwrap_or(self.next).min(self.max);
        self.next = self.next.saturating_mul(2).min(self.max);
        delay
    }

    /// Resets exponential growth after a connection delivered progress.
    pub fn on_progress(&mut self) {
        self.next = self.initial;
    }

    /// Resets both the delay and any pending `retry:` hint.
    pub fn reset(&mut self) {
        self.next = self.initial;
        self.hint = None;
    }
}

impl Default for ReconnectBackoff {
    fn default() -> Self {
        Self::with_defaults()
    }
}

// ---------------------------------------------------------------------------
// Minimal HTTP/1.1 SSE client
// ---------------------------------------------------------------------------

/// Outcome of one SSE connection attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamEnd {
    /// The server sent the `[DONE]` sentinel.
    Done,
    /// The response body ended (chunk terminator, Content-Length, or EOF).
    Closed,
    /// The stop flag was set or the foreground channel was closed.
    Stopped,
}

/// Errors from the minimal SSE HTTP client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamError {
    Stopped,
    ChannelClosed,
    InvalidUrl(String),
    Connect(String),
    Io(String),
    Http(String),
    Protocol(String),
}

impl std::fmt::Display for StreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StreamError::Stopped => write!(f, "stream stopped"),
            StreamError::ChannelClosed => write!(f, "foreground channel closed"),
            StreamError::InvalidUrl(message) => write!(f, "invalid SSE URL: {message}"),
            StreamError::Connect(message) => write!(f, "SSE connect failed: {message}"),
            StreamError::Io(message) => write!(f, "SSE I/O failed: {message}"),
            StreamError::Http(message) => write!(f, "SSE HTTP error: {message}"),
            StreamError::Protocol(message) => write!(f, "SSE protocol error: {message}"),
        }
    }
}

impl std::error::Error for StreamError {}

/// Parsed plain-HTTP URL used by the minimal SSE client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpUrl {
    pub host: String,
    pub port: u16,
    pub path: String,
    pub host_header: String,
}

/// Parses an `http://host[:port][/path[?query]]` URL. HTTPS and credentials
/// are rejected.
pub fn parse_http_url(input: &str) -> Result<HttpUrl, StreamError> {
    let rest = input.strip_prefix("http://").ok_or_else(|| {
        StreamError::InvalidUrl("only plain http:// URLs are supported".to_string())
    })?;
    if rest.is_empty() {
        return Err(StreamError::InvalidUrl("missing host".to_string()));
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], rest[index..].to_string()),
        None => (rest, "/".to_string()),
    };
    if authority.is_empty()
        || authority.contains('@')
        || authority
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(StreamError::InvalidUrl(
            "invalid host or credentials".to_string(),
        ));
    }
    if path.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(StreamError::InvalidUrl(
            "invalid characters in path".to_string(),
        ));
    }
    let (host, port) = parse_authority(authority)?;
    Ok(HttpUrl {
        host,
        port,
        path,
        host_header: authority.to_string(),
    })
}

fn parse_authority(authority: &str) -> Result<(String, u16), StreamError> {
    let invalid = || StreamError::InvalidUrl("invalid host/port".to_string());
    if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']').ok_or_else(invalid)?;
        let host = &rest[..end];
        if host.is_empty() {
            return Err(invalid());
        }
        let after = &rest[end + 1..];
        let port = if after.is_empty() {
            80
        } else {
            let port = after.strip_prefix(':').ok_or_else(invalid)?;
            port.parse::<u16>().map_err(|_| invalid())?
        };
        return Ok((host.to_string(), port));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && !port.contains(':') => (host, Some(port)),
        _ => (authority, None),
    };
    if host.is_empty() || host.contains(':') {
        return Err(invalid());
    }
    let port = match port {
        Some(port) => port.parse::<u16>().map_err(|_| invalid())?,
        None => 80,
    };
    Ok((host.to_string(), port))
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    let crlf = buf
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| (index, index + 4));
    let lf = buf
        .windows(2)
        .position(|window| window == b"\n\n")
        .map(|index| (index, index + 2));
    match (crlf, lf) {
        (Some(crlf), Some(lf)) => Some(if crlf.0 <= lf.0 { crlf } else { lf }),
        (Some(crlf), None) => Some(crlf),
        (None, Some(lf)) => Some(lf),
        (None, None) => None,
    }
}

fn find_line_end(buf: &[u8]) -> Option<(usize, usize)> {
    let crlf = buf
        .windows(2)
        .position(|window| window == b"\r\n")
        .map(|index| (index, index + 2));
    let lf = buf
        .windows(1)
        .position(|window| window == b"\n")
        .map(|index| (index, index + 1));
    match (crlf, lf) {
        (Some(crlf), Some(lf)) => Some(if crlf.0 <= lf.0 { crlf } else { lf }),
        (Some(crlf), None) => Some(crlf),
        (None, Some(lf)) => Some(lf),
        (None, None) => None,
    }
}

fn parse_http_head(head: &str) -> Result<(u16, HashMap<String, String>), StreamError> {
    let mut lines = head.lines();
    let status_line = lines
        .next()
        .ok_or_else(|| StreamError::Protocol("missing HTTP status line".to_string()))?;
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/") {
        return Err(StreamError::Protocol(format!(
            "unsupported HTTP status line: {status_line}"
        )));
    }
    let status = parts
        .next()
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| StreamError::Protocol(format!("invalid HTTP status: {status_line}")))?;
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    Ok((status, headers))
}

async fn read_with_stop<R: AsyncRead + Unpin>(
    reader: &mut R,
    buf: &mut [u8],
    stop: &AtomicBool,
) -> Result<usize, StreamError> {
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(StreamError::Stopped);
        }
        match tokio::time::timeout(STOP_POLL, reader.read(buf)).await {
            Ok(Ok(count)) => return Ok(count),
            Ok(Err(error)) => return Err(StreamError::Io(error.to_string())),
            Err(_) => {}
        }
    }
}

async fn read_http_response_head(
    stream: &mut TcpStream,
    stop: &AtomicBool,
) -> Result<(u16, HashMap<String, String>, Vec<u8>), StreamError> {
    let mut buf = Vec::with_capacity(4096);
    loop {
        if let Some((head_end, body_start)) = find_header_end(&buf) {
            let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
            let leftover = buf[body_start..].to_vec();
            let (status, headers) = parse_http_head(&head)?;
            return Ok((status, headers, leftover));
        }
        if buf.len() >= MAX_HTTP_HEAD_BYTES {
            return Err(StreamError::Protocol(
                "HTTP response headers too large".to_string(),
            ));
        }
        let mut chunk = [0u8; 2048];
        let count = read_with_stop(stream, &mut chunk, stop).await?;
        if count == 0 {
            return Err(StreamError::Protocol(
                "connection closed before HTTP response headers".to_string(),
            ));
        }
        buf.extend_from_slice(&chunk[..count]);
    }
}

struct SseSink<'a> {
    parser: SseParser,
    decoder: &'a mut OpenCodeDecoder,
    backoff: &'a mut ReconnectBackoff,
    tx: &'a Sender<SignalEvent>,
}

impl<'a> SseSink<'a> {
    async fn feed(&mut self, bytes: &[u8]) -> Result<Option<StreamEnd>, StreamError> {
        for item in self.parser.feed(bytes) {
            match item {
                SseItem::Retry(ms) => self.backoff.set_retry_hint_ms(ms),
                SseItem::Done => {
                    self.send(SignalEvent::new(
                        "stream.done",
                        json!({ "reason": "[DONE]" }),
                    ))
                    .await?;
                    return Ok(Some(StreamEnd::Done));
                }
                SseItem::Event(event) => {
                    let signals = self.decoder.map(event.event.as_deref(), &event.data);
                    for signal in signals {
                        self.send(signal).await?;
                    }
                }
            }
        }
        Ok(None)
    }

    async fn send(&mut self, event: SignalEvent) -> Result<(), StreamError> {
        if self.tx.send(event).await.is_err() {
            return Err(StreamError::ChannelClosed);
        }
        self.backoff.on_progress();
        Ok(())
    }
}

async fn read_chunked_body(
    stream: &mut TcpStream,
    mut buf: Vec<u8>,
    sink: &mut SseSink<'_>,
    stop: &AtomicBool,
) -> Result<StreamEnd, StreamError> {
    loop {
        let (line_end, consumed) = loop {
            if let Some(found) = find_line_end(&buf) {
                break found;
            }
            if buf.len() > 128 {
                return Err(StreamError::Protocol(
                    "HTTP chunk size line too long".to_string(),
                ));
            }
            let mut chunk = [0u8; 4096];
            let count = read_with_stop(stream, &mut chunk, stop).await?;
            if count == 0 {
                return Err(StreamError::Protocol(
                    "connection closed inside chunked body".to_string(),
                ));
            }
            buf.extend_from_slice(&chunk[..count]);
        };
        let line = String::from_utf8_lossy(&buf[..line_end]).into_owned();
        let size_text = line.split(';').next().unwrap_or("").trim();
        if size_text.is_empty() {
            return Err(StreamError::Protocol("empty HTTP chunk size".to_string()));
        }
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| StreamError::Protocol(format!("invalid HTTP chunk size: {line}")))?;
        buf.drain(..consumed);
        if size == 0 {
            return Ok(StreamEnd::Closed);
        }
        if size > MAX_HTTP_CHUNK_BYTES {
            return Err(StreamError::Protocol(
                "HTTP chunk exceeds size limit".to_string(),
            ));
        }
        let need = size
            .checked_add(2)
            .ok_or_else(|| StreamError::Protocol("HTTP chunk size overflow".to_string()))?;
        while buf.len() < need {
            let mut chunk = [0u8; 4096];
            let count = read_with_stop(stream, &mut chunk, stop).await?;
            if count == 0 {
                return Err(StreamError::Protocol(
                    "connection closed inside HTTP chunk".to_string(),
                ));
            }
            buf.extend_from_slice(&chunk[..count]);
        }
        if &buf[size..need] != b"\r\n" {
            return Err(StreamError::Protocol(
                "missing CRLF after HTTP chunk data".to_string(),
            ));
        }
        if let Some(end) = sink.feed(&buf[..size]).await? {
            return Ok(end);
        }
        buf.drain(..need);
    }
}

async fn read_close_body(
    stream: &mut TcpStream,
    leftover: Vec<u8>,
    sink: &mut SseSink<'_>,
    stop: &AtomicBool,
) -> Result<StreamEnd, StreamError> {
    if !leftover.is_empty() {
        if let Some(end) = sink.feed(&leftover).await? {
            return Ok(end);
        }
    }
    let mut buf = [0u8; 8192];
    loop {
        let count = read_with_stop(stream, &mut buf, stop).await?;
        if count == 0 {
            return Ok(StreamEnd::Closed);
        }
        if let Some(end) = sink.feed(&buf[..count]).await? {
            return Ok(end);
        }
    }
}

async fn read_fixed_body(
    stream: &mut TcpStream,
    leftover: Vec<u8>,
    length: usize,
    sink: &mut SseSink<'_>,
    stop: &AtomicBool,
) -> Result<StreamEnd, StreamError> {
    let mut remaining = length;
    if !leftover.is_empty() {
        let take = leftover.len().min(remaining);
        if let Some(end) = sink.feed(&leftover[..take]).await? {
            return Ok(end);
        }
        remaining -= take;
    }
    let mut buf = [0u8; 8192];
    while remaining > 0 {
        let limit = remaining.min(buf.len());
        let count = read_with_stop(stream, &mut buf[..limit], stop).await?;
        if count == 0 {
            return Err(StreamError::Protocol(
                "connection closed before Content-Length bytes arrived".to_string(),
            ));
        }
        if let Some(end) = sink.feed(&buf[..count]).await? {
            return Ok(end);
        }
        remaining -= count;
    }
    Ok(StreamEnd::Closed)
}

/// Performs one SSE connection: HTTP GET, response header validation, body
/// decoding (chunked / Content-Length / close-delimited) and event mapping.
///
/// Stop is polled at most every 100ms while waiting for network data. Any
/// `retry:` lines update `backoff` and any mapped signals are sent through
/// `tx` (bounded channel; `send().await` provides backpressure).
pub async fn stream_sse_once(
    url: &str,
    tx: &Sender<SignalEvent>,
    stop: &Arc<AtomicBool>,
    decoder: &mut OpenCodeDecoder,
    backoff: &mut ReconnectBackoff,
) -> Result<StreamEnd, StreamError> {
    match stream_sse_once_inner(url, tx, stop, decoder, backoff).await {
        Err(StreamError::Stopped | StreamError::ChannelClosed) => Ok(StreamEnd::Stopped),
        other => other,
    }
}

async fn stream_sse_once_inner(
    url: &str,
    tx: &Sender<SignalEvent>,
    stop: &Arc<AtomicBool>,
    decoder: &mut OpenCodeDecoder,
    backoff: &mut ReconnectBackoff,
) -> Result<StreamEnd, StreamError> {
    let url = parse_http_url(url)?;
    if stop.load(Ordering::Relaxed) {
        return Err(StreamError::Stopped);
    }
    let mut stream = match tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((url.host.as_str(), url.port)),
    )
    .await
    {
        Ok(Ok(stream)) => stream,
        Ok(Err(error)) => return Err(StreamError::Connect(error.to_string())),
        Err(_) => {
            return Err(StreamError::Connect(format!(
                "timed out connecting to {}",
                url.host_header
            )))
        }
    };
    let _ = stream.set_nodelay(true);
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nAccept: text/event-stream\r\nCache-Control: no-cache\r\nUser-Agent: trel-opencode-sse-host\r\nConnection: close\r\n\r\n",
        url.path, url.host_header
    );
    match tokio::time::timeout(WRITE_TIMEOUT, async {
        stream.write_all(request.as_bytes()).await?;
        stream.flush().await
    })
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Err(StreamError::Io(error.to_string())),
        Err(_) => return Err(StreamError::Io("timed out writing request".to_string())),
    }
    let (status, headers, leftover) = read_http_response_head(&mut stream, stop).await?;
    if status != 200 {
        return Err(StreamError::Http(format!(
            "unexpected HTTP status {status}"
        )));
    }
    if let Some(content_type) = headers.get("content-type") {
        if !content_type
            .to_ascii_lowercase()
            .starts_with("text/event-stream")
        {
            return Err(StreamError::Http(format!(
                "unexpected Content-Type: {content_type}"
            )));
        }
    }
    let chunked = headers
        .get("transfer-encoding")
        .map(|value| {
            value
                .to_ascii_lowercase()
                .split(',')
                .any(|token| token.trim() == "chunked")
        })
        .unwrap_or(false);
    let mut sink = SseSink {
        parser: SseParser::new(),
        decoder,
        backoff,
        tx,
    };
    if chunked {
        read_chunked_body(&mut stream, leftover, &mut sink, stop).await
    } else if let Some(length) = headers.get("content-length") {
        let length = length.parse::<usize>().map_err(|_| {
            StreamError::Protocol(format!("invalid Content-Length header: {length}"))
        })?;
        read_fixed_body(&mut stream, leftover, length, &mut sink, stop).await
    } else {
        read_close_body(&mut stream, leftover, &mut sink, stop).await
    }
}

async fn sleep_or_stop(delay: Duration, stop: &AtomicBool) -> bool {
    let deadline = tokio::time::Instant::now() + delay;
    loop {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return false;
        }
        tokio::time::sleep((deadline - now).min(Duration::from_millis(100))).await;
    }
}

/// Runs [`stream_sse_once`] repeatedly, reconnecting with bounded exponential
/// backoff and honoring `retry:` hints until the stop flag is set or the
/// receiver is dropped.
pub async fn run_sse_client_loop(url: &str, tx: Sender<SignalEvent>, stop: Arc<AtomicBool>) {
    let mut decoder = OpenCodeDecoder::new();
    let mut backoff = ReconnectBackoff::with_defaults();
    loop {
        if stop.load(Ordering::Relaxed) || tx.is_closed() {
            return;
        }
        match stream_sse_once(url, &tx, &stop, &mut decoder, &mut backoff).await {
            Ok(StreamEnd::Stopped) => return,
            Ok(StreamEnd::Done) => {
                decoder.reset();
                backoff.reset();
            }
            Ok(StreamEnd::Closed) => {}
            Err(StreamError::Stopped | StreamError::ChannelClosed) => return,
            Err(error @ StreamError::InvalidUrl(_)) => {
                eprintln!("{error}");
                return;
            }
            Err(error) => {
                eprintln!("SSE connection ended: {error}");
            }
        }
        if tx.is_closed() {
            return;
        }
        let delay = backoff.next_delay();
        if sleep_or_stop(delay, &stop).await {
            return;
        }
    }
}

async fn wait_until_stopped(stop: Arc<AtomicBool>) {
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Spawns a background `std` thread that owns a tokio multi-thread runtime
/// and runs [`run_sse_client_loop`] until `stop` is set, the channel closes,
/// or the URL is invalid. The runtime is shut down with a short timeout
/// (`shutdown_timeout`) when the loop exits.
pub fn spawn_sse_host(
    url: impl Into<String>,
    tx: Sender<SignalEvent>,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    let url = url.into();
    std::thread::Builder::new()
        .name("trel-opencode-sse".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    eprintln!("failed to start tokio runtime for SSE host: {error}");
                    return;
                }
            };
            runtime.block_on(async move {
                tokio::select! {
                    _ = run_sse_client_loop(&url, tx, Arc::clone(&stop)) => {}
                    _ = wait_until_stopped(stop) => {}
                }
            });
            runtime.shutdown_timeout(Duration::from_millis(200));
        })
        .expect("spawn tokio SSE host thread")
}
