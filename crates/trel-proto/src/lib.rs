//! `trel-proto`: line-delimited JSON session protocol over a local Unix domain socket.
//! Every request must carry the per-session token; the socket and descriptor are user-only.

use serde_json::{json, Map, Value};
use std::io::BufRead;
#[cfg(unix)]
use std::io::{BufReader, Write};
use trel_core::{Action, UserError};
use trel_runtime::{App, AppInit, NodeCheck, Session, TreeQuery};

/// Arguments accepted by a generated session binary (`--session --socket X --token Y --seed N`).
#[derive(Clone, Debug)]
pub struct SessionArgs {
    pub socket: String,
    pub token: String,
    pub seed: u64,
}

impl SessionArgs {
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Self, String> {
        let mut socket = None;
        let mut token = None;
        let mut seed = 7u64;
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--session" => {}
                "--socket" => socket = iter.next(),
                "--token" => token = iter.next(),
                "--seed" => {
                    let raw = iter.next().ok_or("--seed needs a value")?;
                    seed = raw.parse().map_err(|_| format!("invalid --seed `{raw}`"))?;
                }
                other => return Err(format!("unknown argument `{other}`")),
            }
        }
        Ok(Self {
            socket: socket.ok_or("missing --socket")?,
            token: token.ok_or("missing --token")?,
            seed,
        })
    }

    pub fn parse_or_exit() -> Self {
        match Self::parse(std::env::args().skip(1)) {
            Ok(args) => args,
            Err(error) => {
                eprintln!("trel session argument error: {error}");
                std::process::exit(2);
            }
        }
    }
}

pub fn serve_session<A: AppInit>(args: SessionArgs) {
    let session = Session::launch(args.seed, |cx| A::init(cx));
    serve(session, &args.socket, &args.token);
}

/// Serves a session until a `shutdown` request arrives. Blocks the current thread.
pub fn serve<A: App>(session: Session<A>, socket: &str, token: &str) {
    #[cfg(unix)]
    {
        serve_unix(session, socket, token);
    }
    #[cfg(not(unix))]
    {
        let _ = (session, socket, token);
        eprintln!("trel-proto: the MVP session server supports Unix domain sockets only");
        std::process::exit(1);
    }
}

#[cfg_attr(not(unix), allow(dead_code))]
enum DispatchOut {
    Reply(Value),
    Shutdown(Value),
}

#[cfg_attr(not(unix), allow(dead_code))]
const MAX_REQUEST_BYTES: usize = 1024 * 1024;
#[cfg(unix)]
const IDLE_TIMEOUT_SECS: u64 = 30;

/// Reads one newline-terminated line without ever buffering more than `limit` bytes.
/// Returns `Ok(None)` at EOF, or an `InvalidData` error when a line exceeds `limit`.
#[cfg_attr(not(unix), allow(dead_code))]
fn read_line_bounded<R: BufRead>(reader: &mut R, limit: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    loop {
        let (found, chunk_len) = {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                return if out.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(out))
                };
            }
            match available.iter().position(|&b| b == b'\n') {
                Some(pos) => {
                    if out.len() + pos + 1 > limit {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "request line exceeds size limit",
                        ));
                    }
                    out.extend_from_slice(&available[..=pos]);
                    (true, pos + 1)
                }
                None => {
                    let len = available.len();
                    if out.len() + len > limit {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "request line exceeds size limit",
                        ));
                    }
                    out.extend_from_slice(available);
                    (false, len)
                }
            }
        };
        reader.consume(chunk_len);
        if found {
            return Ok(Some(out));
        }
    }
}

#[cfg(unix)]
struct SessionJob {
    line: String,
    reply: std::sync::mpsc::Sender<(String, bool)>,
    /// Main thread waits on this after sending the reply (used for the shutdown path).
    ack: std::sync::mpsc::Receiver<()>,
}

