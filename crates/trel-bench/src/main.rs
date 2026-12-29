//! `trel-bench`: a dependency-light benchmark suite for Trel.
//!
//! Everything is timed with `std::time::Instant`; there is no criterion or
//! other benchmark harness dependency. Each scenario prints one line with
//! stable `key=value` fields so results can be compared between commits.
//!
//! Run `cargo run -p trel-bench --release -- --help` for options. The GPUI
//! scenario uses `gpui::TestAppContext`'s mock platform (real element layout
//! and draw recording, no GPU surface), so it measures the renderer and layout
//! cost without claiming real GPU frame times.

use std::time::{Duration, Instant};

use gpui::{px, size, TestAppContext, VisualTestContext};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_core::{
    Action, HostEvent, IntentSpec, Node, Risk, Role, SemanticTree, TransitionOutcome, UserError,
};
use trel_render_gpui::{RenderOptions as GpuiRenderOptions, TrelView};
use trel_render_html::{render_document, RenderOptions as HtmlRenderOptions};
use trel_runtime::{Actor, App, AppInit, Ctx, Session};
use trel_theme::Theme;

#[derive(Clone, Debug)]
struct Config {
    rows: usize,
    runtime_iterations: usize,
    streaming_batches: usize,
    batch_tokens: usize,
    large_rows: usize,
    html_rows: usize,
    html_iterations: usize,
    native_items: usize,
    native_frames: usize,
    chat_messages: usize,
    chat_updates: usize,
    only: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            rows: 1200,
            runtime_iterations: 200,
            streaming_batches: 10,
            batch_tokens: 32,
            large_rows: 3000,
            html_rows: 800,
            html_iterations: 8,
            native_items: 400,
            native_frames: 15,
            chat_messages: 1000,
            chat_updates: 50,
            only: None,
        }
    }
}

impl Config {
    fn quick() -> Self {
        Self {
            rows: 300,
            runtime_iterations: 60,
            streaming_batches: 5,
            batch_tokens: 16,
            large_rows: 800,
            html_rows: 150,
            html_iterations: 5,
            native_items: 100,
            native_frames: 5,
            chat_messages: 1000,
            chat_updates: 15,
            only: None,
        }
    }

    fn large() -> Self {
        Self {
            rows: 4000,
            runtime_iterations: 500,
            streaming_batches: 20,
            batch_tokens: 32,
            large_rows: 8000,
            html_rows: 3000,
            html_iterations: 10,
            native_items: 1000,
            native_frames: 20,
            chat_messages: 4000,
            chat_updates: 100,
            only: None,
        }
    }
}

fn parse_args() -> Config {
    let mut config = Config::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--quick" => config = Config::quick(),
            "--large" => config = Config::large(),
            "--rows" => {
                index += 1;
                config.rows = parse_number(&args, index, "--rows");
            }
            "--iterations" => {
                index += 1;
                config.runtime_iterations = parse_number(&args, index, "--iterations");
            }
            "--large-rows" => {
                index += 1;
                config.large_rows = parse_number(&args, index, "--large-rows");
            }
            "--html-rows" => {
                index += 1;
                config.html_rows = parse_number(&args, index, "--html-rows");
            }
            "--html-iterations" => {
                index += 1;
                config.html_iterations = parse_number(&args, index, "--html-iterations");
            }
            "--native-items" => {
                index += 1;
                config.native_items = parse_number(&args, index, "--native-items");
            }
            "--native-frames" => {
                index += 1;
                config.native_frames = parse_number(&args, index, "--native-frames");
            }
            "--chat-messages" => {
                index += 1;
                config.chat_messages = parse_number(&args, index, "--chat-messages");
            }
            "--chat-updates" => {
                index += 1;
                config.chat_updates = parse_number(&args, index, "--chat-updates");
            }
            "--only" => {
                index += 1;
                let value = args
                    .get(index)
                    .unwrap_or_else(|| panic!("--only requires a benchmark name filter"));
                config.only = Some(value.clone());
            }
            other => {
                eprintln!("unknown argument: {other}\n");
                print_help();
                std::process::exit(2);
            }
        }
        index += 1;
    }
    config
}

