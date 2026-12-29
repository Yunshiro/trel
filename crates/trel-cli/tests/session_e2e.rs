//! Cross-platform session CLI e2e: a real `trel-proto` session server plus the `trel` binary
//! cover discovery, RPC commands, chunked restore, live preview security checks and `trel stop`
//! fallback pid termination on both Unix sockets and the Windows loopback TCP transport.

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use trel_core::*;
use trel_runtime::*;

#[derive(Clone, Debug, PartialEq)]
struct CliApp {
    count: i64,
    last_signal: String,
}

impl CliApp {
    fn new() -> Self {
        Self {
            count: 0,
            last_signal: String::new(),
        }
    }
}

impl App for CliApp {
    fn name(&self) -> &'static str {
        "CliApp"
    }

    fn view(&self) -> SemanticTree {
        SemanticTree::new(Node::new("app", Role::Window, "CliApp").children(vec![
            Node::new("count", Role::Text, "Count").value(self.count.to_string()),
            Node::new("button", Role::Button, "Inc").action(Action::Click),
            Node::new("card", Role::Card, "Card").action(Action::Drag),
            Node::new("target", Role::Card, "Target"),
            Node::new("input", Role::TextInput, "Input").action(Action::ComposeText),
        ]))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "CliApp",
            "state": { "count": self.count, "last_signal": self.last_signal }
        })
    }

    fn state(&self) -> Value {
        json!({ "cliapp": { "count": self.count, "last_signal": self.last_signal } })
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
            HostEvent::Drag { phase, payload } => {
                self.last_signal = format!("drag:{}:{}", phase.as_str(), payload.source_id);
                Ok(TransitionOutcome::ok(json!({ "phase": phase.as_str() })))
            }
            HostEvent::Window { window } => {
                self.last_signal = format!("window:{}", window.kind);
                Ok(TransitionOutcome::unit())
            }
            HostEvent::TextComposition { composition } => {
                self.last_signal =
                    format!("text:{}:{}", composition.phase.as_str(), composition.text);
                Ok(TransitionOutcome::unit())
            }
        }
    }
}

struct TempDir {
    path: PathBuf,
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn temp_root(tag: &str) -> TempDir {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // Keep the path short: Unix domain socket paths are limited to SUN_LEN
    // (104 bytes on macOS) and the session socket lives inside `.trel`.
    let path =
        std::env::temp_dir().join(format!("trel-s-{tag}-{:x}-{nanos:x}", std::process::id()));
    fs::create_dir_all(path.join(".trel")).expect("create temp project");
    TempDir { path }
}

fn trel_bin() -> &'static str {
    env!("CARGO_BIN_EXE_trel")
}

fn run_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(trel_bin())
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn trel")
}

fn parse_json(output: &Output) -> Value {
    let text = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "trel failed ({})\nstdout:\n{text}\nstderr:\n{stderr}",
        output.status
    );
    serde_json::from_str(text.trim()).unwrap_or_else(|error| {
        panic!("stdout is not JSON: {error}\nstdout:\n{text}\nstderr:\n{stderr}")
    })
}

