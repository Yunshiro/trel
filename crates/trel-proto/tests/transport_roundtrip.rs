//! End-to-end transport test for the real session server on Unix sockets and the Windows
//! loopback TCP fallback: startup discovery, framing, token auth, all stateful RPC families
//! (invoke/observe/signal/checkpoint/restore/chunked restore/undo/redo), shutdown cleanup.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq)]
struct RoundTripApp {
    count: i64,
    last_signal: String,
}

impl RoundTripApp {
    fn new() -> Self {
        Self {
            count: 0,
            last_signal: String::new(),
        }
    }
}

impl App for RoundTripApp {
    fn name(&self) -> &'static str {
        "RoundTrip"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(Node::new("app", Role::Window, "RoundTrip").children(vec![
            Node::new("count", Role::Text, "Count").value(self.count.to_string()),
            Node::new("button", Role::Button, "Inc").action(Action::Click),
        ]))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "RoundTrip",
            "state": { "count": self.count, "last_signal": self.last_signal }
        })
    }

    fn state(&self) -> Value {
        json!({ "roundtrip": { "count": self.count, "last_signal": self.last_signal } })
    }

    fn snapshot(&self) -> Value {
        json!({ "count": self.count, "last_signal": self.last_signal })
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        self.count = snapshot
            .get("count")
            .and_then(|value| value.as_i64())
            .ok_or_else(|| UserError::internal("snapshot missing count"))?;
        self.last_signal = snapshot
            .get("last_signal")
            .and_then(|value| value.as_str())
            .ok_or_else(|| UserError::internal("snapshot missing last_signal"))?
            .to_string();
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![
            IntentSpec::new("inc", "Increment", "Increment the counter.")
                .schema(json!({ "type": "object", "additionalProperties": false }))
                .undoable(true),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if intent == "inc" {
            self.count += 1;
            Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
        } else {
            Err(UserError::unknown_intent(intent))
        }
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        _arg: Option<&str>,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        if node == "button" && action == Action::Click {
            self.count += 1;
            Ok(TransitionOutcome::ok(json!({ "count": self.count })).undoable(true))
        } else {
            Err(UserError::action_not_allowed(node, action, &[]))
        }
    }

    fn on_event(
        &mut self,
        event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match event {
            HostEvent::Signal { name, payload } => {
                self.last_signal = name;
                self.count += payload["bump"].as_i64().unwrap_or(0);
                Ok(TransitionOutcome::unit())
            }
            HostEvent::TimerFired { name } => {
                self.last_signal = format!("timer:{name}");
                Ok(TransitionOutcome::unit())
            }
            _ => Ok(TransitionOutcome::unit()),
        }
    }
}

