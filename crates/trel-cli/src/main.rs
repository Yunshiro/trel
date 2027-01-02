#![recursion_limit = "512"]

mod client;
mod docs;
mod project;
mod scaffold;

use clap::{Parser, Subcommand, ValueEnum};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// Mirrors `trel_proto::MAX_CHECKPOINT_BYTES` (the CLI does not depend on `trel-proto`).
const MAX_CLI_CHECKPOINT_BYTES: usize = 64 * 1024 * 1024;
/// Source text per chunk; leaves ample room for JSON escaping under the 1 MiB request line.
const CLI_RESTORE_CHUNK_BYTES: usize = 64 * 1024;

fn read_restore_text(path: &Path, max_bytes: usize) -> Result<String, (&'static str, String)> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        (
            "checkpoint/io",
            format!("cannot read checkpoint {}: {error}", path.display()),
        )
    })?;
    if metadata.len() > max_bytes as u64 {
        return Err((
            "checkpoint/too-large",
            format!(
                "checkpoint {} is {} bytes (limit {max_bytes} bytes)",
                path.display(),
                metadata.len()
            ),
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|error| {
        (
            "checkpoint/io",
            format!("cannot read checkpoint {}: {error}", path.display()),
        )
    })?;
    if text.len() > max_bytes {
        return Err((
            "checkpoint/too-large",
            format!(
                "checkpoint {} exceeds the {max_bytes} byte limit",
                path.display()
            ),
        ));
    }
    Ok(text)
}

/// Splits checkpoint text into chunks that never break a UTF-8 code point.
fn split_restore_chunks(text: &str, chunk_bytes: usize) -> Vec<&str> {
    let limit = chunk_bytes.max(1);
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < text.len() {
        let mut end = start.saturating_add(limit).min(text.len());
        while end > start && !text.is_char_boundary(end) {
            end -= 1;
        }
        if end == start {
            end = start
                + text[start..]
                    .chars()
                    .next()
                    .map(char::len_utf8)
                    .unwrap_or(0);
        }
        chunks.push(&text[start..end]);
        start = end;
    }
    chunks
}

#[derive(Parser)]
#[command(
    name = "trel",
    version,
    about = "Trel: AOT native UI toolkit for agents (MVP headless kernel)"
)]
struct Cli {
    /// Project directory containing app.toml (default: current directory)
    #[arg(long, global = true, default_value = ".")]
    project: PathBuf,
    /// Print machine-readable JSON for commands that default to human output
    #[arg(long, global = true)]
    json: bool,
    /// Pretty-print JSON output
    #[arg(long, global = true)]
    pretty: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum CheckFormat {
    Human,
    Json,
}

#[derive(Subcommand)]
enum Command {
    /// Scaffold a new Trel project
    New {
        name: String,
        /// Target directory (default: `./<name>`)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Local path to the trel facade crate for development (default: crates.io version
        /// matching this CLI)
        #[arg(long)]
        trel_path: Option<String>,
    },
    /// Generate `src/generated/*` and `tests/generated_<screen>.rs` from app.toml
    Gen,
    /// Validate the spec, detect generated-code drift and run cargo check
    Check {
        #[arg(long, value_enum, default_value_t = CheckFormat::Human)]
        format: CheckFormat,
        /// Skip `cargo check`
        #[arg(long)]
        no_cargo: bool,
        /// Accepted for compatibility; drift is always checked
        #[arg(long)]
        drift: bool,
    },
    /// Run generated and hand-written tests
    Test {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Update semantic snapshots (runs cargo test with TREL_BLESS=1)
    Bless {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Start a deterministic headless session (MVP: --headless --detach only)
    Run {
        #[arg(long)]
        headless: bool,
        #[arg(long)]
        detach: bool,
        #[arg(long, default_value_t = 7)]
        seed: u64,
        #[arg(long, default_value_t = 240)]
        timeout: u64,
        /// History profile: `standard` (default limits) or `light` (small bounded
        /// snapshot/log/undo history for long streaming sessions)
        #[arg(long, default_value = "standard", value_parser = ["standard", "light"])]
        profile: String,
    },
    /// Compact summary: screen, rev, available intents and key state
    Describe {
        #[arg(long)]
        budget: Option<usize>,
    },
    /// Semantic tree, pre-order flattened, with optional filters and token budget
    Tree {
        #[arg(long)]
        role: Option<String>,
        #[arg(long)]
        label: Option<String>,
        #[arg(long)]
        depth: Option<usize>,
        #[arg(long)]
        budget: Option<usize>,
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Locate a semantic node in a live native window and return its painted bounds
    Locate { node: String },
    /// Play a deterministic demo script and record frames
    Demo {
        #[command(subcommand)]
        command: DemoCmd,
    },
    /// Perform a semantic action on a node: click, select, set-text, set-value, hover, resize, scroll, close, window-event, compose-text, ...
    Act {
        node: String,
        action: String,
        arg: Option<String>,
    },
    /// Invoke an intent by name with a JSON object argument
    Invoke {
        intent: String,
        /// JSON object, e.g. '{"title":"Buy milk"}'
        input: Option<String>,
        /// Confirm intents whose manifest declares confirm = "always"
        #[arg(long)]
        confirm: bool,
    },
    /// Show what changed since a revision (or since the previous transition)
    Observe {
        #[arg(long)]
        since: Option<u64>,
    },
    /// Assert app state or a semantic node
    Expect {
        #[command(subcommand)]
        kind: ExpectCmd,
    },
    /// Show the event log
    Trace {
        #[arg(long)]
        last: Option<usize>,
    },
    /// Advance the virtual clock until the session is idle
    Wait,
    /// Undo the most recent undoable operation
    Undo,
    /// Redo the most recently undone operation
    Redo,
    /// Inject a named host signal into the running session
    Signal {
        name: String,
        /// JSON payload (default: {})
        payload: Option<String>,
    },
    /// Dispatch a structured drag lifecycle event (start/over/drop/cancel)
    Drag {
        /// Drag phase: start | over | drop | cancel
        phase: String,
        /// Source semantic node id
        source: String,
        /// Single-string payload transported alongside the structured fields
        payload: Option<String>,
        /// Drop target semantic node id
        #[arg(long)]
        target: Option<String>,
        #[arg(long)]
        source_parent: Option<String>,
        #[arg(long)]
        source_index: Option<usize>,
        #[arg(long)]
        source_column: Option<String>,
        #[arg(long)]
        target_parent: Option<String>,
        #[arg(long)]
        target_index: Option<usize>,
        #[arg(long)]
        target_column: Option<String>,
        #[arg(long)]
        x: Option<f64>,
        #[arg(long)]
        y: Option<f64>,
    },
    /// Dispatch a structured host window lifecycle event
    WindowEvent {
        /// Event kind, e.g. focus, blur, resize, moved, close-request, scale-factor-changed
        kind: String,
        #[arg(long)]
        window_id: Option<String>,
        #[arg(long)]
        width: Option<f64>,
        #[arg(long)]
        height: Option<f64>,
        #[arg(long)]
        x: Option<f64>,
        #[arg(long)]
        y: Option<f64>,
        #[arg(long)]
        scale_factor: Option<f64>,
        /// Additional JSON payload object/value (optional)
        payload: Option<String>,
    },
    /// Dispatch an IME text composition update for a semantic node
    TextComposition {
        node: String,
        /// Composition phase: start | update | commit | cancel
        phase: String,
        /// Current preedit or committed text
        text: Option<String>,
        /// Optional cursor offset in Unicode scalar values
        #[arg(long)]
        cursor: Option<usize>,
    },
    /// Export a deterministic session checkpoint as JSON (or write it to a file)
    Checkpoint {
        /// Write the checkpoint to this file instead of stdout
        #[arg(long)]
        out: Option<PathBuf>,
        /// Omit older semantic-tree history to keep the checkpoint small
        #[arg(long)]
        compact: bool,
    },
    /// Restore the running session from a checkpoint JSON file
    Restore { file: PathBuf },
    /// Stop the running session
    Stop,
    /// Render the current semantic tree as a self-contained HTML preview using the
    /// project's theme tokens (or the built-in Trel Zinc theme)
    Preview {
        /// Output HTML path (default: `<project>/.trel/preview.html`)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Open the rendered file (or the live preview URL) in the default browser
        #[arg(long)]
        open: bool,
        /// Serve an interactive preview on `http://127.0.0.1:<port>`; clicks and typing drive the live session
        #[arg(long)]
        serve: bool,
        /// Port for --serve
        #[arg(long, default_value_t = 4173)]
        port: u16,
        /// Theme for the preview: light | dark | auto (follow prefers-color-scheme) | built-in name (zinc is default)
        #[arg(long)]
        theme: Option<String>,
        /// Custom theme TOML file for the preview (overrides app.theme; relative paths
        /// resolve against the project directory)
        #[arg(long)]
        theme_file: Option<PathBuf>,
        /// Render the preview right-to-left (dir="rtl")
        #[arg(long)]
        rtl: bool,
        /// Document language for the preview (lang attribute, e.g. en | zh | ar)
        #[arg(long)]
        lang: Option<String>,
        /// In the interactive preview, Enter submits the focused input's press/click action
        /// (textarea: plain Enter or Cmd/Ctrl+Enter submits, Shift+Enter inserts a newline)
        #[arg(long)]
        submit_on_enter: bool,
    },
    /// Explain a diagnostic or runtime error code
    Explain { code: String },
    /// Describe patterns, components, actions and hooks
    Catalog { topic: Option<String> },
    /// Query the embedded docs
    Docs {
        #[command(subcommand)]
        command: DocsCmd,
    },
}

#[derive(Subcommand)]
enum DemoCmd {
    /// Play a demo JSON script offscreen through the example app and record frames
    Play {
        /// Demo script JSON path
        script: PathBuf,
        /// Output video (.mp4 via ffmpeg) or PNG frame directory
        #[arg(long)]
        out: Option<PathBuf>,
        /// Recording width override
        #[arg(long)]
        width: Option<u32>,
        /// Recording height override
        #[arg(long)]
        height: Option<u32>,
        /// Recording fps override
        #[arg(long)]
        fps: Option<u32>,
        /// Force PNG frame sequence output
        #[arg(long)]
        png_frames: bool,
        /// Build/run the example app in release mode
        #[arg(long)]
        release: bool,
    },
}

#[derive(Subcommand)]
enum ExpectCmd {
    /// Evaluate a state query, e.g. 'tasks.items | any(.title == "Buy milk")'
    State { query: String },
    /// Assert fields of a semantic node
    Node {
        id: String,
        #[arg(long)]
        role: Option<String>,
        #[arg(long)]
        label: Option<String>,
        #[arg(long)]
        value: Option<String>,
        #[arg(long)]
        enabled: Option<String>,
        #[arg(long)]
        checked: Option<String>,
        #[arg(long)]
        selected: Option<String>,
        #[arg(long)]
        action: Option<String>,
    },
}

#[derive(Subcommand)]
enum DocsCmd {
    /// Search embedded documentation; returns minimal snippets with anchors
    Query { term: String },
}

fn main() {
    let cli = Cli::parse();
    std::process::exit(run(cli));
}

fn run(cli: Cli) -> i32 {
    let project = project::normalize_project(&cli.project);
    let pretty = cli.pretty;
    let json_mode = cli.json;
    match cli.command {
        Command::New {
            name,
            dir,
            trel_path,
        } => {
            let dir = dir.unwrap_or_else(|| PathBuf::from(&name));
            match scaffold::scaffold(&name, &dir, trel_path.as_deref()) {
                Ok(files) => {
                    if json_mode {
                        let files: Vec<String> = files
                            .iter()
                            .map(|p| p.to_string_lossy().to_string())
                            .collect();
                        project::emit(
                            &json!({ "ok": true, "project": dir.to_string_lossy(), "files": files }),
                            pretty,
                        );
                    } else {
                        println!("created {} ({} files)", dir.display(), files.len());
                        println!("\nnext steps:");
                        println!("  cd {}", dir.display());
                        println!("  trel gen");
                        println!("  trel check");
                        println!("  trel test");
                        println!("  trel run --headless --detach --seed 7");
                    }
                    0
                }
                Err(message) => {
                    eprintln!("error: {message}");
                    1
                }
            }
        }
        Command::Gen => project::cmd_gen(&project, json_mode, pretty),
        Command::Check {
            format,
            no_cargo,
            drift: _,
        } => {
            let as_json = json_mode || matches!(format, CheckFormat::Json);
            project::cmd_check(&project, as_json, no_cargo, pretty)
        }
        Command::Test { args } => project::cmd_cargo_test(&project, &args, false),
        Command::Bless { args } => project::cmd_cargo_test(&project, &args, true),
        Command::Run {
            headless,
            detach,
            seed,
            timeout,
            profile,
        } => client::cmd_run(&project, headless, detach, seed, timeout, &profile, pretty),
        Command::Stop => client::cmd_stop(&project, pretty),
        Command::Preview {
            out,
            open,
            serve,
            port,
            theme,
            theme_file,
            rtl,
            lang,
            submit_on_enter,
        } => cmd_preview(
            &project,
            out,
            open,
            serve,
            port,
            pretty,
            theme,
            theme_file,
            rtl,
            lang,
            submit_on_enter,
        ),
        Command::Describe { budget } => {
            let mut params = Map::new();
            if let Some(budget) = budget {
                params.insert("budget".into(), json!(budget));
            }
            match session_call(&project, "describe", Value::Object(params), pretty) {
                Ok(value) => {
                    client::emit(&value, pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Tree {
            role,
            label,
            depth,
            budget,
            cursor,
        } => {
            let mut params = Map::new();
            if let Some(v) = role {
                params.insert("role".into(), json!(v));
            }
            if let Some(v) = label {
                params.insert("label".into(), json!(v));
            }
            if let Some(v) = depth {
                params.insert("depth".into(), json!(v));
            }
            if let Some(v) = budget {
                params.insert("budget".into(), json!(v));
            }
            if let Some(v) = cursor {
                params.insert("cursor".into(), json!(v));
            }
            match session_call(&project, "tree", Value::Object(params), pretty) {
                Ok(value) => {
                    client::emit(&value, pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Locate { node } => {
            let mut params = Map::new();
            params.insert("id".into(), json!(node));
            match session_call(&project, "locate", Value::Object(params), pretty) {
                Ok(value) => {
                    client::emit(&value, pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Demo { command } => match command {
            DemoCmd::Play {
                script,
                out,
                width,
                height,
                fps,
                png_frames,
                release,
            } => cmd_demo_play(
                &project,
                DemoPlayOptions {
                    script: &script,
                    out: out.as_deref(),
                    width,
                    height,
                    fps,
                    png_frames,
                    release,
                },
            ),
        },
        Command::Act { node, action, arg } => {
            let mut params = Map::new();
            params.insert("node".into(), json!(node));
            params.insert("action".into(), json!(action));
            if let Some(arg) = arg {
                params.insert("arg".into(), json!(arg));
            }
            match session_call(&project, "act", Value::Object(params), pretty) {
                Ok(payload) => {
                    client::emit(&merge_ok(payload), pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Invoke {
            intent,
            input,
            confirm,
        } => {
            let input: Value = match input {
                None => json!({}),
                Some(raw) => match serde_json::from_str(&raw) {
                    Ok(v) => v,
                    Err(e) => {
                        client::emit_error(
                            &json!({
                                "code": "input/invalid",
                                "message": format!("argument is not valid JSON: {e}"),
                            }),
                            pretty,
                        );
                        return 1;
                    }
                },
            };
            let params = json!({ "intent": intent, "input": input, "confirmed": confirm });
            match session_call(&project, "invoke", params, pretty) {
                Ok(payload) => {
                    client::emit(&merge_ok(payload), pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Observe { since } => {
            let params = match since {
                Some(since) => json!({ "since": since }),
                None => json!({}),
            };
            match session_call(&project, "observe", params, pretty) {
                Ok(value) => {
                    client::emit(&value, pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Expect { kind } => match kind {
            ExpectCmd::State { query } => {
                let params = json!({ "kind": "state", "query": query });
                expect_call(&project, params, json_mode, pretty)
            }
            ExpectCmd::Node {
                id,
                role,
                label,
                value,
                enabled,
                checked,
                selected,
                action,
            } => {
                let mut checks = Map::new();
                if let Some(v) = role {
                    checks.insert("role".into(), json!(v));
                }
                if let Some(v) = label {
                    checks.insert("label".into(), json!(v));
                }
                if let Some(v) = value {
                    checks.insert("value".into(), json!(v));
                }
                if let Some(v) = action {
                    checks.insert("action".into(), json!(v));
                }
                for (key, raw) in [
                    ("enabled", enabled),
                    ("checked", checked),
                    ("selected", selected),
                ] {
                    if let Some(raw) = raw {
                        match raw.parse::<bool>() {
                            Ok(b) => {
                                checks.insert(key.into(), json!(b));
                            }
                            Err(_) => {
                                client::emit_error(
                                    &json!({
                                        "code": "input/invalid",
                                        "message": format!("`--{key}` expects true or false, got `{raw}`"),
                                    }),
                                    pretty,
                                );
                                return 1;
                            }
                        }
                    }
                }
                let params = json!({ "kind": "node", "node": id, "checks": Value::Object(checks) });
                expect_call(&project, params, json_mode, pretty)
            }
        },
        Command::Trace { last } => {
            let params = match last {
                Some(last) => json!({ "last": last }),
                None => json!({}),
            };
            match session_call(&project, "trace", params, pretty) {
                Ok(value) => {
                    client::emit(&value, pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Wait => match session_call(&project, "wait", json!({}), pretty) {
            Ok(value) => {
                client::emit(&value, pretty);
                0
            }
            Err(code) => code,
        },
        Command::Undo => match session_call(&project, "undo", json!({}), pretty) {
            Ok(payload) => {
                client::emit(&merge_ok(payload), pretty);
                0
            }
            Err(code) => code,
        },
        Command::Redo => match session_call(&project, "redo", json!({}), pretty) {
            Ok(payload) => {
                client::emit(&merge_ok(payload), pretty);
                0
            }
            Err(code) => code,
        },
        Command::Signal { name, payload } => {
            let payload: Value = match payload {
                None => json!({}),
                Some(raw) => match serde_json::from_str(&raw) {
                    Ok(value) => value,
                    Err(error) => {
                        client::emit_error(
                            &json!({
                                "code": "input/invalid",
                                "message": format!("payload is not valid JSON: {error}"),
                                "field": "payload",
                            }),
                            pretty,
                        );
                        return 1;
                    }
                },
            };
            match session_call(
                &project,
                "signal",
                json!({ "name": name, "payload": payload }),
                pretty,
            ) {
                Ok(payload) => {
                    client::emit(&merge_ok(payload), pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Drag {
            phase,
            source,
            payload,
            target,
            source_parent,
            source_index,
            source_column,
            target_parent,
            target_index,
            target_column,
            x,
            y,
        } => {
            use trel_core::DragPayload;
            let drag = DragPayload {
                source_id: source,
                source_parent_id: source_parent,
                source_index,
                source_column,
                target_id: target,
                target_parent_id: target_parent,
                target_index,
                target_column,
                x,
                y,
                payload: payload.unwrap_or_default(),
                selected_ids: Vec::new(),
            };
            let params = json!({
                "phase": phase,
                "payload": serde_json::to_value(&drag).unwrap_or(Value::Null),
            });
            match session_call(&project, "drag", params, pretty) {
                Ok(payload) => {
                    client::emit(&merge_ok(payload), pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::WindowEvent {
            kind,
            window_id,
            width,
            height,
            x,
            y,
            scale_factor,
            payload,
        } => {
            let payload: Value = match payload {
                None => Value::Null,
                Some(raw) => match serde_json::from_str(&raw) {
                    Ok(value) => value,
                    Err(error) => {
                        client::emit_error(
                            &json!({
                                "code": "input/invalid",
                                "message": format!("payload is not valid JSON: {error}"),
                                "field": "payload",
                            }),
                            pretty,
                        );
                        return 1;
                    }
                },
            };
            let mut event = trel_core::WindowEvent::new(kind);
            event.window_id = window_id;
            event.width = width;
            event.height = height;
            event.x = x;
            event.y = y;
            event.scale_factor = scale_factor;
            event.payload = payload;
            let params = serde_json::to_value(&event).unwrap_or(Value::Null);
            match session_call(&project, "window_event", params, pretty) {
                Ok(payload) => {
                    client::emit(&merge_ok(payload), pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::TextComposition {
            node,
            phase,
            text,
            cursor,
        } => {
            let mut params = Map::new();
            params.insert("node".into(), json!(node));
            params.insert("phase".into(), json!(phase));
            if let Some(text) = text {
                params.insert("text".into(), json!(text));
            }
            if let Some(cursor) = cursor {
                params.insert("cursor".into(), json!(cursor));
            }
            match session_call(&project, "text_composition", Value::Object(params), pretty) {
                Ok(payload) => {
                    client::emit(&merge_ok(payload), pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Checkpoint { out, compact } => {
            let params = if compact {
                json!({ "history": false })
            } else {
                json!({})
            };
            let checkpoint = match session_call(&project, "checkpoint", params, pretty) {
                Ok(value) => value,
                Err(code) => return code,
            };
            match out {
                None => {
                    client::emit(&merge_ok(checkpoint), pretty);
                    0
                }
                Some(path) => {
                    if let Some(parent) = path.parent() {
                        if !parent.as_os_str().is_empty() {
                            if let Err(error) = std::fs::create_dir_all(parent) {
                                client::emit_error(
                                    &json!({
                                        "code": "checkpoint/io",
                                        "message": format!("cannot create {}: {error}", parent.display()),
                                    }),
                                    pretty,
                                );
                                return 1;
                            }
                        }
                    }
                    let text = match serde_json::to_string_pretty(&checkpoint) {
                        Ok(text) => text,
                        Err(error) => {
                            client::emit_error(
                                &json!({
                                    "code": "checkpoint/io",
                                    "message": format!("cannot serialize checkpoint: {error}"),
                                }),
                                pretty,
                            );
                            return 1;
                        }
                    };
                    if let Err(error) = std::fs::write(&path, &text) {
                        client::emit_error(
                            &json!({
                                "code": "checkpoint/io",
                                "message": format!("cannot write {}: {error}", path.display()),
                            }),
                            pretty,
                        );
                        return 1;
                    }
                    client::emit(
                        &json!({
                            "ok": true,
                            "out": path.to_string_lossy(),
                            "bytes": text.len(),
                            "rev": checkpoint.get("rev").cloned().unwrap_or(Value::Null),
                        }),
                        pretty,
                    );
                    0
                }
            }
        }
        Command::Restore { file } => {
            let text = match read_restore_text(&file, MAX_CLI_CHECKPOINT_BYTES) {
                Ok(text) => text,
                Err((code, message)) => {
                    client::emit_error(&json!({ "code": code, "message": message }), pretty);
                    return 1;
                }
            };
            if let Err(error) = serde_json::from_str::<Value>(&text) {
                client::emit_error(
                    &json!({
                        "code": "checkpoint/invalid",
                        "message": format!("invalid checkpoint JSON in {}: {error}", file.display()),
                    }),
                    pretty,
                );
                return 1;
            }
            let begin = match session_call(
                &project,
                "restore_begin",
                json!({ "total_bytes": text.len() }),
                pretty,
            ) {
                Ok(value) => value,
                Err(code) => return code,
            };
            let Some(upload_id) = begin
                .get("upload_id")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                client::emit_error(
                    &json!({
                        "code": "protocol/invalid-response",
                        "message": "restore_begin response is missing `upload_id`",
                    }),
                    pretty,
                );
                return 1;
            };
            for chunk in split_restore_chunks(&text, CLI_RESTORE_CHUNK_BYTES) {
                if let Err(code) = session_call(
                    &project,
                    "restore_chunk",
                    json!({ "upload_id": upload_id, "data": chunk }),
                    pretty,
                ) {
                    // Best-effort cleanup of the partial upload on the session.
                    let _ =
                        client::rpc(&project, "restore_abort", json!({ "upload_id": upload_id }));
                    return code;
                }
            }
            match session_call(
                &project,
                "restore_commit",
                json!({ "upload_id": upload_id }),
                pretty,
            ) {
                Ok(payload) => {
                    client::emit(&merge_ok(payload), pretty);
                    0
                }
                Err(code) => code,
            }
        }
        Command::Explain { code } => match docs::explain_json(&code) {
            Some(rule) => {
                if json_mode {
                    project::emit(&rule, pretty);
                } else {
                    println!(
                        "{} — {}",
                        rule["code"].as_str().unwrap_or(""),
                        rule["title"].as_str().unwrap_or("")
                    );
                    println!("\nCause:\n  {}", rule["cause"].as_str().unwrap_or(""));
                    println!("\nFix:\n  {}", rule["fix"].as_str().unwrap_or(""));
                    println!(
                        "\nExample:\n  {}",
                        rule["example"].as_str().unwrap_or("").replace('\n', "\n  ")
                    );
                    println!("\nDocs: {}", rule["docs"].as_str().unwrap_or(""));
                }
                0
            }
            None => {
                client::emit_error(
                    &json!({
                        "code": "explain/unknown",
                        "message": format!("unknown error code `{code}`; spec codes look like TREL-SPEC-0142 and can be listed with `trel explain --json TREL-SPEC-0001`"),
                    }),
                    pretty,
                );
                1
            }
        },
        Command::Catalog { topic } => match docs::catalog(topic.as_deref()) {
            Ok(value) => {
                client::emit(&value, true);
                0
            }
            Err(message) => {
                client::emit_error(
                    &json!({ "code": "catalog/unknown", "message": message }),
                    pretty,
                );
                1
            }
        },
        Command::Docs { command } => match command {
            DocsCmd::Query { term } => {
                client::emit(&docs::docs_query(&term), pretty);
                0
            }
        },
    }
}

/// Validates `trel preview --theme`: `light`, `dark` and `auto` are supported.
fn normalize_theme_flag(theme: Option<&str>) -> Result<Option<String>, String> {
    match theme {
        None => Ok(None),
        Some("light") => Ok(Some("light".to_string())),
        Some("dark") => Ok(Some("dark".to_string())),
        Some("auto") => Ok(Some("auto".to_string())),
        Some(other) => Err(format!(
            "unsupported preview theme `{other}`: expected `light`, `dark` or `auto`"
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ThemeSource {
    Builtin,
    Project(String),
    File(PathBuf),
}

/// `--theme-file` wins over the project's `app.theme`, which wins over built-in tokens.
fn select_theme_source(project_theme: Option<String>, theme_file: Option<&Path>) -> ThemeSource {
    match (theme_file, project_theme) {
        (Some(path), _) => ThemeSource::File(path.to_path_buf()),
        (None, Some(relative)) => ThemeSource::Project(relative),
        (None, None) => ThemeSource::Builtin,
    }
}

fn load_project_theme_path(project: &Path) -> Result<Option<String>, String> {
    let app_path = project.join("app.toml");
    let source = std::fs::read_to_string(&app_path)
        .map_err(|error| format!("cannot read {}: {error}", app_path.display()))?;
    let spec = trel_spec::parse_str(&source, &app_path.display().to_string()).map_err(|diags| {
        diags
            .iter()
            .map(|diag| {
                format!(
                    "[{}] {} at {}#{}",
                    diag.code, diag.message, diag.location.file, diag.location.pointer
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    Ok(spec.app.theme)
}

/// Loads the token set selected by `--theme-file` or `app.theme` (if any). Returns
/// `None` for the built-in light tokens. `--theme dark` activates the dark token block
/// on top of the selected light tokens; `--theme auto` emits both sets plus a
/// `prefers-color-scheme` media query. Both the light and dark sets come from the
/// loaded theme (custom `[dark.*]` tokens, or the built-in dark fallback).
///
/// `--theme-file` follows the same project-relative `.toml` path rules as
/// `app.theme` (`trel_spec::load_theme_file`): absolute paths, drive/scheme
/// prefixes, backslashes, `.`/`..` components, non-`.toml` files and symlink
/// escapes outside the project are rejected.
fn load_preview_theme(
    project: &Path,
    theme_file: Option<&Path>,
    theme_flag: Option<&str>,
) -> Result<Option<trel_theme::Theme>, String> {
    normalize_theme_flag(theme_flag)?;
    let project_theme = if theme_file.is_some() {
        None
    } else {
        load_project_theme_path(project)?
    };
    match select_theme_source(project_theme, theme_file) {
        ThemeSource::Builtin => Ok(None),
        ThemeSource::Project(relative) => trel_spec::load_theme_file(project, &relative).map(Some),
        ThemeSource::File(path) => {
            let relative = path.to_str().ok_or_else(|| {
                format!(
                    "theme path `{}` must be valid UTF-8 and project-relative",
                    path.display()
                )
            })?;
            trel_spec::load_theme_file(project, relative).map(Some)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_preview(
    project: &Path,
    out: Option<PathBuf>,
    open: bool,
    serve: bool,
    port: u16,
    pretty: bool,
    theme: Option<String>,
    theme_file: Option<PathBuf>,
    rtl: bool,
    lang: Option<String>,
    submit_on_enter: bool,
) -> i32 {
    let direction = if rtl { Some("rtl".to_string()) } else { None };
    // Built-in theme names passed to `--theme` (for example `zinc` or
    // `geist-dark`) select both the token set and the light/dark mode. `light`,
    // `dark` and `auto` remain color-mode flags that combine with `app.theme`.
    let builtin_theme = match theme.as_deref() {
        None | Some("light") | Some("dark") | Some("auto") => None,
        Some(name) => trel_theme::Theme::builtin(name).map(|tokens| {
            let mode = match name {
                "geist-dark" => "dark",
                n if n.ends_with("-dark") => "dark",
                _ => "light",
            };
            (mode.to_string(), tokens)
        }),
    };
    let (theme_flag, theme_tokens) = if let Some((mode, tokens)) = builtin_theme {
        (Some(mode), Some(tokens))
    } else {
        let theme_flag = match normalize_theme_flag(theme.as_deref()) {
            Ok(flag) => flag,
            Err(message) => {
                client::emit_error(
                    &json!({ "code": "preview/theme", "message": message }),
                    pretty,
                );
                return 1;
            }
        };
        let theme_tokens =
            match load_preview_theme(project, theme_file.as_deref(), theme_flag.as_deref()) {
                Ok(tokens) => tokens,
                Err(message) => {
                    client::emit_error(
                        &json!({ "code": "preview/theme", "message": message }),
                        pretty,
                    );
                    return 1;
                }
            };
        (theme_flag, theme_tokens)
    };
    if serve {
        return serve_preview(
            project,
            port,
            open,
            pretty,
            theme_flag,
            theme_tokens,
            direction,
            lang,
            submit_on_enter,
        );
    }
    let snapshot = match session_call(project, "snapshot", json!({}), pretty) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let tree: trel_core::SemanticTree = match serde_json::from_value(snapshot) {
        Ok(tree) => tree,
        Err(error) => {
            client::emit_error(
                &json!({
                    "code": "preview/invalid-tree",
                    "message": format!("the session did not return a valid semantic tree: {error}"),
                }),
                pretty,
            );
            return 1;
        }
    };
    let options = trel_render_html::RenderOptions {
        theme: theme_flag,
        theme_tokens,
        direction,
        lang,
        submit_on_enter,
        ..trel_render_html::RenderOptions::default()
    };
    let html = trel_render_html::render_document(&tree, &options);
    let out_path = out.unwrap_or_else(|| project.join(".trel").join("preview.html"));
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    if let Err(error) = std::fs::write(&out_path, &html) {
        eprintln!("error: cannot write {}: {error}", out_path.display());
        return 1;
    }
    if open {
        if let Err(error) = open_in_browser(&out_path) {
            eprintln!("warning: could not open the browser automatically: {error}");
        }
    }
    let rows = tree
        .flatten()
        .iter()
        .filter(|(node, _)| node.role == trel_core::Role::Row)
        .count();
    let dialog_open = tree
        .flatten()
        .iter()
        .any(|(node, _)| node.role == trel_core::Role::Dialog);
    client::emit(
        &json!({
            "ok": true,
            "out": out_path.to_string_lossy(),
            "bytes": html.len(),
            "rows": rows,
            "dialog_open": dialog_open,
        }),
        pretty,
    );
    0
}

fn open_in_browser(path: &Path) -> std::io::Result<()> {
    let absolute = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    open_target(&absolute.to_string_lossy())
}

fn open_url(url: &str) -> std::io::Result<()> {
    open_target(url)
}

fn open_target(target: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(target)
            .status()
            .map(|_| ())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(target)
            .status()
            .map(|_| ())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(target)
            .status()
            .map(|_| ())
    }
}

const MAX_PREVIEW_BODY: usize = 256 * 1024;

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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

/// Exact `Host` header allowlist match (case-insensitive); the header is mandatory.
fn host_allowed(host: &str, allowed: &[String]) -> bool {
    allowed
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(host))
}

fn host_header_allowed(host: Option<&str>, allowed: &[String]) -> bool {
    host.map(|value| host_allowed(value, allowed))
        .unwrap_or(false)
}

/// Same-origin check: `Origin` is optional, but when present it must be `http://<allowed host>`.
fn origin_allowed(origin: &str, allowed: &[String]) -> bool {
    allowed
        .iter()
        .any(|host| format!("http://{host}").eq_ignore_ascii_case(origin))
}

fn origin_header_allowed(origin: Option<&str>, allowed: &[String]) -> bool {
    match origin {
        Some(value) => origin_allowed(value, allowed),
        None => true,
    }
}

/// Splits the request line and headers of an HTTP/1.1 request head. Header names are
/// lowercased and values trimmed; malformed header lines without `:` are ignored.
fn parse_request_head(
    header_text: &str,
) -> (String, String, std::collections::HashMap<String, String>) {
    let mut lines = header_text.split("\r\n");
    let mut parts = lines.next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut headers = std::collections::HashMap::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    (method, path, headers)
}

fn request_content_length(headers: &std::collections::HashMap<String, String>) -> usize {
    headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0)
}

/// `POST /action` requires `Content-Type: application/json` (parameters such as charset allowed).
fn content_type_is_json(value: &str) -> bool {
    value
        .split(';')
        .next()
        .map(str::trim)
        .map(|media| media.eq_ignore_ascii_case("application/json"))
        .unwrap_or(false)
}

/// Extracts the `act` RPC parameters from a parsed action request body.
fn action_request_params(request: &Value) -> Map<String, Value> {
    let node = request.get("node").and_then(|v| v.as_str()).unwrap_or("");
    let action = request.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let mut params = Map::new();
    params.insert("node".into(), json!(node));
    params.insert("action".into(), json!(action));
    if let Some(arg) = request.get("arg").and_then(|v| v.as_str()) {
        params.insert("arg".into(), json!(arg));
    }
    params
}
fn render_live_html(
    project: &Path,
    token: &str,
    theme: &Option<String>,
    theme_tokens: &Option<trel_theme::Theme>,
    direction: &Option<String>,
    lang: &Option<String>,
    submit_on_enter: bool,
) -> Result<String, String> {
    let snapshot = match client::rpc(project, "snapshot", json!({})) {
        Ok(value) => value,
        Err(client::RpcError::Transport(message)) => return Err(message),
        Err(client::RpcError::Structured(error)) => {
            return Err(error
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("session error")
                .to_string())
        }
    };
    let tree: trel_core::SemanticTree =
        serde_json::from_value(snapshot).map_err(|e| format!("invalid semantic tree: {e}"))?;
    let options = trel_render_html::RenderOptions {
        status: "Live session".into(),
        footer_left: "Trel · interactive preview".into(),
        footer_right: "Trel Zinc · click, type, sort — actions drive the live session".into(),
        interactive: true,
        preview_token: Some(token.to_string()),
        theme: theme.clone(),
        theme_tokens: theme_tokens.clone(),
        direction: direction.clone(),
        lang: lang.clone(),
        submit_on_enter,
        ..trel_render_html::RenderOptions::default()
    };
    Ok(trel_render_html::render_document(&tree, &options))
}

fn http_respond(
    stream: &mut std::net::TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    use std::io::Write;
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

fn preview_error_value(code: &str, message: &str) -> Value {
    json!({ "ok": false, "error": { "code": code, "message": message } })
}

fn action_response_value(ok: bool, payload: Value, html: Option<String>) -> Value {
    if ok {
        json!({
            "ok": true,
            "result": payload.get("result").cloned().unwrap_or(Value::Null),
            "observation": payload.get("observation").cloned().unwrap_or(Value::Null),
            "html": html,
        })
    } else {
        json!({ "ok": false, "error": payload, "html": html })
    }
}

fn preview_json_error(
    stream: &mut std::net::TcpStream,
    status: &str,
    code: &str,
    message: &str,
) -> std::io::Result<()> {
    let response = preview_error_value(code, message);
    http_respond(
        stream,
        status,
        "application/json; charset=utf-8",
        response.to_string().as_bytes(),
    )
}

#[allow(clippy::too_many_arguments)]
fn serve_preview(
    project: &Path,
    port: u16,
    open: bool,
    pretty: bool,
    theme: Option<String>,
    theme_tokens: Option<trel_theme::Theme>,
    direction: Option<String>,
    lang: Option<String>,
    submit_on_enter: bool,
) -> i32 {
    let addr = format!("127.0.0.1:{port}");
    let listener = match std::net::TcpListener::bind(&addr) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("error: cannot bind {addr}: {error}");
            return 1;
        }
    };
    let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let url = format!("http://127.0.0.1:{bound_port}/");
    let token = client::random_hex(24);
    client::emit(
        &json!({
            "ok": true,
            "interactive": true,
            "url": url,
            "hint": "serving the live session on loopback; actions require the page's per-process token and same-origin requests; press Ctrl+C to stop (the session keeps running)",
        }),
        pretty,
    );
    if open {
        if let Err(error) = open_url(&url) {
            eprintln!("warning: could not open the browser automatically: {error}");
        }
    }
    let allowed_hosts = vec![
        format!("127.0.0.1:{bound_port}"),
        format!("localhost:{bound_port}"),
    ];
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let project = project.to_path_buf();
        let token = token.clone();
        let allowed_hosts = allowed_hosts.clone();
        let theme = theme.clone();
        let theme_tokens = theme_tokens.clone();
        let direction = direction.clone();
        let lang = lang.clone();
        std::thread::spawn(move || {
            let _ = handle_preview_connection(
                stream,
                &project,
                &token,
                &allowed_hosts,
                &theme,
                &theme_tokens,
                &direction,
                &lang,
                submit_on_enter,
            );
        });
    }
    0
}

#[allow(clippy::too_many_arguments)]
fn handle_preview_connection(
    mut stream: std::net::TcpStream,
    project: &Path,
    token: &str,
    allowed_hosts: &[String],
    theme: &Option<String>,
    theme_tokens: &Option<trel_theme::Theme>,
    direction: &Option<String>,
    lang: &Option<String>,
    submit_on_enter: bool,
) -> std::io::Result<()> {
    use std::io::Read;
    use std::time::Duration;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 64 * 1024 {
            return Ok(());
        }
    };
    let header_text = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let (method, path, headers) = parse_request_head(&header_text);
    let content_length = request_content_length(&headers);
    if content_length > MAX_PREVIEW_BODY {
        return preview_json_error(
            &mut stream,
            "413 Payload Too Large",
            "preview/too-large",
            "request body exceeds 256 KiB",
        );
    }
    // Reject DNS-rebinding / non-loopback Host headers before touching the session.
    let host = headers.get("host").map(String::as_str);
    if !host_header_allowed(host, allowed_hosts) {
        return preview_json_error(
            &mut stream,
            "403 Forbidden",
            "preview/forbidden-host",
            "preview requests must target the loopback address printed by `trel preview --serve`",
        );
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
        if body.len() > MAX_PREVIEW_BODY {
            return preview_json_error(
                &mut stream,
                "413 Payload Too Large",
                "preview/too-large",
                "request body exceeds 256 KiB",
            );
        }
    }
    body.truncate(content_length);

    let path_only = path.split('?').next().unwrap_or("/");
    match (method.as_str(), path_only) {
        ("GET", "/") => {
            match render_live_html(
                project,
                token,
                theme,
                theme_tokens,
                direction,
                lang,
                submit_on_enter,
            ) {
                Ok(html) => http_respond(
                    &mut stream,
                    "200 OK",
                    "text/html; charset=utf-8",
                    html.as_bytes(),
                ),
                Err(message) => {
                    let page = format!(
                    "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Trel preview offline</title></head><body style=\"font-family:ui-monospace,Menlo,monospace;padding:48px;max-width:720px;margin:0 auto\"><h1 style=\"letter-spacing:-0.03em\">Preview server cannot reach the session</h1><p>{}</p><p>Start a session first: <code>trel run --headless --detach --seed 7</code></p></body></html>",
                    html_escape(&message)
                );
                    http_respond(
                        &mut stream,
                        "503 Service Unavailable",
                        "text/html; charset=utf-8",
                        page.as_bytes(),
                    )
                }
            }
        }
        ("POST", "/action") => {
            let content_type_ok = headers
                .get("content-type")
                .map(|v| content_type_is_json(v))
                .unwrap_or(false);
            if !content_type_ok {
                return preview_json_error(
                    &mut stream,
                    "415 Unsupported Media Type",
                    "preview/unsupported-media-type",
                    "POST /action requires Content-Type: application/json",
                );
            }
            if !origin_header_allowed(headers.get("origin").map(String::as_str), allowed_hosts) {
                return preview_json_error(
                    &mut stream,
                    "403 Forbidden",
                    "preview/forbidden-origin",
                    "cross-origin preview actions are not allowed",
                );
            }
            let provided = headers
                .get("x-trel-preview-token")
                .map(String::as_str)
                .unwrap_or("");
            if !constant_time_eq(provided.as_bytes(), token.as_bytes()) {
                return preview_json_error(
                    &mut stream,
                    "403 Forbidden",
                    "preview/unauthorized",
                    "missing or invalid preview token; reload the page served by `trel preview --serve`",
                );
            }
            let request: Value = match serde_json::from_slice(&body) {
                Ok(value) => value,
                Err(error) => {
                    let response = preview_error_value(
                        "preview/bad-request",
                        &format!("invalid JSON: {error}"),
                    );
                    return http_respond(
                        &mut stream,
                        "400 Bad Request",
                        "application/json; charset=utf-8",
                        response.to_string().as_bytes(),
                    );
                }
            };
            let params = action_request_params(&request);
            let outcome = client::rpc(project, "act", Value::Object(params));
            let (ok, payload) = match outcome {
                Ok(payload) => (true, payload),
                Err(client::RpcError::Structured(error)) => (false, error),
                Err(client::RpcError::Transport(message)) => (
                    false,
                    json!({ "code": "preview/session", "message": message }),
                ),
            };
            let html = render_live_html(
                project,
                token,
                theme,
                theme_tokens,
                direction,
                lang,
                submit_on_enter,
            )
            .ok();
            let response = action_response_value(ok, payload, html);
            http_respond(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                response.to_string().as_bytes(),
            )
        }
        ("GET", "/favicon.ico") => http_respond(&mut stream, "204 No Content", "image/x-icon", b""),
        _ => http_respond(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"not found",
        ),
    }
}

struct DemoPlayOptions<'a> {
    script: &'a Path,
    out: Option<&'a Path>,
    width: Option<u32>,
    height: Option<u32>,
    fps: Option<u32>,
    png_frames: bool,
    release: bool,
}

fn cmd_demo_play(project: &Path, options: DemoPlayOptions<'_>) -> i32 {
    let DemoPlayOptions {
        script,
        out,
        width,
        height,
        fps,
        png_frames,
        release,
    } = options;
    let script = if script.is_absolute() {
        script.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(script))
            .unwrap_or_else(|_| script.to_path_buf())
    };
    let text = match std::fs::read_to_string(&script) {
        Ok(text) => text,
        Err(error) => {
            eprintln!(
                "error: cannot read demo script {}: {error}",
                script.display()
            );
            return 1;
        }
    };
    let value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("error: invalid demo script {}: {error}", script.display());
            return 1;
        }
    };
    let package = match value.get("package").and_then(Value::as_str) {
        Some(package) => package.to_string(),
        None => match value.get("app").and_then(Value::as_str) {
            Some("erp") => "erp-app".to_string(),
            Some("dashboard") => "dashboard-app".to_string(),
            Some(other) => {
                eprintln!(
                    "error: unsupported demo app `{other}` (expected erp or dashboard, or set `package`)"
                );
                return 1;
            }
            None => {
                eprintln!("error: demo script must declare `app` or `package`");
                return 1;
            }
        },
    };
    let mut dir = if project.join("Cargo.toml").is_file() {
        project.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd,
            Err(error) => {
                eprintln!("error: cannot resolve current directory: {error}");
                return 1;
            }
        }
    };
    while !dir.join("Cargo.toml").is_file() {
        let Some(parent) = dir.parent() else {
            break;
        };
        dir = parent.to_path_buf();
    }
    let mut command = std::process::Command::new("cargo");
    command.current_dir(&dir);
    command.arg("run").arg("-p").arg(&package).arg("--locked");
    if release {
        command.arg("--release");
    }
    command.arg("--").arg("--demo-play").arg(&script);
    if let Some(out) = out {
        let out = if out.is_absolute() {
            out.to_path_buf()
        } else {
            match std::env::current_dir() {
                Ok(cwd) => cwd.join(out),
                Err(_) => out.to_path_buf(),
            }
        };
        command.arg("--out").arg(out);
    }
    if let Some(width) = width {
        command.arg("--width").arg(width.to_string());
    }
    if let Some(height) = height {
        command.arg("--height").arg(height.to_string());
    }
    if let Some(fps) = fps {
        command.arg("--fps").arg(fps.to_string());
    }
    if png_frames {
        command.arg("--png-frames");
    }
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("error: failed to run `cargo run -p {package}`: {error}");
            1
        }
    }
}

fn merge_ok(payload: Value) -> Value {
    match payload {
        Value::Object(map) => {
            let mut out = Map::new();
            out.insert("ok".into(), Value::Bool(true));
            for (k, v) in map {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        other => other,
    }
}

fn session_call(project: &Path, method: &str, params: Value, pretty: bool) -> Result<Value, i32> {
    match client::rpc(project, method, params) {
        Ok(value) => Ok(value),
        Err(client::RpcError::Transport(message)) => {
            eprintln!("error: {message}");
            Err(1)
        }
        Err(client::RpcError::Structured(error)) => {
            client::emit_error(&error, pretty);
            Err(1)
        }
    }
}

#[cfg(test)]
mod preview_security_tests {
    use super::{
        action_request_params, constant_time_eq, content_type_is_json, host_allowed,
        host_header_allowed, html_escape, origin_allowed, origin_header_allowed,
        parse_request_head, request_content_length,
    };
    use serde_json::json;
    use std::collections::HashMap;

    fn allowed_hosts() -> Vec<String> {
        vec!["127.0.0.1:4173".to_string(), "localhost:4173".to_string()]
    }

    fn allowed() -> Vec<String> {
        allowed_hosts()
    }

    #[test]
    fn preview_rejects_foreign_hosts_origins_and_bad_tokens() {
        let allowed = allowed();
        assert!(host_allowed("127.0.0.1:4173", &allowed));
        assert!(host_allowed("LOCALHOST:4173", &allowed));
        assert!(!host_allowed("evil.example:4173", &allowed));
        assert!(!host_allowed("127.0.0.1:9999", &allowed));
        assert!(host_header_allowed(Some("localhost:4173"), &allowed));
        assert!(!host_header_allowed(None, &allowed));
        assert!(!host_header_allowed(Some(""), &allowed));
        assert!(origin_allowed("http://127.0.0.1:4173", &allowed));
        assert!(!origin_allowed("http://evil.example", &allowed));
        assert!(!origin_allowed("https://127.0.0.1:4173", &allowed));
        assert!(origin_header_allowed(None, &allowed));
        assert!(origin_header_allowed(
            Some("http://localhost:4173"),
            &allowed
        ));
        assert!(!origin_header_allowed(Some("null"), &allowed));
        assert!(!origin_header_allowed(
            Some("http://127.0.0.1:4173.evil.example"),
            &allowed
        ));
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secrex"));
        assert!(!constant_time_eq(b"secret", b"secre"));
        assert!(!constant_time_eq(b"", b"x"));
    }

    #[test]
    fn preview_requires_exact_json_media_type() {
        assert!(content_type_is_json("application/json"));
        assert!(content_type_is_json("Application/JSON; charset=utf-8"));
        assert!(content_type_is_json(" application/json ; charset=utf-8 "));
        assert!(!content_type_is_json("application/jsonp"));
        assert!(!content_type_is_json("application/json-patch+json"));
        assert!(!content_type_is_json("text/plain"));
        assert!(!content_type_is_json(""));
        assert!(!content_type_is_json("text/plain; application/json"));
    }

    #[test]
    fn preview_action_request_params_extract_strings_only() {
        let params = action_request_params(&json!({
            "node": "dialog.Form/title",
            "action": "set-text",
            "arg": "Buy milk"
        }));
        assert_eq!(params.get("node"), Some(&json!("dialog.Form/title")));
        assert_eq!(params.get("action"), Some(&json!("set-text")));
        assert_eq!(params.get("arg"), Some(&json!("Buy milk")));

        let minimal = action_request_params(&json!({ "node": "button/inc", "action": "click" }));
        assert_eq!(minimal.get("node"), Some(&json!("button/inc")));
        assert_eq!(minimal.get("action"), Some(&json!("click")));
        assert!(!minimal.contains_key("arg"));

        let invalid = action_request_params(&json!({ "node": 42, "action": null, "arg": ["x"] }));
        assert_eq!(invalid.get("node"), Some(&json!("")));
        assert_eq!(invalid.get("action"), Some(&json!("")));
        assert!(!invalid.contains_key("arg"));

        let empty = action_request_params(&json!({ "arg": "" }));
        assert_eq!(empty.get("arg"), Some(&json!("")));
    }

    #[test]
    fn host_allowlist_rejects_malformed_and_suffixed_hosts() {
        let allowed = allowed_hosts();
        for host in [
            "",
            "localhost",
            "localhost:41730",
            "localhost:4173:extra",
            "localhost:4173/",
            "http://localhost:4173",
            "localhost:4173, evil.example:4173",
            "localhost:4173 ",
            " localhost:4173",
            "127.0.0.1:4173.evil.example",
            "[::1]:4173",
        ] {
            assert!(!host_allowed(host, &allowed), "host `{host}` must fail");
        }
        assert!(host_allowed("LocalHost:4173", &allowed));
        assert!(!host_allowed("localhost:4173", &[]));
    }

    #[test]
    fn origin_allowlist_is_strict_about_scheme_port_and_full_value() {
        let allowed = allowed_hosts();
        for origin in [
            "",
            "null",
            "http://localhost:4173/",
            "http://localhost:4173/action",
            "http://localhost:4173 ",
            "http://localhost:4173\r\nX-Injected: 1",
            "http://localhost:9999",
            "http://localhost",
            "https://localhost:4173",
            "http://evil.example@localhost:4173",
            "http://localhost:4173@evil.example",
            "http://localhost:4173, http://evil.example",
            "ws://localhost:4173",
        ] {
            assert!(
                !origin_allowed(origin, &allowed),
                "origin `{origin}` must fail"
            );
        }
        // The existing check is an ASCII case-insensitive full-string comparison.
        assert!(origin_allowed("HTTP://LOCALHOST:4173", &allowed));
        assert!(!origin_allowed("http://127.0.0.1:4173", &[]));
    }

    #[test]
    fn constant_time_eq_handles_empty_lengths_and_non_ascii_bytes() {
        assert!(constant_time_eq(b"", b""));
        assert!(!constant_time_eq(b"", b"a"));
        assert!(constant_time_eq("tökén".as_bytes(), "tökén".as_bytes()));
        assert!(!constant_time_eq("tökén".as_bytes(), "token".as_bytes()));
        assert!(!constant_time_eq(b"a\0b", b"a\0c"));
        assert!(constant_time_eq(b"\0\0", b"\0\0"));
        assert!(!constant_time_eq(b"\0", b"\0\0"));
    }

    #[test]
    fn html_escape_covers_text_and_quote_breakers() {
        assert_eq!(
            html_escape(r#"<script>alert("x" & 'y')</script>"#),
            "&lt;script&gt;alert(&quot;x&quot; &amp; 'y')&lt;/script&gt;"
        );
        assert_eq!(html_escape(""), "");
        assert_eq!(
            html_escape("line1\nline2\t<&>\"\0"),
            "line1\nline2\t&lt;&amp;&gt;&quot;\0"
        );
        // Existing escaping is sufficient for HTML text interpolation; apostrophes are
        // only emitted inside double-quoted attributes (or as text) in the preview shell.
        assert!(!html_escape(r#""><img src=x onerror=alert(1)>"#).contains("\""));
    }

    #[test]
    fn parse_request_head_handles_malformed_duplicate_and_unusual_headers() {
        let (method, path, headers) = parse_request_head(
            "POST /action?x=1 HTTP/1.1\r\n\
             Host: evil.example:4173\r\n\
             HOST : localhost:4173 \r\n\
             Content-Type: Application/JSON; charset=utf-8\r\n\
             Content-Length: 12\r\n\
             X-Trel-Preview-Token: secret\r\n\
             Malformed line without colon\r\n\
             : empty-name\r\n\
             X-Empty:\r\n\
             X-Colon: a:b:c\r\n\
             ",
        );
        assert_eq!(method, "POST");
        assert_eq!(path, "/action?x=1");
        assert_eq!(
            headers.get("host").map(String::as_str),
            Some("localhost:4173")
        );
        assert_eq!(
            headers.get("content-type").map(String::as_str),
            Some("Application/JSON; charset=utf-8")
        );
        assert_eq!(
            headers.get("content-length").map(String::as_str),
            Some("12")
        );
        assert_eq!(
            headers.get("x-trel-preview-token").map(String::as_str),
            Some("secret")
        );
        assert_eq!(headers.get("x-empty").map(String::as_str), Some(""));
        assert_eq!(headers.get("x-colon").map(String::as_str), Some("a:b:c"));
        assert!(!headers.contains_key("malformed line without colon"));
        // Preserves the existing parser behavior for a malformed empty header name; the
        // server never consults the empty key.
        assert_eq!(headers.get("").map(String::as_str), Some("empty-name"));

        let (method, path, headers) = parse_request_head("");
        assert_eq!(method, "");
        assert_eq!(path, "/");
        assert!(headers.is_empty());

        let (method, path, headers) = parse_request_head("GET / HTTP/1.1\nHost: localhost:4173");
        assert_eq!(method, "GET");
        assert_eq!(path, "/");
        assert!(headers.is_empty());

        let (method, path, _) = parse_request_head("GET\r\n");
        assert_eq!(method, "GET");
        assert_eq!(path, "/");
    }

    #[test]
    fn content_length_and_content_type_edges() {
        let mut headers = HashMap::new();
        assert_eq!(request_content_length(&headers), 0);
        for (raw, expected) in [
            ("0", 0),
            ("1", 1),
            ("12", 12),
            ("+12", 12),
            ("-1", 0),
            ("abc", 0),
            ("12 34", 0),
            (" 12", 0),
            ("18446744073709551616", 0),
            ("999999", 999_999),
        ] {
            headers.insert("content-length".to_string(), raw.to_string());
            assert_eq!(request_content_length(&headers), expected, "raw `{raw}`");
        }
        headers.clear();
        headers.insert("content-length".to_string(), " 12 ".to_string());
        assert_eq!(request_content_length(&headers), 0);
        headers.insert("content-length".to_string(), "12".to_string());
        headers.insert("Content-Length".to_string(), "999".to_string());
        // The HTTP parser lowercases header names before calling this helper.
        assert_eq!(request_content_length(&headers), 12);
        headers.insert("content-length".to_string(), "999".to_string());
        assert_eq!(request_content_length(&headers), 999);

        for value in [
            "",
            " ",
            "text/plain",
            "text/html",
            "multipart/form-data",
            "application/x-www-form-urlencoded",
            "application/jsonp",
            "application/json-patch+json",
            "application/json-v2",
            "application/jsonish",
        ] {
            assert!(
                !content_type_is_json(value),
                "content-type `{value}` must be rejected"
            );
        }
        for value in [
            "application/json",
            "Application/JSON",
            "application/json; charset=utf-8",
            "APPLICATION/JSON;charset=utf-8",
        ] {
            assert!(
                content_type_is_json(value),
                "content-type `{value}` must be accepted"
            );
        }
    }
}

fn expect_call(project: &Path, params: Value, json_mode: bool, pretty: bool) -> i32 {
    match client::rpc(project, "expect", params) {
        Ok(_) => {
            if json_mode {
                client::emit(&json!({ "ok": true }), pretty);
            } else {
                println!("ok");
            }
            0
        }
        Err(client::RpcError::Transport(message)) => {
            eprintln!("error: {message}");
            1
        }
        Err(client::RpcError::Structured(error)) => {
            client::emit_error(&error, pretty);
            1
        }
    }
}

#[cfg(test)]
mod theme_tests {
    use super::{load_preview_theme, normalize_theme_flag, select_theme_source, ThemeSource};
    use std::path::{Path, PathBuf};

    fn temp_project(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "trel-cli-theme-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn theme_flag_accepts_light_dark_and_auto() {
        assert_eq!(normalize_theme_flag(None), Ok(None));
        assert_eq!(
            normalize_theme_flag(Some("light")),
            Ok(Some("light".to_string()))
        );
        assert_eq!(
            normalize_theme_flag(Some("dark")),
            Ok(Some("dark".to_string()))
        );
        assert_eq!(
            normalize_theme_flag(Some("auto")),
            Ok(Some("auto".to_string()))
        );
        let error = normalize_theme_flag(Some("solarized")).unwrap_err();
        assert!(error.contains("solarized"));
        assert!(error.contains("auto"));
    }

    #[test]
    fn preview_theme_accepts_auto_and_custom_dark_tokens() {
        let project = temp_project("auto-dark");
        let app = include_str!("../../../examples/tasks/app.toml").replace(
            "theme   = \"design/tokens.toml\"",
            "theme   = \"theme.toml\"",
        );
        std::fs::write(project.join("app.toml"), app).unwrap();
        std::fs::write(
            project.join("theme.toml"),
            "extends = \"light\"\n[color]\ncanvas = \"#FDFDFD\"\n[dark.color]\ncanvas = \"#020202\"\n",
        )
        .unwrap();
        let theme = load_preview_theme(&project, None, Some("auto"))
            .unwrap()
            .expect("project theme must load");
        assert_eq!(theme.get("--bg-canvas"), Some("#FDFDFD"));
        assert_eq!(theme.get_dark("--bg-canvas"), Some("#020202"));
        assert_eq!(
            load_preview_theme(&project, None, Some("auto")).unwrap(),
            Some(theme)
        );
        std::fs::write(
            project.join("theme.toml"),
            "extends = \"light\"\n[dark.color]\ncanvas = \"nope\"\n",
        )
        .unwrap();
        let error = load_preview_theme(&project, None, Some("dark")).unwrap_err();
        assert!(error.contains("/dark/color/canvas"));
        assert!(error.contains("invalid color"));
        let _ = std::fs::remove_dir_all(&project);
    }

    #[test]
    fn theme_file_beats_project_theme_beats_builtin() {
        assert_eq!(
            select_theme_source(
                Some("design/tokens.toml".into()),
                Some(Path::new("night.toml"))
            ),
            ThemeSource::File(PathBuf::from("night.toml"))
        );
        assert_eq!(
            select_theme_source(Some("design/tokens.toml".into()), None),
            ThemeSource::Project("design/tokens.toml".into())
        );
        assert_eq!(select_theme_source(None, None), ThemeSource::Builtin);
    }

    #[test]
    fn preview_loads_project_theme_and_theme_file_override() {
        let project = temp_project("load");
        let app = include_str!("../../../examples/tasks/app.toml").replace(
            "theme   = \"design/tokens.toml\"",
            "theme   = \"themes/custom.toml\"",
        );
        std::fs::write(project.join("app.toml"), app).unwrap();
        std::fs::create_dir_all(project.join("themes")).unwrap();
        std::fs::write(
            project.join("themes/custom.toml"),
            "extends = \"light\"\n[color]\ncanvas = \"#123456\"\n",
        )
        .unwrap();

        let from_project = load_preview_theme(&project, None, None)
            .unwrap()
            .expect("project theme must load");
        assert_eq!(from_project.get("--bg-canvas"), Some("#123456"));

        std::fs::write(
            project.join("themes/override.toml"),
            "extends = \"light\"\n[color]\ncanvas = \"#ABCDEF\"\n",
        )
        .unwrap();
        let from_file = load_preview_theme(
            &project,
            Some(Path::new("themes/override.toml")),
            Some("dark"),
        )
        .unwrap()
        .expect("theme file override must load");
        assert_eq!(from_file.get("--bg-canvas"), Some("#ABCDEF"));

        let error = load_preview_theme(&project, None, Some("solarized")).unwrap_err();
        assert!(error.contains("light") && error.contains("dark"));

        std::fs::write(
            project.join("themes/broken.toml"),
            "extends = \"light\"\n[color]\ncanvas = \"red\"\n",
        )
        .unwrap();
        let error =
            load_preview_theme(&project, Some(Path::new("themes/broken.toml")), None).unwrap_err();
        assert!(error.contains("invalid color"));
        let _ = std::fs::remove_dir_all(&project);
    }

    #[test]
    fn theme_file_uses_same_project_relative_rules_as_app_theme() {
        let project = temp_project("path-rules");
        std::fs::create_dir_all(project.join("themes")).unwrap();
        std::fs::write(
            project.join("app.toml"),
            include_str!("../../../examples/tasks/app.toml").replace(
                "theme   = \"design/tokens.toml\"",
                "theme   = \"themes/custom.toml\"",
            ),
        )
        .unwrap();
        std::fs::write(
            project.join("themes/custom.toml"),
            "extends = \"light\"\n[color]\ncanvas = \"#111111\"\n",
        )
        .unwrap();
        // A project-relative nested path works for --theme-file.
        let theme = load_preview_theme(
            &project,
            Some(Path::new("themes/custom.toml")),
            Some("light"),
        )
        .unwrap()
        .expect("relative theme file must load");
        assert_eq!(theme.get("--bg-canvas"), Some("#111111"));

        let absolute = project.join("themes/custom.toml");
        let bad_paths = [
            PathBuf::from("../outside.toml"),
            PathBuf::from("themes/../themes/custom.toml"),
            PathBuf::from("./themes/custom.toml"),
            PathBuf::from("themes\\custom.toml"),
            PathBuf::from("/etc/trel-theme.toml"),
            PathBuf::from("themes/custom.json"),
            PathBuf::from(""),
            absolute,
        ];
        for path in &bad_paths {
            let error =
                load_preview_theme(&project, Some(path.as_path()), Some("light")).expect_err(
                    &format!("--theme-file `{}` must be rejected", path.display()),
                );
            assert!(
                error.contains("theme path")
                    || error.contains("relative")
                    || error.contains("separators"),
                "unexpected error for `{}`: {error}",
                path.display()
            );
        }
        let _ = std::fs::remove_dir_all(&project);
    }
}

#[cfg(test)]
mod preview_protocol_tests {
    use super::{action_response_value, preview_error_value};
    use serde_json::json;

    #[test]
    fn preview_error_envelope_is_structured() {
        let value = preview_error_value("preview/unauthorized", "missing or invalid preview token");
        assert_eq!(
            value,
            json!({
                "ok": false,
                "error": {
                    "code": "preview/unauthorized",
                    "message": "missing or invalid preview token"
                }
            })
        );
    }

    #[test]
    fn action_response_envelope_preserves_result_observation_and_html() {
        let payload = json!({
            "result": { "ok": true, "effects": [] },
            "observation": { "rows": 2 }
        });
        let value = action_response_value(true, payload, Some("<html>next</html>".to_string()));
        assert_eq!(
            value,
            json!({
                "ok": true,
                "result": { "ok": true, "effects": [] },
                "observation": { "rows": 2 },
                "html": "<html>next</html>"
            })
        );
    }

    #[test]
    fn action_response_envelope_reports_errors_and_missing_html() {
        let error = json!({ "code": "act/unknown-node", "message": "unknown node" });
        let value = action_response_value(false, error.clone(), None);
        assert_eq!(value, json!({ "ok": false, "error": error, "html": null }));
        // A missing html field still serializes explicitly so clients can tell it apart.
        let ok_value = action_response_value(true, json!({}), None);
        assert_eq!(
            ok_value,
            json!({ "ok": true, "result": null, "observation": null, "html": null })
        );
    }
}

#[cfg(test)]
mod restore_tests {
    use super::{read_restore_text, split_restore_chunks};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "trel-restore-{tag}-{}-{nanos}.json",
            std::process::id()
        ))
    }

    #[test]
    fn restore_chunks_reassemble_exactly_across_utf8_boundaries() {
        let text = format!(
            "{{\"title\":\"{}\",\"emoji\":\"🙂🙃\",\"n\":12345}}",
            "任务".repeat(40)
        );
        for limit in [1usize, 2, 3, 4, 5, 7, 16, 64, 1 << 20] {
            let chunks = split_restore_chunks(&text, limit);
            assert!(!chunks.is_empty());
            assert_eq!(chunks.concat(), text, "limit {limit}");
            for chunk in &chunks {
                assert!(!chunk.is_empty());
                // Slicing only at char boundaries keeps every chunk valid UTF-8; only a
                // single multi-byte code point can exceed a tiny byte limit.
                assert!(chunk.len() <= limit.max(4), "limit {limit}");
            }
        }
        assert!(split_restore_chunks("", 16).is_empty());
    }

    #[test]
    fn restore_file_reader_bounds_size_and_reports_io_errors() {
        let path = temp_path("bounded");
        let content = "{\"ok\":true}";
        std::fs::write(&path, content).unwrap();
        assert_eq!(read_restore_text(&path, content.len()).unwrap(), content);
        let (code, message) = read_restore_text(&path, content.len() - 1).unwrap_err();
        assert_eq!(code, "checkpoint/too-large");
        assert!(message.contains("limit"));
        let _ = std::fs::remove_file(&path);

        let missing = temp_path("missing");
        let (code, message) = read_restore_text(&missing, 1024).unwrap_err();
        assert_eq!(code, "checkpoint/io");
        assert!(message.contains("cannot read checkpoint"));
    }
}

#[cfg(test)]
mod run_profile_tests {
    use super::{Cli, Command};
    use clap::Parser;

    fn run_profile(args: &[&str]) -> String {
        let cli = Cli::try_parse_from(args).expect("valid CLI args");
        match cli.command {
            Command::Run { profile, .. } => profile,
            _ => panic!("expected run command"),
        }
    }

    #[test]
    fn run_profile_flag_defaults_to_standard_and_accepts_light() {
        assert_eq!(
            run_profile(&["trel", "run", "--headless", "--detach"]),
            "standard"
        );
        assert_eq!(
            run_profile(&[
                "trel",
                "run",
                "--headless",
                "--detach",
                "--profile",
                "light"
            ]),
            "light"
        );
        assert_eq!(
            run_profile(&[
                "trel",
                "run",
                "--headless",
                "--detach",
                "--profile",
                "standard"
            ]),
            "standard"
        );
        assert!(Cli::try_parse_from([
            "trel",
            "run",
            "--headless",
            "--detach",
            "--profile",
            "fast"
        ])
        .is_err());
    }
}