/// Handles one client connection on its own thread. Requests are serialized through the
/// session channel because `Session<A>` stays on the main thread; a slow or idle connection
/// therefore never blocks other clients.
#[cfg(unix)]
fn handle_connection(
    mut stream: std::os::unix::net::UnixStream,
    job_tx: std::sync::mpsc::Sender<SessionJob>,
) {
    use std::sync::mpsc;
    use std::time::Duration;

    let Ok(read_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_stream);
    loop {
        match read_line_bounded(&mut reader, MAX_REQUEST_BYTES) {
            Ok(Some(bytes)) => {
                let line = String::from_utf8_lossy(&bytes).to_string();
                if line.trim().is_empty() {
                    continue;
                }
                let (reply_tx, reply_rx) = mpsc::channel();
                let (ack_tx, ack_rx) = mpsc::channel();
                if job_tx
                    .send(SessionJob {
                        line,
                        reply: reply_tx,
                        ack: ack_rx,
                    })
                    .is_err()
                {
                    break;
                }
                let Ok((text, should_shutdown)) =
                    reply_rx.recv_timeout(Duration::from_secs(IDLE_TIMEOUT_SECS))
                else {
                    break;
                };
                let written = writeln!(stream, "{text}")
                    .and_then(|_| stream.flush())
                    .is_ok();
                let _ = ack_tx.send(());
                if !written || should_shutdown {
                    break;
                }
            }
            Ok(None) => break,
            Err(error) => {
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) {
                    break;
                }
                let response = error_response(
                    Value::Null,
                    UserError::new(
                        "protocol/request-too-large",
                        format!("request line rejected: {error}"),
                    ),
                );
                let text = serde_json::to_string(&response).unwrap_or_else(|_| {
                    "{\"ok\":false,\"error\":{\"code\":\"protocol/request-too-large\",\"message\":\"request line rejected\"}}"
                        .into()
                });
                let _ = writeln!(stream, "{text}").and_then(|_| stream.flush());
                break;
            }
        }
    }
}

#[cfg(unix)]
fn serve_unix<A: App>(mut session: Session<A>, socket_path: &str, token: &str) {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    let _ = std::fs::remove_file(socket_path);
    let listener = match UnixListener::bind(socket_path) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("trel-proto: cannot bind {socket_path}: {error}");
            std::process::exit(1);
        }
    };
    let _ = std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600));
    if let Err(error) = listener.set_nonblocking(true) {
        eprintln!("trel-proto: cannot configure listener: {error}");
        std::process::exit(1);
    }

    let (job_tx, job_rx) = mpsc::channel::<SessionJob>();
    let stop = Arc::new(AtomicBool::new(false));
    let accept_stop = Arc::clone(&stop);
    let accept_handle = std::thread::spawn(move || {
        while !accept_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
                    let job_tx = job_tx.clone();
                    std::thread::spawn(move || handle_connection(stream, job_tx));
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    });

    while let Ok(job) = job_rx.recv() {
        let (response, should_shutdown) = handle_line(&mut session, token, &job.line);
        let text = serde_json::to_string(&response).unwrap_or_else(|_| {
            "{\"ok\":false,\"error\":{\"code\":\"internal\",\"message\":\"failed to serialize response\"}}"
                .into()
        });
        let _ = job.reply.send((text, should_shutdown));
        if should_shutdown {
            // Wait for the worker to flush the shutdown reply before returning/exiting.
            let _ = job.ack.recv_timeout(Duration::from_secs(5));
            break;
        }
    }
    stop.store(true, Ordering::Relaxed);
    let _ = accept_handle.join();
    let _ = std::fs::remove_file(socket_path);
}

#[cfg_attr(not(unix), allow(dead_code))]
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg_attr(not(unix), allow(dead_code))]
fn error_response(id: Value, error: UserError) -> Value {
    json!({ "id": id, "ok": false, "error": error })
}

#[cfg_attr(not(unix), allow(dead_code))]
fn handle_line<A: App>(session: &mut Session<A>, token: &str, line: &str) -> (Value, bool) {
    let request: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            return (
                error_response(
                    Value::Null,
                    UserError::new("protocol/bad-request", format!("invalid JSON: {error}")),
                ),
                false,
            )
        }
    };
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let provided = request.get("token").and_then(|v| v.as_str()).unwrap_or("");
    if !constant_time_eq(provided.as_bytes(), token.as_bytes()) {
        return (
            error_response(
                id,
                UserError::new("protocol/unauthorized", "invalid or missing session token"),
            ),
            false,
        );
    }
    let method = request.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
    match dispatch(session, method, &params) {
        Ok(DispatchOut::Reply(result)) => {
            let mut map = Map::new();
            map.insert("id".into(), id);
            map.insert("ok".into(), Value::Bool(true));
            map.insert("result".into(), result);
            (Value::Object(map), false)
        }
        Ok(DispatchOut::Shutdown(result)) => {
            let mut map = Map::new();
            map.insert("id".into(), id);
            map.insert("ok".into(), Value::Bool(true));
            map.insert("result".into(), result);
            map.insert("shutdown".into(), Value::Bool(true));
            (Value::Object(map), true)
        }
        Err(error) => (error_response(id, error), false),
    }
}