#[cfg(unix)]
type ClientStream = std::os::unix::net::UnixStream;
#[cfg(not(unix))]
type ClientStream = std::net::TcpStream;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // Keep the path short: Unix domain socket paths are limited to SUN_LEN
    // (104 bytes on macOS) and the test socket lives inside this directory.
    let dir = std::env::temp_dir().join(format!("trel-p-{tag}-{:x}-{nanos:x}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn endpoint_arg(dir: &Path) -> String {
    let name = if cfg!(unix) {
        "session.sock"
    } else {
        "session.addr"
    };
    dir.join(name).to_string_lossy().to_string()
}

fn wait_connect(endpoint_arg: &str) -> ClientStream {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        #[cfg(unix)]
        {
            if let Ok(stream) = std::os::unix::net::UnixStream::connect(endpoint_arg) {
                return stream;
            }
        }
        #[cfg(not(unix))]
        {
            if let Ok(text) = std::fs::read_to_string(endpoint_arg) {
                if let Ok(addr) = text.trim().parse::<std::net::SocketAddr>() {
                    if addr.ip().is_loopback() {
                        if let Ok(stream) = std::net::TcpStream::connect(addr) {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                            return stream;
                        }
                    }
                }
            }
        }
        assert!(
            Instant::now() < deadline,
            "session server did not publish a connectable endpoint at {endpoint_arg}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn rpc(stream: &mut ClientStream, token: &str, method: &str, params: Value) -> Value {
    let request = json!({ "id": 1, "token": token, "method": method, "params": params });
    writeln!(stream, "{request}").expect("write request line");
    stream.flush().expect("flush request");
    let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
    let mut line = String::new();
    reader.read_line(&mut line).expect("read response line");
    serde_json::from_str(&line).unwrap_or_else(|error| panic!("invalid response `{line}`: {error}"))
}

#[test]
fn session_transport_roundtrip_and_cleanup() {
    let dir = temp_dir("roundtrip");
    let endpoint = endpoint_arg(&dir);
    let token = "transport-secret-token".to_string();

    let session = Session::launch_as(7, Actor::test(), |_| RoundTripApp::new());
    let server_endpoint = endpoint.clone();
    let server_token = token.clone();
    let server = std::thread::spawn(move || {
        trel_proto::serve(session, &server_endpoint, &server_token);
    });

    let mut stream = wait_connect(&endpoint);

    // Token auth remains mandatory over the transport.
    let denied = rpc(&mut stream, "wrong", "describe", json!({}));
    assert_eq!(denied["ok"], false);
    assert_eq!(denied["error"]["code"], "protocol/unauthorized");

    let described = rpc(&mut stream, &token, "describe", json!({}));
    assert_eq!(described["ok"], true, "{described}");
    assert_eq!(described["result"]["screen"], "RoundTrip");

    let invoked = rpc(&mut stream, &token, "invoke", json!({ "intent": "inc" }));
    assert_eq!(invoked["ok"], true, "{invoked}");
    assert_eq!(invoked["result"]["result"]["count"], 1);

    let observed = rpc(&mut stream, &token, "observe", json!({ "since": 0 }));
    assert_eq!(observed["ok"], true, "{observed}");

    let signaled = rpc(
        &mut stream,
        &token,
        "signal",
        json!({ "name": "ping", "payload": { "bump": 2 } }),
    );
    assert_eq!(signaled["ok"], true, "{signaled}");
    let described = rpc(&mut stream, &token, "describe", json!({}));
    assert_eq!(described["result"]["state"]["count"], 3);
    assert_eq!(described["result"]["state"]["last_signal"], "ping");

    let checkpoint = rpc(
        &mut stream,
        &token,
        "checkpoint",
        json!({ "history": false }),
    );
    assert_eq!(checkpoint["ok"], true, "{checkpoint}");
    let checkpoint_value = checkpoint["result"].clone();
    assert_eq!(checkpoint_value["version"], 1);
    assert_eq!(checkpoint_value["rev"], 2);

    let invoked = rpc(&mut stream, &token, "invoke", json!({ "intent": "inc" }));
    assert_eq!(invoked["ok"], true, "{invoked}");
    assert_eq!(invoked["result"]["result"]["count"], 4);

    let restored = rpc(
        &mut stream,
        &token,
        "restore",
        json!({ "checkpoint": checkpoint_value }),
    );
    assert_eq!(restored["ok"], true, "{restored}");
    assert_eq!(restored["result"]["rev"], 2);

    // Chunked restore uses the same transport framing and staging cleanup.
    let checkpoint_text = serde_json::to_string(&checkpoint_value).unwrap();
    let begin = rpc(
        &mut stream,
        &token,
        "restore_begin",
        json!({ "total_bytes": checkpoint_text.len() }),
    );
    assert_eq!(begin["ok"], true, "{begin}");
    let upload_id = begin["result"]["upload_id"].as_str().unwrap().to_string();
    let chunk = rpc(
        &mut stream,
        &token,
        "restore_chunk",
        json!({ "upload_id": upload_id, "data": checkpoint_text }),
    );
    assert_eq!(chunk["ok"], true, "{chunk}");
    let commit = rpc(
        &mut stream,
        &token,
        "restore_commit",
        json!({ "upload_id": upload_id }),
    );
    assert_eq!(commit["ok"], true, "{commit}");
    assert_eq!(commit["result"]["rev"], 2);

    let invoked = rpc(&mut stream, &token, "invoke", json!({ "intent": "inc" }));
    assert_eq!(invoked["ok"], true, "{invoked}");
    let undone = rpc(&mut stream, &token, "undo", json!({}));
    assert_eq!(undone["ok"], true, "{undone}");
    let redone = rpc(&mut stream, &token, "redo", json!({}));
    assert_eq!(redone["ok"], true, "{redone}");
    assert_eq!(redone["result"]["result"]["redone"], "inc");

    let shutdown = rpc(&mut stream, &token, "shutdown", json!({}));
    assert_eq!(shutdown["ok"], true, "{shutdown}");
    assert_eq!(shutdown["shutdown"], true);
    drop(stream);
    server.join().expect("session server thread");

    // Graceful shutdown removes the socket / endpoint discovery file.
    assert!(
        !Path::new(&endpoint).exists(),
        "transport endpoint artifact was not cleaned up"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