fn wait_session_ready(_endpoint_path: &Path, endpoint_arg: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        #[cfg(unix)]
        {
            if std::os::unix::net::UnixStream::connect(endpoint_arg).is_ok() {
                return endpoint_arg.to_string();
            }
        }
        #[cfg(not(unix))]
        {
            if let Ok(text) = fs::read_to_string(_endpoint_path) {
                if let Ok(addr) = text.trim().parse::<std::net::SocketAddr>() {
                    if addr.ip().is_loopback() && std::net::TcpStream::connect(addr).is_ok() {
                        return addr.to_string();
                    }
                }
            }
        }
        assert!(
            Instant::now() < deadline,
            "session server did not become connectable at {endpoint_arg}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn http_request(port: u16, request: &str) -> String {
    let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect preview server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

struct PreviewProcess(Child);

impl Drop for PreviewProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn session_cli_commands_roundtrip_and_preview_serve_work() {
    let root = temp_root("roundtrip");
    let project = &root.path;
    // `preview` reads app.toml for theme selection; keep a valid spec without a theme file.
    fs::write(
        project.join("app.toml"),
        r#"schema = 1

[app]
name    = "CliApp"
store   = "memory"
session = "cliapp"

[types.Item]
id       = "Uuid"
title    = "Text(1..=80)"
done     = "Bool"
priority = "Priority"
due      = "Date?"

[enums.Priority]
variants = ["Low", "Normal", "High"]

[screens.Tasks]
route   = "/tasks"
pattern = "table"
records = "Item"

[patterns.Tasks.table]
columns     = ["done", "title", "priority", "due"]
sortable    = ["title", "priority", "due"]
filterable  = ["done", "priority"]
selectable  = "multi"
bulk        = ["complete"]
inline_edit = true

[dialogs.TaskForm]
pattern   = "form"
records   = "Item"
fields    = ["title", "priority", "due"]
open_from = ["Tasks.create"]

[patterns.Tasks.intents.create]
title    = "Create item"
risk     = "write"
confirm  = "never"
undoable = true

[patterns.Tasks.intents.complete]
title    = "Complete items"
risk     = "write"
confirm  = "never"
undoable = true
"#,
    )
    .unwrap();
    let endpoint_file = project.join(if cfg!(unix) {
        ".session.sock"
    } else {
        ".session.addr"
    });
    let endpoint_arg = endpoint_file.to_string_lossy().to_string();
    let token = "cli-e2e-token";

    let session = Session::launch_as(7, Actor::test(), |_| CliApp::new());
    let server_endpoint = endpoint_arg.clone();
    let server_token = token.to_string();
    let server = std::thread::spawn(move || {
        trel_proto::serve(session, &server_endpoint, &server_token);
    });

    let published = wait_session_ready(&endpoint_file, &endpoint_arg);
    let descriptor = if cfg!(unix) {
        json!({
            "socket": published,
            "token": token,
        })
    } else {
        json!({
            "socket": published,
            "socket_file": endpoint_arg,
            "token": token,
        })
    };
    fs::write(
        project.join(".trel").join("session.json"),
        format!("{descriptor}\n"),
    )
    .unwrap();

    let described = parse_json(&run_in(project, &["--json", "describe"]));
    assert_eq!(described["app"], "CliApp");
    assert_eq!(described["state"]["count"], 0);

    let invoked = parse_json(&run_in(project, &["--json", "invoke", "inc"]));
    assert_eq!(invoked["ok"], true);
    assert_eq!(invoked["result"]["count"], 1);
    assert_eq!(invoked["observation"]["rev"], 1);

    let observed = parse_json(&run_in(project, &["--json", "observe", "--since", "0"]));
    assert!(observed.is_object(), "observe returned {observed}");
    assert_eq!(observed["rev"], 1);

    let checkpoint_path = project.join(".trel").join("checkpoint.json");
    let checkpoint_path_arg = checkpoint_path.to_string_lossy().to_string();
    let saved = parse_json(&run_in(
        project,
        &[
            "--json",
            "checkpoint",
            "--out",
            &checkpoint_path_arg,
            "--compact",
        ],
    ));
    assert_eq!(saved["ok"], true);
    assert_eq!(saved["rev"], 1);
    assert!(checkpoint_path.is_file());

    let invoked = parse_json(&run_in(project, &["--json", "invoke", "inc"]));
    assert_eq!(invoked["result"]["count"], 2);
    let restored = parse_json(&run_in(
        project,
        &["--json", "restore", &checkpoint_path_arg],
    ));
    assert_eq!(restored["ok"], true);
    assert_eq!(restored["rev"], 1);
    let described = parse_json(&run_in(project, &["--json", "describe"]));
    assert_eq!(described["state"]["count"], 1);

    let signaled = parse_json(&run_in(
        project,
        &["--json", "signal", "ping", "{\"bump\":2}"],
    ));
    assert_eq!(signaled["ok"], true);
    let described = parse_json(&run_in(project, &["--json", "describe"]));
    assert_eq!(described["state"]["count"], 3);
    assert_eq!(described["state"]["last_signal"], "ping");

    let undone = parse_json(&run_in(project, &["--json", "undo"]));
    assert_eq!(undone["ok"], true);
    let redone = parse_json(&run_in(project, &["--json", "redo"]));
    assert_eq!(redone["ok"], true);

    // Structured host events work end-to-end through the CLI and session protocol.
    let dragged = parse_json(&run_in(
        project,
        &[
            "--json",
            "drag",
            "drop",
            "card",
            "Card payload",
            "--target",
            "target",
            "--target-column",
            "done",
            "--x",
            "12.5",
            "--y",
            "48",
        ],
    ));
    assert_eq!(dragged["ok"], true, "{dragged}");
    assert_eq!(dragged["result"]["phase"], "drop");
    let described = parse_json(&run_in(project, &["--json", "describe"]));
    assert_eq!(described["state"]["last_signal"], "drag:drop:card");

    let windowed = parse_json(&run_in(
        project,
        &[
            "--json",
            "window-event",
            "resize",
            "--window-id",
            "main",
            "--width",
            "800",
            "--height",
            "600",
        ],
    ));
    assert_eq!(windowed["ok"], true, "{windowed}");
    let described = parse_json(&run_in(project, &["--json", "describe"]));
    assert_eq!(described["state"]["last_signal"], "window:resize");

    let composed = parse_json(&run_in(
        project,
        &[
            "--json",
            "text-composition",
            "input",
            "update",
            "ni",
            "--cursor",
            "2",
        ],
    ));
    assert_eq!(composed["ok"], true, "{composed}");
    let described = parse_json(&run_in(project, &["--json", "describe"]));
    assert_eq!(described["state"]["last_signal"], "text:update:ni");

    let rejected = run_in(project, &["--json", "drag", "bogus", "card"]);
    assert!(!rejected.status.success());
    let rejected_json: Value =
        serde_json::from_slice(&rejected.stdout).expect("structured drag error JSON");
    assert_eq!(rejected_json["ok"], false);
    assert_eq!(rejected_json["error"]["code"], "input/invalid");
    assert_eq!(rejected_json["error"]["field"], "phase");

    // Live preview uses the same session transport and keeps its Host/token checks.
    let mut preview = PreviewProcess(
        Command::new(trel_bin())
            .args([
                "--json",
                "preview",
                "--serve",
                "--port",
                "0",
                "--submit-on-enter",
            ])
            .current_dir(project)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn preview --serve"),
    );
    let stdout = preview.0.stdout.take().expect("preview stdout");
    let mut line = String::new();
    BufReader::new(stdout).read_line(&mut line).unwrap();
    let banner: Value = serde_json::from_str(line.trim()).unwrap_or_else(|error| {
        panic!("preview banner is not JSON: {error}\nline: {line}");
    });
    assert_eq!(banner["ok"], true, "{banner}");
    let url = banner["url"].as_str().expect("preview url");
    let host = url
        .strip_prefix("http://")
        .expect("http preview url")
        .trim_end_matches('/');
    let port: u16 = host.rsplit_once(':').expect("host:port").1.parse().unwrap();

    let ok_response = http_request(
        port,
        &format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
    );
    assert!(
        ok_response.starts_with("HTTP/1.1 200 OK"),
        "unexpected preview response: {ok_response}"
    );
    assert!(ok_response.contains("text/html"));
    assert!(ok_response.contains("Trel"));
    assert!(
        ok_response.contains("data-trel-submit-on-enter=\"true\""),
        "--submit-on-enter must be wired into live preview HTML: {ok_response}"
    );

    let bad_host = http_request(
        port,
        "GET / HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n",
    );
    assert!(bad_host.starts_with("HTTP/1.1 403 Forbidden"), "{bad_host}");
    assert!(bad_host.contains("preview/forbidden-host"));

    let bad_token_body = r#"{"node":"button","action":"click"}"#;
    let bad_token = http_request(
        port,
        &format!(
            "POST /action HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-Trel-Preview-Token: wrong\r\nConnection: close\r\n\r\n{}",
            bad_token_body.len(),
            bad_token_body
        ),
    );
    assert!(
        bad_token.starts_with("HTTP/1.1 403 Forbidden"),
        "{bad_token}"
    );
    assert!(bad_token.contains("preview/unauthorized"));

    drop(preview);

    let stopped = parse_json(&run_in(project, &["--json", "stop"]));
    assert_eq!(stopped["ok"], true);
    assert_eq!(stopped["stopped"], true);
    server.join().expect("session server thread");
    assert!(!project.join(".trel").join("session.json").exists());
    assert!(
        !endpoint_file.exists(),
        "endpoint artifact was not cleaned up"
    );
}

#[test]
fn stop_falls_back_to_pid_kill_when_transport_is_unavailable() {
    let root = temp_root("pid-kill");
    let project = &root.path;

    #[cfg(windows)]
    let mut dummy = Command::new("ping")
        .args(["-n", "60", "127.0.0.1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn dummy process");
    #[cfg(not(windows))]
    let mut dummy = Command::new("sleep")
        .arg("60")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn dummy process");

    let pid = dummy.id();
    let endpoint_file = project.join(".trel").join("endpoint.addr");
    fs::write(&endpoint_file, "127.0.0.1:1\n").unwrap();
    let descriptor = if cfg!(unix) {
        json!({
            "pid": pid,
            "socket": project.join(".trel").join("missing.sock").to_string_lossy(),
            "token": "stale",
        })
    } else {
        json!({
            "pid": pid,
            "socket": "127.0.0.1:1",
            "socket_file": endpoint_file.to_string_lossy(),
            "token": "stale",
        })
    };
    fs::write(
        project.join(".trel").join("session.json"),
        format!("{descriptor}\n"),
    )
    .unwrap();

    let stopped = parse_json(&run_in(project, &["--json", "stop"]));
    assert_eq!(stopped["ok"], true, "{stopped}");
    assert_eq!(stopped["stopped"], true);
    assert_eq!(stopped["forced"], true);
    assert_eq!(stopped["pid"], json!(pid));

    let mut exited = false;
    for _ in 0..50 {
        if matches!(dummy.try_wait(), Ok(Some(_))) {
            exited = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if !exited {
        let _ = dummy.kill();
        let _ = dummy.wait();
    }
    assert!(
        exited,
        "fallback pid kill did not terminate the session process"
    );
    assert!(!project.join(".trel").join("session.json").exists());
    #[cfg(not(unix))]
    assert!(!endpoint_file.exists());
}