#[cfg_attr(not(unix), allow(dead_code))]
fn str_param<'a>(params: &'a Value, key: &str) -> Result<&'a str, UserError> {
    params
        .get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| UserError::invalid_input(format!("missing `{key}`")).with_field(key))
}

#[cfg_attr(not(unix), allow(dead_code))]
fn opt_usize(params: &Value, key: &str) -> Option<usize> {
    params.get(key).and_then(|v| v.as_u64()).map(|n| n as usize)
}

#[cfg_attr(not(unix), allow(dead_code))]
fn dispatch<A: App>(
    session: &mut Session<A>,
    method: &str,
    params: &Value,
) -> Result<DispatchOut, UserError> {
    match method {
        "describe" => Ok(DispatchOut::Reply(
            session.describe(opt_usize(params, "budget")),
        )),
        "tree" => {
            let query = TreeQuery {
                role: params
                    .get("role")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                label: params
                    .get("label")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                depth: opt_usize(params, "depth"),
                budget: opt_usize(params, "budget"),
                cursor: params
                    .get("cursor")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<usize>().ok())
                    .or_else(|| opt_usize(params, "cursor")),
            };
            Ok(DispatchOut::Reply(session.query_tree(&query)?))
        }
        "act" => {
            let node = str_param(params, "node")?;
            let action_str = str_param(params, "action")?;
            let action = Action::parse(action_str).ok_or_else(|| {
                UserError::invalid_input(format!("unknown action `{action_str}`"))
                    .with_field("action")
            })?;
            let arg = params.get("arg").and_then(|v| v.as_str());
            let report = session.act(node, action, arg)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "invoke" => {
            let intent = str_param(params, "intent")?;
            let input = params.get("input").cloned().unwrap_or_else(|| json!({}));
            let confirmed = params
                .get("confirmed")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let report = session.invoke_confirmed(intent, input, confirmed)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "observe" => {
            let since = params.get("since").and_then(|v| v.as_u64());
            Ok(DispatchOut::Reply(session.observe(since)?))
        }
        "expect" => {
            let kind = params
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("state");
            match kind {
                "state" => {
                    let query = str_param(params, "query")?;
                    session.expect_state(query)?;
                    Ok(DispatchOut::Reply(json!({ "passed": true })))
                }
                "node" => {
                    let node = str_param(params, "node")?;
                    let checks: NodeCheck = serde_json::from_value(
                        params.get("checks").cloned().unwrap_or_else(|| json!({})),
                    )
                    .map_err(|e| UserError::invalid_input(format!("invalid node checks: {e}")))?;
                    session.expect_node(node, &checks)?;
                    Ok(DispatchOut::Reply(json!({ "passed": true })))
                }
                other => Err(UserError::invalid_input(format!(
                    "unknown expect kind `{other}`"
                ))),
            }
        }
        "trace" => {
            let last = opt_usize(params, "last");
            Ok(DispatchOut::Reply(
                json!({ "entries": session.trace(last) }),
            ))
        }
        "snapshot" => Ok(DispatchOut::Reply(session.tree_json())),
        "wait" => {
            let report = session.wait()?;
            Ok(DispatchOut::Reply(
                serde_json::to_value(report).unwrap_or(Value::Null),
            ))
        }
        "undo" => {
            let report = session.undo()?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "redo" => {
            let report = session.redo()?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "signal" => {
            let name = str_param(params, "name")?;
            let payload = params.get("payload").cloned().unwrap_or_else(|| json!({}));
            let report = session.signal(name, payload)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "checkpoint" => {
            let history = params
                .get("history")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let checkpoint = if history {
                session.export_checkpoint()
            } else {
                session.export_checkpoint_compact()
            };
            let value = serde_json::to_value(checkpoint).map_err(|error| {
                UserError::new(
                    "checkpoint/io",
                    format!("cannot serialize checkpoint: {error}"),
                )
            })?;
            Ok(DispatchOut::Reply(value))
        }
        "restore" => {
            let value = params.get("checkpoint").cloned().ok_or_else(|| {
                UserError::invalid_input("missing `checkpoint`").with_field("checkpoint")
            })?;
            let checkpoint: trel_runtime::SessionCheckpoint = serde_json::from_value(value)
                .map_err(|error| {
                    UserError::new("checkpoint/invalid", format!("invalid checkpoint: {error}"))
                })?;
            session.restore_checkpoint(checkpoint)?;
            Ok(DispatchOut::Reply(json!({
                "ok": true,
                "rev": session.rev(),
                "state_hash": session.state_hash(),
            })))
        }
        "shutdown" => Ok(DispatchOut::Shutdown(json!({ "bye": true }))),
        other => Err(UserError::new(
            "protocol/unknown-method",
            format!("unknown method `{other}`"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{handle_line, read_line_bounded};
    use serde_json::{json, Value};
    use std::io::Cursor;
    use trel_core::*;
    use trel_runtime::*;

    #[derive(Clone, Debug, PartialEq)]
    struct ProtoApp {
        count: i64,
        last_signal: String,
    }

    impl ProtoApp {
        fn new() -> Self {
            Self {
                count: 0,
                last_signal: String::new(),
            }
        }
    }

    impl App for ProtoApp {
        fn name(&self) -> &'static str {
            "Proto"
        }

        fn view(&self) -> SemanticTree {
            SemanticTree::new(Node::new("app", Role::Window, "Proto").children(vec![
                Node::new("count", Role::Text, "Count").value(self.count.to_string()),
                Node::new("button", Role::Button, "Inc").action(Action::Click),
            ]))
        }

        fn describe(&self) -> Value {
            json!({
                "screen": "Proto",
                "state": { "count": self.count, "last_signal": self.last_signal }
            })
        }

        fn state(&self) -> Value {
            json!({
                "proto": { "count": self.count, "last_signal": self.last_signal }
            })
        }

        fn snapshot(&self) -> Value {
            json!({ "count": self.count, "last_signal": self.last_signal })
        }

        fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
            let count = snapshot
                .get("count")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| UserError::internal("snapshot missing count"))?;
            let last_signal = snapshot
                .get("last_signal")
                .and_then(|v| v.as_str())
                .ok_or_else(|| UserError::internal("snapshot missing last_signal"))?
                .to_string();
            self.count = count;
            self.last_signal = last_signal;
            Ok(())
        }

        fn capabilities(&self) -> Vec<IntentSpec> {
            vec![
                IntentSpec::new("inc", "Increment", "Increment the counter.")
                    .schema(json!({ "type": "object", "additionalProperties": false }))
                    .undoable(true),
                IntentSpec::new("echo_signal", "Echo signal", "Emit a host signal.")
                    .schema(json!({
                        "type": "object",
                        "properties": { "name": { "type": "string" } },
                        "required": ["name"],
                        "additionalProperties": false
                    }))
                    .undoable(false),
                IntentSpec::new("loop_signal", "Loop signal", "Emit a self-feeding signal.")
                    .schema(json!({ "type": "object" }))
                    .undoable(false),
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
                    self.count += 1;
                    Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
                }
                "echo_signal" => {
                    let name = input["name"].as_str().unwrap_or("ping").to_string();
                    Ok(
                        TransitionOutcome::ok(json!({ "emitted": name })).with_effect(
                            Effect::Signal {
                                name,
                                payload: json!({ "bump": 2 }),
                            },
                        ),
                    )
                }
                "loop_signal" => Ok(TransitionOutcome::ok(json!({ "loop": true })).with_effect(
                    Effect::Signal {
                        name: "loop".into(),
                        payload: Value::Null,
                    },
                )),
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
            match (node, action) {
                ("button", Action::Click) => {
                    self.count += 1;
                    Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
                }
                _ => Err(UserError::action_not_allowed(node, action, &[])),
            }
        }

        fn on_event(
            &mut self,
            event: HostEvent,
            _cx: &mut Ctx,
        ) -> Result<TransitionOutcome, UserError> {
            match event {
                HostEvent::TimerFired { name } => {
                    self.last_signal = format!("timer:{name}");
                    Ok(TransitionOutcome::unit())
                }
                HostEvent::Signal { name, payload } => {
                    if name == "loop" {
                        return Ok(TransitionOutcome::unit().with_effect(Effect::Signal {
                            name: "loop".into(),
                            payload: Value::Null,
                        }));
                    }
                    self.last_signal = name;
                    self.count += payload["bump"].as_i64().unwrap_or(0);
                    Ok(TransitionOutcome::unit())
                }
            }
        }
    }

    fn proto_session() -> Session<ProtoApp> {
        Session::launch_as(7, Actor::test(), |_| ProtoApp::new())
    }

    fn call(
        session: &mut Session<ProtoApp>,
        token: &str,
        method: &str,
        params: Value,
    ) -> (Value, bool) {
        let request = json!({
            "id": 1,
            "token": token,
            "method": method,
            "params": params,
        });
        handle_line(session, "secret", &request.to_string())
    }

    #[test]
    fn new_methods_reject_missing_or_wrong_tokens_without_side_effects() {
        let mut session = proto_session();
        let before_hash = session.state_hash().to_string();
        let before_rev = session.rev();
        let cases = [
            ("checkpoint", json!({})),
            ("restore", json!({ "checkpoint": {} })),
            ("signal", json!({ "name": "ping" })),
            ("redo", json!({})),
        ];
        for (method, params) in cases {
            for request in [
                json!({ "id": 9, "token": "wrong", "method": method, "params": params }),
                json!({ "id": 10, "method": method, "params": params }),
            ] {
                let (response, shutdown) =
                    handle_line(&mut session, "secret", &request.to_string());
                assert_eq!(response["ok"], false, "{method}");
                assert_eq!(
                    response["error"]["code"], "protocol/unauthorized",
                    "{method}"
                );
                assert_eq!(response["id"], request["id"]);
                assert!(!shutdown);
            }
        }
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.rev(), before_rev);
        assert!(session.trace(None).is_empty());
    }

    #[test]
    fn protocol_dispatches_checkpoint_restore_signal_and_redo() {
        let mut session = proto_session();
        let (response, _) = call(&mut session, "secret", "invoke", json!({ "intent": "inc" }));
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["result"]["count"], 1);
        assert_eq!(session.rev(), 1);

        let (response, _) = call(
            &mut session,
            "secret",
            "signal",
            json!({ "name": "ping", "payload": { "bump": 2 } }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["observation"]["rev"], 2);
        assert_eq!(session.state()["proto"]["count"], 3);
        assert_eq!(session.state()["proto"]["last_signal"], "ping");
        assert_eq!(session.log().last().unwrap().command.label(), "signal:ping");

        let (checkpoint, _) = call(
            &mut session,
            "secret",
            "checkpoint",
            json!({ "history": false }),
        );
        assert_eq!(checkpoint["ok"], true);
        let checkpoint = checkpoint["result"].clone();
        assert_eq!(checkpoint["version"], 1);
        assert_eq!(checkpoint["rev"], 2);
        assert_eq!(checkpoint["snapshots"].as_array().unwrap().len(), 1);
        let checkpoint_hash = session.state_hash().to_string();

        let (response, _) = call(&mut session, "secret", "invoke", json!({ "intent": "inc" }));
        assert_eq!(response["ok"], true);
        assert_eq!(session.rev(), 3);
        assert_eq!(session.state()["proto"]["count"], 4);

        let (response, _) = call(
            &mut session,
            "secret",
            "restore",
            json!({ "checkpoint": checkpoint }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["rev"], 2);
        assert_eq!(session.rev(), 2);
        assert_eq!(session.state()["proto"]["count"], 3);
        assert_eq!(session.state_hash(), checkpoint_hash);
        assert_eq!(session.log().len(), 2);

        let (response, _) = call(&mut session, "secret", "invoke", json!({ "intent": "inc" }));
        assert_eq!(response["ok"], true);
        assert_eq!(session.rev(), 3);
        assert_eq!(session.state()["proto"]["count"], 4);

        let (response, _) = call(&mut session, "secret", "undo", json!({}));
        assert_eq!(response["ok"], true);
        assert_eq!(session.rev(), 4);
        assert_eq!(session.state()["proto"]["count"], 3);

        let (response, _) = call(&mut session, "secret", "redo", json!({}));
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["result"]["redone"], "inc");
        assert_eq!(session.rev(), 5);
        assert_eq!(session.state()["proto"]["count"], 4);
        assert_eq!(session.log().last().unwrap().command.label(), "redo:inc");

        let (response, _) = call(&mut session, "secret", "redo", json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "redo/empty");
    }

    #[test]
    fn protocol_reports_invalid_signal_and_checkpoint_and_signal_loops() {
        let mut session = proto_session();
        let (response, _) = call(&mut session, "secret", "signal", json!({ "name": "" }));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "name");

        let (response, _) = call(&mut session, "secret", "restore", json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "input/invalid");
        assert_eq!(response["error"]["field"], "checkpoint");

        let (response, _) = call(
            &mut session,
            "secret",
            "restore",
            json!({ "checkpoint": { "version": 99 } }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "checkpoint/invalid");

        let (checkpoint, _) = call(&mut session, "secret", "checkpoint", json!({}));
        let mut bad_version = checkpoint["result"].clone();
        bad_version["version"] = json!(99);
        let (response, _) = call(
            &mut session,
            "secret",
            "restore",
            json!({ "checkpoint": bad_version }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "checkpoint/version");

        let mut bad_hash = checkpoint["result"].clone();
        bad_hash["state_hash"] = json!("tampered");
        let before_hash = session.state_hash().to_string();
        let before_rev = session.rev();
        let (response, _) = call(
            &mut session,
            "secret",
            "restore",
            json!({ "checkpoint": bad_hash }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "checkpoint/invalid");
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.rev(), before_rev);

        let (response, _) = call(
            &mut session,
            "secret",
            "invoke",
            json!({ "intent": "echo_signal", "input": { "name": "auto" } }),
        );
        assert_eq!(response["ok"], true);
        assert_eq!(session.state()["proto"]["last_signal"], "auto");
        assert_eq!(session.state()["proto"]["count"], 2);
        assert_eq!(session.rev(), 2);
        let trace = session.trace(Some(1));
        assert_eq!(trace[0].command.label(), "signal:auto");
        assert!(session.log().iter().any(|entry| {
            matches!(&entry.command, CommandRecord::Signal { name, .. } if name == "auto")
        }));
        assert!(session.log().iter().any(|entry| {
            matches!(entry.command, CommandRecord::Invoke { .. })
                && entry
                    .effects
                    .iter()
                    .any(|effect| matches!(effect.effect, Effect::Signal { .. }))
        }));

        let before_hash = session.state_hash().to_string();
        let before_rev = session.rev();
        let before_log = session.log().len();
        let (response, _) = call(
            &mut session,
            "secret",
            "invoke",
            json!({ "intent": "loop_signal" }),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "runtime/signal-loop");
        assert_eq!(response["error"]["details"]["limit"], 64);
        assert_eq!(session.state_hash(), before_hash);
        assert_eq!(session.rev(), before_rev);
        assert_eq!(session.log().len(), before_log);

        let (response, _) = call(&mut session, "secret", "missing", json!({}));
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "protocol/unknown-method");
    }

    #[test]
    fn reads_newline_delimited_lines_and_eof() {
        let data = b"one\ntwo\nthree".to_vec();
        let mut cursor = Cursor::new(data);
        let first = read_line_bounded(&mut cursor, 16).unwrap().unwrap();
        assert_eq!(first, b"one\n");
        let second = read_line_bounded(&mut cursor, 16).unwrap().unwrap();
        assert_eq!(second, b"two\n");
        let third = read_line_bounded(&mut cursor, 16).unwrap().unwrap();
        assert_eq!(third, b"three");
        assert!(read_line_bounded(&mut cursor, 16).unwrap().is_none());
    }

    #[test]
    fn rejects_lines_larger_than_limit() {
        let mut cursor = Cursor::new(b"0123456789\n".to_vec());
        let error = read_line_bounded(&mut cursor, 8).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }
}