fn parse_number(args: &[String], index: usize, flag: &str) -> usize {
    let raw = args
        .get(index)
        .unwrap_or_else(|| panic!("{flag} requires an integer value"));
    let value = raw
        .parse::<usize>()
        .unwrap_or_else(|_| panic!("{flag} expects a non-negative integer, got {raw:?}"));
    value.max(1)
}

fn print_help() {
    println!(
        "trel-bench: standard-library benchmarks for Trel\n\n\
         USAGE:\n  cargo run -p trel-bench --release -- [OPTIONS]\n\n\
         PROFILES:\n  --quick   small sizes for CI smoke runs\n  --large   larger sizes for release comparisons\n\n\
         OPTIONS:\n  --rows N               runtime session rows (default 1200)\n  --iterations N         runtime transition iterations (default 200)\n  --large-rows N         rows for large-list diff/observe (default 3000)\n  --html-rows N          rows for HTML render benchmark (default 800)\n  --html-iterations N    HTML render iterations (default 8)\n  --native-items N       GPUI mock-platform list items (default 400)\n  --native-frames N      GPUI mock-platform frames (default 15)\n  --chat-messages N      chat streaming messages (default 1000)\n  --chat-updates N       chat streaming updates (default 50)\n  --only SUBSTRING       run only scenarios whose name contains SUBSTRING\n  -h, --help             show this help\n\n\
         SCENARIOS:\n  startup.session_launch, startup.gpui_context\n  runtime.transition, runtime.streaming_batch\n  large_list.diff_observe\n  html.render, html.render.dark, html.render.gallery\n  native.mock_frame, native.chat_stream"
    );
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Current-process resident set size in KiB (`None` when unavailable).
mod rss {
    #[cfg(target_os = "linux")]
    pub fn current_rss_kb() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb = rest.split_whitespace().next()?.parse::<u64>().ok()?;
                return Some(kb);
            }
        }
        None
    }

    #[cfg(target_os = "macos")]
    pub fn current_rss_kb() -> Option<u64> {
        mach::current_rss_kb().or_else(ps_fallback)
    }

    #[cfg(target_os = "macos")]
    fn ps_fallback() -> Option<u64> {
        let output = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        String::from_utf8(output.stdout).ok()?.trim().parse().ok()
    }

    #[cfg(target_os = "macos")]
    mod mach {
        type KernReturn = i32;
        type MachPort = u32;
        type NaturalT = u32;

        #[repr(C)]
        struct MachTaskBasicInfo {
            virtual_size: u64,
            resident_size: u64,
            resident_size_max: u64,
            user_time: [u32; 2],
            system_time: [u32; 2],
            policy: i32,
            suspend_count: i32,
        }

        const MACH_TASK_BASIC_INFO: u32 = 20;

        extern "C" {
            static mach_task_self_: MachPort;
            fn task_info(
                target_task: MachPort,
                flavor: u32,
                task_info_out: *mut MachTaskBasicInfo,
                task_info_count: *mut u32,
            ) -> KernReturn;
        }

        pub fn current_rss_kb() -> Option<u64> {
            let mut info = std::mem::MaybeUninit::<MachTaskBasicInfo>::zeroed();
            let mut count =
                (std::mem::size_of::<MachTaskBasicInfo>() / std::mem::size_of::<NaturalT>()) as u32;
            let kr = unsafe {
                task_info(
                    mach_task_self_,
                    MACH_TASK_BASIC_INFO,
                    info.as_mut_ptr(),
                    &mut count,
                )
            };
            if kr != 0 {
                return None;
            }
            let info = unsafe { info.assume_init() };
            Some(info.resident_size / 1024)
        }
    }

    #[cfg(windows)]
    pub fn current_rss_kb() -> Option<u64> {
        win::current_rss_kb()
    }

    #[cfg(windows)]
    mod win {
        use std::ffi::c_void;

        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
        }

        #[link(name = "psapi")]
        extern "system" {
            fn GetProcessMemoryInfo(
                process: *mut c_void,
                counters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }

        pub fn current_rss_kb() -> Option<u64> {
            let mut counters = ProcessMemoryCounters {
                cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
                page_fault_count: 0,
                peak_working_set_size: 0,
                working_set_size: 0,
                quota_peak_paged_pool_usage: 0,
                quota_paged_pool_usage: 0,
                quota_peak_non_paged_pool_usage: 0,
                quota_non_paged_pool_usage: 0,
                pagefile_usage: 0,
                peak_pagefile_usage: 0,
            };
            let ok = unsafe {
                GetProcessMemoryInfo(
                    GetCurrentProcess(),
                    &mut counters,
                    std::mem::size_of::<ProcessMemoryCounters>() as u32,
                )
            };
            if ok == 0 {
                return None;
            }
            Some((counters.working_set_size / 1024) as u64)
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    pub fn current_rss_kb() -> Option<u64> {
        None
    }
}

fn format_rss(value: Option<u64>) -> String {
    value.map_or_else(|| "-".to_string(), |kb| kb.to_string())
}

fn format_rss_delta(before: Option<u64>, after: Option<u64>) -> String {
    match (before, after) {
        (Some(before), Some(after)) => (after as i64 - before as i64).to_string(),
        _ => "-".to_string(),
    }
}

fn stats(samples: &[f64]) -> (f64, f64, f64) {
    let total: f64 = samples.iter().sum();
    let min = samples.iter().copied().fold(f64::INFINITY, f64::min);
    let max = samples.iter().copied().fold(0.0_f64, f64::max);
    (total / samples.len() as f64, min, max)
}

fn selected(config: &Config, name: &str) -> bool {
    config
        .only
        .as_deref()
        .is_none_or(|filter| name.contains(filter))
}

// ---------------------------------------------------------------------------
// Runtime benchmark app
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ScaleRow {
    id: u32,
    title: String,
    done: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ScaleApp {
    rows: Vec<ScaleRow>,
    updates: u64,
}

impl ScaleApp {
    fn new(count: usize) -> Self {
        Self {
            rows: (0..count)
                .map(|i| ScaleRow {
                    id: i as u32,
                    title: format!("Row {i}"),
                    done: i % 3 == 0,
                })
                .collect(),
            updates: 0,
        }
    }
}

impl AppInit for ScaleApp {
    fn init(_cx: &mut Ctx) -> Self {
        Self::new(0)
    }
}

impl App for ScaleApp {
    fn name(&self) -> &'static str {
        "Scale"
    }

    fn view(&self) -> SemanticTree {
        let rows: Vec<Node> = self
            .rows
            .iter()
            .map(|row| {
                Node::new(format!("row/{}", row.id), Role::Row, &row.title)
                    .action(Action::Select)
                    .selected(row.done)
                    .children(vec![
                        Node::new(format!("row/{}/title", row.id), Role::Cell, &row.title)
                            .value(row.title.clone()),
                        Node::new(format!("row/{}/done", row.id), Role::Checkbox, "Done")
                            .checked(row.done),
                    ])
            })
            .collect();
        let table = Node::new("table", Role::Table, "Rows").children(rows);
        SemanticTree::new(Node::new("app", Role::Window, "Scale").children(vec![
            Node::new("screen", Role::Screen, "Rows").children(vec![table]),
        ]))
    }

    fn describe(&self) -> Value {
        json!({
            "screen": "Scale",
            "state": { "rows": self.rows.len(), "updates": self.updates }
        })
    }

    fn state(&self) -> Value {
        json!({ "scale": { "rows": self.rows, "updates": self.updates } })
    }

    fn snapshot(&self) -> Value {
        serde_json::to_value(self).unwrap()
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|e| UserError::internal(format!("restore failed: {e}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![
            IntentSpec::new("update_row", "Update row", "Update one row title.")
                .schema(json!({
                    "type": "object",
                    "properties": {
                        "index": { "type": "integer", "minimum": 0 },
                        "title": { "type": "string", "minLength": 1 }
                    },
                    "required": ["index", "title"],
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .undoable(true),
            IntentSpec::new(
                "append_token",
                "Append token",
                "Append a streaming token to a row title.",
            )
            .schema(json!({
                "type": "object",
                "properties": {
                    "index": { "type": "integer", "minimum": 0 },
                    "token": { "type": "string", "minLength": 1 }
                },
                "required": ["index", "token"],
                "additionalProperties": false
            }))
            .risk(Risk::Write)
            .undoable(true),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        match intent {
            "update_row" => {
                let index = input["index"].as_u64().unwrap_or(0) as usize;
                let title = input["title"].as_str().unwrap_or_default().to_string();
                let Some(row) = self.rows.get_mut(index) else {
                    return Err(UserError::not_found(format!("row {index} not found")));
                };
                row.title = title;
                row.done = !row.done;
                self.updates += 1;
                Ok(TransitionOutcome::ok(json!({ "updates": self.updates })).undoable(true))
            }
            "append_token" => {
                let index = input["index"].as_u64().unwrap_or(0) as usize;
                let token = input["token"].as_str().unwrap_or_default();
                let Some(row) = self.rows.get_mut(index) else {
                    return Err(UserError::not_found(format!("row {index} not found")));
                };
                row.title.push_str(token);
                self.updates += 1;
                Ok(TransitionOutcome::ok(json!({ "updates": self.updates })).undoable(true))
            }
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
        Err(UserError::action_not_allowed(node, action, &[]))
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }
}

fn scale_session(rows: usize) -> Session<ScaleApp> {
    Session::launch_as(7, Actor::test(), move |_| ScaleApp::new(rows))
}

fn bench_startup(config: &Config) {
    if selected(config, "startup.session_launch") {
        let runs = config.runtime_iterations.clamp(3, 20);
        let mut samples = Vec::with_capacity(runs);
        let mut node_count = 0;
        for _ in 0..runs {
            let started = Instant::now();
            let session = scale_session(config.rows);
            samples.push(ms(started.elapsed()));
            node_count = session.tree().flatten().len();
        }
        let (avg, min, max) = stats(&samples);
        println!(
            "startup.session_launch rows={} nodes={} runs={} avg_ms={avg:.3} min_ms={min:.3} max_ms={max:.3}",
            config.rows, node_count, runs
        );
    }
}

fn bench_runtime(config: &Config) {
    if selected(config, "runtime.transition") || selected(config, "runtime.streaming_batch") {
        let mut session = scale_session(config.rows);
        // Warm up code paths and stdout-independent state.
        for i in 0..3 {
            session
                .invoke(
                    "update_row",
                    json!({ "index": i % config.rows, "title": format!("Warm {i}") }),
                )
                .unwrap();
        }

        if selected(config, "runtime.transition") {
            let mut samples = Vec::with_capacity(config.runtime_iterations);
            let started = Instant::now();
            for i in 0..config.runtime_iterations {
                let call_started = Instant::now();
                session
                    .invoke(
                        "update_row",
                        json!({
                            "index": (i * 97) % config.rows,
                            "title": format!("Updated {i}")
                        }),
                    )
                    .unwrap();
                samples.push(ms(call_started.elapsed()));
            }
            let total = ms(started.elapsed());
            let (avg, min, max) = stats(&samples);
            let ops = config.runtime_iterations as f64 / (total / 1000.0);
            println!(
                "runtime.transition rows={} iterations={} total_ms={total:.2} avg_ms={avg:.3} min_ms={min:.3} max_ms={max:.3} transitions_per_sec={ops:.1}",
                config.rows, config.runtime_iterations
            );
        }

        if selected(config, "runtime.streaming_batch") {
            let mut samples = Vec::with_capacity(config.streaming_batches);
            let total_tokens = config.streaming_batches * config.batch_tokens;
            let started = Instant::now();
            for batch in 0..config.streaming_batches {
                let batch_started = Instant::now();
                for token in 0..config.batch_tokens {
                    let step = batch * config.batch_tokens + token;
                    session
                        .invoke(
                            "append_token",
                            json!({
                                "index": (step * 17) % config.rows,
                                "token": format!(" t{step}")
                            }),
                        )
                        .unwrap();
                }
                samples.push(ms(batch_started.elapsed()));
            }
            let total = ms(started.elapsed());
            let (avg, min, max) = stats(&samples);
            let tokens_per_sec = total_tokens as f64 / (total / 1000.0);
            println!(
                "runtime.streaming_batch rows={} batches={} tokens_per_batch={} tokens={total_tokens} total_ms={total:.2} batch_avg_ms={avg:.3} batch_min_ms={min:.3} batch_max_ms={max:.3} tokens_per_sec={tokens_per_sec:.1}",
                config.rows, config.streaming_batches, config.batch_tokens
            );
        }
    }
}

fn bench_large_list(config: &Config) {
    if !selected(config, "large_list.diff_observe") {
        return;
    }
    let rows = config.large_rows;
    let launched = Instant::now();
    let mut session = scale_session(rows);
    let launch_ms = ms(launched.elapsed());
    let node_count = session.tree().flatten().len();
    let before = session.tree().clone();

    let update_started = Instant::now();
    session
        .invoke(
            "update_row",
            json!({ "index": rows / 2, "title": "Renamed middle row" }),
        )
        .unwrap();
    let update_ms = ms(update_started.elapsed());
    let after = session.tree().clone();

    let diff_runs = 5;
    let mut diff_samples = Vec::with_capacity(diff_runs);
    for _ in 0..diff_runs {
        let started = Instant::now();
        let delta = trel_runtime::diff::tree_diff(&before, &after);
        std::hint::black_box(delta);
        diff_samples.push(ms(started.elapsed()));
    }
    let (diff_avg, diff_min, diff_max) = stats(&diff_samples);

    let mut observe_prev = Vec::with_capacity(5);
    for _ in 0..5 {
        let started = Instant::now();
        let observed = session.observe(Some(0)).unwrap();
        std::hint::black_box(observed);
        observe_prev.push(ms(started.elapsed()));
    }
    let (observe_avg, observe_min, observe_max) = stats(&observe_prev);

    let started = Instant::now();
    let observed = session.observe(Some(0)).unwrap();
    let changed = observed["changed"].as_array().map(Vec::len).unwrap_or(0);
    let observe_since_zero_first_ms = ms(started.elapsed());

    println!(
        "large_list.diff_observe rows={rows} nodes={node_count} launch_ms={launch_ms:.2} update_ms={update_ms:.3} tree_diff_avg_ms={diff_avg:.3} tree_diff_min_ms={diff_min:.3} tree_diff_max_ms={diff_max:.3} observe_since_zero_avg_ms={observe_avg:.3} observe_since_zero_min_ms={observe_min:.3} observe_since_zero_max_ms={observe_max:.3} observe_since_zero_first_ms={observe_since_zero_first_ms:.3} changed_nodes={changed}"
    );
}

fn html_tree(rows: usize) -> SemanticTree {
    let items: Vec<Node> = (0..rows)
        .map(|i| {
            Node::new(format!("item/{i}"), Role::ListItem, format!("Item {i}"))
                .value(format!("Value {i}"))
                .description(if i % 2 == 0 { "selected" } else { "" })
                .action(Action::Click)
                .child(
                    Node::new(format!("item/{i}/meta"), Role::Text, "Metadata")
                        .value(format!("row-{i}")),
                )
        })
        .collect();
    let tree = SemanticTree::new(
        Node::new("bench/window", Role::Window, "Bench").child(
            Node::new("bench/screen", Role::Screen, "Bench").child(
                Node::new("bench/card", Role::Card, "Rows")
                    .child(Node::new("bench/list", Role::List, "List").children(items)),
            ),
        ),
    );
    debug_assert_eq!(
        tree.root.children[0].children[0].children[0].children.len(),
        rows
    );
    tree
}

fn bench_html(config: &Config) {
    if !selected(config, "html.render") {
        return;
    }
    let tree = html_tree(config.html_rows);
    let iterations = config.html_iterations;

    let mut samples = Vec::with_capacity(iterations);
    let mut bytes = 0;
    let started = Instant::now();
    for _ in 0..iterations {
        let render_started = Instant::now();
        let html = render_document(&tree, &HtmlRenderOptions::default());
        samples.push(ms(render_started.elapsed()));
        bytes = html.len();
    }
    let total = ms(started.elapsed());
    let (avg, min, max) = stats(&samples);
    let mb_per_sec = (bytes as f64 / 1_000_000.0) / (avg / 1000.0);
    println!(
        "html.render rows={} iterations={iterations} bytes={bytes} total_ms={total:.2} avg_ms={avg:.3} min_ms={min:.3} max_ms={max:.3} mb_per_sec={mb_per_sec:.2}",
        config.html_rows
    );

    let dark_options = HtmlRenderOptions {
        theme: Some("dark".to_string()),
        theme_tokens: Some(Theme::dark()),
        ..HtmlRenderOptions::default()
    };
    let mut dark_samples = Vec::with_capacity(iterations);
    let mut dark_bytes = 0;
    for _ in 0..iterations {
        let render_started = Instant::now();
        let html = render_document(&tree, &dark_options);
        dark_samples.push(ms(render_started.elapsed()));
        dark_bytes = html.len();
    }
    let (dark_avg, dark_min, dark_max) = stats(&dark_samples);
    let dark_mb_per_sec = (dark_bytes as f64 / 1_000_000.0) / (dark_avg / 1000.0);
    println!(
        "html.render.dark rows={} iterations={iterations} bytes={dark_bytes} avg_ms={dark_avg:.3} min_ms={dark_min:.3} max_ms={dark_max:.3} mb_per_sec={dark_mb_per_sec:.2}",
        config.html_rows
    );

    let gallery = trel_render_html::gallery::gallery_tree();
    let gallery_iterations = iterations.clamp(3, 30);
    let mut gallery_samples = Vec::with_capacity(gallery_iterations);
    let mut gallery_bytes = 0;
    for _ in 0..gallery_iterations {
        let render_started = Instant::now();
        let html = render_document(&gallery, &HtmlRenderOptions::default());
        gallery_samples.push(ms(render_started.elapsed()));
        gallery_bytes = html.len();
    }
    let (gallery_avg, gallery_min, gallery_max) = stats(&gallery_samples);
    let gallery_mb_per_sec = (gallery_bytes as f64 / 1_000_000.0) / (gallery_avg / 1000.0);
    println!(
        "html.render.gallery iterations={gallery_iterations} bytes={gallery_bytes} avg_ms={gallery_avg:.3} min_ms={gallery_min:.3} max_ms={gallery_max:.3} mb_per_sec={gallery_mb_per_sec:.2}"
    );
}

fn native_list_tree(items: usize) -> SemanticTree {
    let children: Vec<Node> = (0..items)
        .map(|i| {
            Node::new(
                format!("native/item/{i}"),
                Role::ListItem,
                format!("Native item {i}"),
            )
            .value(format!("Value {i}"))
            .action(Action::Click)
        })
        .collect();
    SemanticTree::new(
        Node::new("native/window", Role::Window, "Native bench").child(
            Node::new("native/screen", Role::Screen, "Native bench")
                .child(Node::new("native/list", Role::List, "Native list").children(children)),
        ),
    )
}

fn bench_native(config: &Config) {
    if !selected(config, "native.mock_frame") && !selected(config, "startup.gpui_context") {
        return;
    }
    let tree = native_list_tree(config.native_items);
    let setup_started = Instant::now();
    let mut app = TestAppContext::single();
    let options = GpuiRenderOptions::default().size(1024.0, 768.0);
    let window = app.open_window(size(px(1024.0), px(768.0)), |_, _| {
        TrelView::new(tree, &options)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let setup_ms = ms(setup_started.elapsed());

    if selected(config, "startup.gpui_context") {
        println!(
            "startup.gpui_context items={} setup_and_first_draw_ms={setup_ms:.3}",
            config.native_items
        );
    }

    if !selected(config, "native.mock_frame") {
        return;
    }
    let mut samples = Vec::with_capacity(config.native_frames);
    for _ in 0..config.native_frames {
        let started = Instant::now();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        samples.push(ms(started.elapsed()));
    }
    let (avg, min, max) = stats(&samples);
    let frames_per_sec = if avg > 0.0 {
        1000.0 / avg
    } else {
        f64::INFINITY
    };
    println!(
        "native.mock_frame items={} frames={} setup_first_draw_ms={setup_ms:.3} frame_avg_ms={avg:.3} frame_min_ms={min:.3} frame_max_ms={max:.3} mock_fps={frames_per_sec:.1}",
        config.native_items, config.native_frames
    );
}

fn chat_streaming_prefix(index: usize) -> String {
    format!(
        "```reasoning title=\"Streaming {index}\" status=running\nInspecting chat history for message {index}.\n```\n\n## Answer {index}\n\nStarting"
    )
}

fn chat_message_markdown(index: usize) -> String {
    match index % 4 {
        0 => format!(
            "```reasoning title=\"Plan {index}\" status=done\nChecking row {index}.\n```\n\nSummary of step {index}."
        ),
        1 => format!(
            "```tool_call name=search id=call-{index} status=done\n{{\"query\":\"message {index}\"}}\n```"
        ),
        2 => format!(
            "```file_patch path=\"src/file_{index}.rs\" status=done\n--- a/src/file_{index}.rs\n+++ b/src/file_{index}.rs\n@@ -1 +1 @@\n-old_{index}\n+new_{index}\n```"
        ),
        _ => format!(
            "## Update {index}\n\nParagraph {index} with **bold** and `code`.\n\n- item {index}\n\n```rust\nlet value = {index};\n```"
        ),
    }
}

fn chat_streaming_chunks() -> Vec<String> {
    let mut chunks: Vec<String> = (0..44).map(|index| format!(" token{index}")).collect();
    chunks.push("\n\n- point one".to_string());
    chunks.push("\n- point two".to_string());
    chunks.push("\n\n```rust\n".to_string());
    chunks.push("let streamed = true;\n".to_string());
    chunks.push("println!(\"{streamed}\");\n".to_string());
    chunks.push("```\n\nDone.".to_string());
    chunks
}

fn chat_tree(messages: &[String]) -> SemanticTree {
    let items: Vec<Node> = messages
        .iter()
        .enumerate()
        .map(|(index, markdown)| {
            Node::new(
                format!("chat/message/{index}"),
                Role::ListItem,
                format!("Message {index}"),
            )
            .value(format!("Message {index}"))
            .child(
                Node::new(
                    format!("chat/message/{index}/rich"),
                    Role::RichText,
                    format!("Message {index}"),
                )
                .value(markdown.clone()),
            )
        })
        .collect();
    SemanticTree::new(
        Node::new("chat/window", Role::Window, "Chat bench").child(
            Node::new("chat/screen", Role::Screen, "Chat bench").child(
                Node::new("chat/list", Role::List, "Chat messages")
                    .description("virtual max-h=320 item-h=72 stick-bottom")
                    .children(items),
            ),
        ),
    )
}

fn bench_chat(config: &Config) {
    if !selected(config, "native.chat_stream") {
        return;
    }
    let count = config.chat_messages;
    let rss_before_kb = rss::current_rss_kb();
    let mut messages: Vec<String> = (0..count).map(chat_message_markdown).collect();
    if let Some(last) = messages.last_mut() {
        *last = chat_streaming_prefix(count.saturating_sub(1));
    }
    let setup_started = Instant::now();
    let mut app = TestAppContext::single();
    let options = GpuiRenderOptions::default().size(1024.0, 768.0);
    let window = app.open_window(size(px(1024.0), px(768.0)), |_, _| {
        TrelView::new(chat_tree(&messages), &options)
    });
    let view = window.root(&mut app).expect("window root view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let setup_ms = ms(setup_started.elapsed());

    let last_rich = format!("chat/message/{}/rich", count.saturating_sub(1));
    let chunks = chat_streaming_chunks();
    let mut samples = Vec::with_capacity(config.chat_updates);
    let stream_started = Instant::now();
    for step in 0..config.chat_updates {
        let chunk = &chunks[step % chunks.len()];
        if let Some(last) = messages.last_mut() {
            last.push_str(chunk);
        }
        let update_started = Instant::now();
        let tree = chat_tree(&messages);
        view.update(&mut cx, |view, cx| view.set_tree(tree, cx));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        samples.push(ms(update_started.elapsed()));
    }
    let total_ms = ms(stream_started.elapsed());
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    let rss_after_kb = rss::current_rss_kb();
    let (avg, min, max) = stats(&samples);
    let updates_per_sec = if total_ms > 0.0 {
        config.chat_updates as f64 / (total_ms / 1000.0)
    } else {
        f64::INFINITY
    };
    let rich = view.update(&mut cx, |view, _| view.rich_cache_stats(&last_rich));
    let (full_parses, incremental_feeds, appended_bytes) = rich
        .map(|stats| {
            (
                stats.full_parses,
                stats.incremental_feeds,
                stats.appended_bytes,
            )
        })
        .unwrap_or((0, 0, 0));
    let virtual_stats = view.update(&mut cx, |view, _| view.virtual_stats("chat/list"));
    let (total_items, rendered_items, scroll_offset, max_offset) = virtual_stats
        .map(|stats| {
            (
                stats.total_items,
                stats.rendered_range.len(),
                stats.scroll_offset,
                stats.max_offset,
            )
        })
        .unwrap_or((0, 0, 0.0, 0.0));
    println!(
        "native.chat_stream messages={count} updates={} setup_first_draw_ms={setup_ms:.3} total_ms={total_ms:.2} frame_avg_ms={avg:.3} frame_min_ms={min:.3} frame_max_ms={max:.3} mock_fps={updates_per_sec:.1} full_parses={full_parses} incremental_feeds={incremental_feeds} appended_bytes={appended_bytes} total_items={total_items} rendered_items={rendered_items} scroll_offset={scroll_offset:.1} max_offset={max_offset:.1} rss_before_kb={} rss_after_kb={} rss_delta_kb={}",
        config.chat_updates,
        format_rss(rss_before_kb),
        format_rss(rss_after_kb),
        format_rss_delta(rss_before_kb, rss_after_kb)
    );
}

fn main() {
    let config = parse_args();
    println!(
        "trel-bench config: rows={} runtime_iterations={} streaming_batches={} batch_tokens={} large_rows={} html_rows={} html_iterations={} native_items={} native_frames={} chat_messages={} chat_updates={}",
        config.rows,
        config.runtime_iterations,
        config.streaming_batches,
        config.batch_tokens,
        config.large_rows,
        config.html_rows,
        config.html_iterations,
        config.native_items,
        config.native_frames,
        config.chat_messages,
        config.chat_updates
    );

    bench_startup(&config);
    bench_runtime(&config);
    bench_large_list(&config);
    bench_html(&config);
    bench_native(&config);
    bench_chat(&config);
}

#[cfg(test)]
mod tests {
    #[test]
    fn current_rss_reports_positive_kb_on_supported_os() {
        let rss = super::rss::current_rss_kb();
        if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
            let kb = rss.expect("RSS should be available on supported OSes");
            assert!(kb > 0, "RSS should be positive, got {kb} KiB");
        }
    }

    #[test]
    fn rss_formatting_handles_missing_values() {
        assert_eq!(super::format_rss(Some(42)), "42");
        assert_eq!(super::format_rss(None), "-");
        assert_eq!(super::format_rss_delta(Some(10), Some(25)), "15");
        assert_eq!(super::format_rss_delta(Some(25), Some(10)), "-15");
        assert_eq!(super::format_rss_delta(None, Some(10)), "-");
    }
}
