//! `trel-proto`: line-delimited JSON session protocol over a local Unix domain socket.
//! Every request must carry the per-session token; the socket and descriptor are user-only.

use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Write};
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

enum DispatchOut {
    Reply(Value),
    Shutdown(Value),
}

#[cfg(unix)]
fn serve_unix<A: App>(mut session: Session<A>, socket_path: &str, token: &str) {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    let _ = std::fs::remove_file(socket_path);
    let listener = match UnixListener::bind(socket_path) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("trel-proto: cannot bind {socket_path}: {error}");
            std::process::exit(1);
        }
    };
    let _ = std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600));

    let mut shutdown = false;
    while !shutdown {
        let Ok((stream, _)) = listener.accept() else {
            continue;
        };
        let Ok(read_stream) = stream.try_clone() else {
            continue;
        };
        let reader = BufReader::new(read_stream);
        let mut writer = stream;
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let (response, should_shutdown) = handle_line(&mut session, token, &line);
            let text = serde_json::to_string(&response).unwrap_or_else(|_| {
                "{\"ok\":false,\"error\":{\"code\":\"internal\",\"message\":\"failed to serialize response\"}}"
                    .into()
            });
            if writeln!(writer, "{text}")
                .and_then(|_| writer.flush())
                .is_err()
            {
                break;
            }
            if should_shutdown {
                shutdown = true;
                break;
            }
        }
    }
    let _ = std::fs::remove_file(socket_path);
}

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

fn error_response(id: Value, error: UserError) -> Value {
    json!({ "id": id, "ok": false, "error": error })
}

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

fn str_param<'a>(params: &'a Value, key: &str) -> Result<&'a str, UserError> {
    params
        .get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| UserError::invalid_input(format!("missing `{key}`")).with_field(key))
}

fn opt_usize(params: &Value, key: &str) -> Option<usize> {
    params.get(key).and_then(|v| v.as_u64()).map(|n| n as usize)
}

fn dispatch<A: App>(
    session: &mut Session<A>,
    method: &str,
    params: &Value,
) -> Result<DispatchOut, UserError> {
    match method {
        "describe" => Ok(DispatchOut::Reply(session.describe(opt_usize(params, "budget")))),
        "tree" => {
            let query = TreeQuery {
                role: params.get("role").and_then(|v| v.as_str()).map(str::to_string),
                label: params.get("label").and_then(|v| v.as_str()).map(str::to_string),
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
                UserError::invalid_input(format!("unknown action `{action_str}`")).with_field("action")
            })?;
            let arg = params.get("arg").and_then(|v| v.as_str());
            let report = session.act(node, action, arg)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "invoke" => {
            let intent = str_param(params, "intent")?;
            let input = params.get("input").cloned().unwrap_or_else(|| json!({}));
            let report = session.invoke(intent, input)?;
            Ok(DispatchOut::Reply(report.payload_json()))
        }
        "observe" => {
            let since = params.get("since").and_then(|v| v.as_u64());
            Ok(DispatchOut::Reply(session.observe(since)?))
        }
        "expect" => {
            let kind = params.get("kind").and_then(|v| v.as_str()).unwrap_or("state");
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
            Ok(DispatchOut::Reply(json!({ "entries": session.trace(last) })))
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
        "shutdown" => Ok(DispatchOut::Shutdown(json!({ "bye": true }))),
        other => Err(UserError::new(
            "protocol/unknown-method",
            format!("unknown method `{other}`"),
        )),
    }
}
