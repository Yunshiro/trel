use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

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
    let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "trel cli e2e-{tag}-{}-{nanos}-{serial}",
        std::process::id()
    ));
    fs::create_dir_all(&path).expect("create temp root");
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

fn run(args: &[&str]) -> Output {
    Command::new(trel_bin())
        .args(args)
        .output()
        .expect("spawn trel")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn parse_json(output: &Output) -> Value {
    let text = stdout(output);
    serde_json::from_str(&text).unwrap_or_else(|error| {
        panic!(
            "stdout is not JSON: {error}\nstdout:\n{text}\nstderr:\n{}",
            stderr(output)
        )
    })
}

fn trel_facade_path() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../trel")
        .canonicalize()
        .expect("canonicalize crates/trel")
        .to_string_lossy()
        .replace('\\', "/")
}

fn scaffold_project(root: &TempDir, name: &str) -> PathBuf {
    let project = root.path.join(name);
    let project_arg = project.to_string_lossy().to_string();
    let trel_path = trel_facade_path();
    let output = run_in(
        &root.path,
        &[
            "new",
            name,
            "--dir",
            &project_arg,
            "--trel-path",
            &trel_path,
        ],
    );
    assert!(
        output.status.success(),
        "trel new failed:\nstdout:\n{}\nstderr:\n{}",
        stdout(&output),
        stderr(&output)
    );
    assert!(stdout(&output).contains("created"));
    for rel in [
        "Cargo.toml",
        "app.toml",
        "design/tokens.toml",
        "src/lib.rs",
        "src/rules.rs",
        "src/main.rs",
        "tests/example.rs",
        "AGENTS.md",
        ".gitignore",
    ] {
        assert!(project.join(rel).is_file(), "missing scaffold file {rel}");
    }
    let cargo = fs::read_to_string(project.join("Cargo.toml")).unwrap();
    assert!(cargo.contains("trel = { path ="));
    assert!(!project.join("src/generated").exists());
    project
}

fn snapshot_tree(root: &Path, rel: &str) -> BTreeMap<String, String> {
    fn walk(root: &Path, current: &Path, out: &mut BTreeMap<String, String>) {
        let mut entries: Vec<_> = fs::read_dir(current)
            .unwrap_or_else(|error| panic!("read_dir {}: {error}", current.display()))
            .map(|entry| entry.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let content = fs::read_to_string(&path)
                    .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
                out.insert(rel, content);
            }
        }
    }
    let mut out = BTreeMap::new();
    let base = root.join(rel);
    if base.is_dir() {
        walk(root, &base, &mut out);
    } else if base.is_file() {
        let rel_path = base
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        out.insert(rel_path, fs::read_to_string(&base).unwrap());
    }
    out
}

fn diagnostic_codes(value: &Value) -> Vec<String> {
    value["diagnostics"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["code"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn scaffold_generate_check_and_drift_detection_work_cross_platform() {
    // A project path containing spaces exercises argument and path handling on all platforms.
    let root = temp_root("scaffold");
    let project = scaffold_project(&root, "demo-app");

    let gen = run_in(&project, &["--json", "gen"]);
    assert!(gen.status.success(), "gen failed: {}", stderr(&gen));
    let gen_json = parse_json(&gen);
    assert_eq!(gen_json["ok"], true);
    assert_eq!(gen_json["app"], "Demo App");
    let spec_hash = gen_json["specHash"].as_str().unwrap().to_string();
    assert_eq!(spec_hash.len(), 16);
    let changed = gen_json["changed"].as_array().unwrap();
    assert!(!changed.is_empty(), "first gen must write generated files");
    let files: Vec<String> = gen_json["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert!(files.iter().any(|file| file == "src/generated/types.rs"));
    assert!(files.iter().any(|file| file == "src/generated/app.rs"));
    assert!(files
        .iter()
        .any(|file| file == "src/generated/capabilities.json"));
    assert!(files
        .iter()
        .any(|file| file == "tests/generated_demo_app.rs"));
    for file in &files {
        assert!(
            project.join(file).is_file(),
            "missing generated file {file}"
        );
    }
    let generated_snapshot = snapshot_tree(&project, "src/generated");
    let mut whole_snapshot = snapshot_tree(&project, "src/generated");
    whole_snapshot.extend(snapshot_tree(&project, "tests"));

    // Second `gen` is a no-op: no files changed and generated bytes are identical.
    let gen_again = run_in(&project, &["--json", "gen"]);
    assert!(gen_again.status.success());
    let gen_again_json = parse_json(&gen_again);
    assert_eq!(gen_again_json["changed"].as_array().unwrap().len(), 0);
    assert_eq!(gen_again_json["specHash"], spec_hash);
    assert_eq!(snapshot_tree(&project, "src/generated"), generated_snapshot);
    let mut snapshot_after = snapshot_tree(&project, "src/generated");
    snapshot_after.extend(snapshot_tree(&project, "tests"));
    assert_eq!(snapshot_after, whole_snapshot);

    // Human mode check output and JSON mode check output agree.
    let check_json = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(
        check_json.status.success(),
        "check failed: {}\n{}",
        stdout(&check_json),
        stderr(&check_json)
    );
    let check_value = parse_json(&check_json);
    assert_eq!(check_value["ok"], true);
    assert_eq!(check_value["app"], "Demo App");
    assert_eq!(check_value["drift"], "clean");
    assert_eq!(check_value["cargoCheck"], "skipped");
    assert_eq!(check_value["screens"], 1);
    assert_eq!(check_value["dialogs"], 1);
    assert_eq!(check_value["specHash"], spec_hash);
    assert_eq!(
        check_value["generatedFiles"].as_u64().unwrap() as usize,
        files.len()
    );

    let check_human = run_in(&project, &["check", "--no-cargo"]);
    assert!(check_human.status.success());
    let human = stdout(&check_human);
    assert!(human.contains("spec ok"), "{human}");
    assert!(human.contains("generated files up to date"), "{human}");
    assert!(human.contains("cargo check skipped"), "{human}");

    // CRLF line endings (common on Windows checkouts) are accepted as up to date.
    let types_path = project.join("src/generated/types.rs");
    let types_lf = fs::read_to_string(&types_path).unwrap();
    let types_crlf = types_lf.replace('\n', "\r\n");
    assert!(types_crlf.contains("\r\n"));
    fs::write(&types_path, &types_crlf).unwrap();
    let check_crlf = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(
        check_crlf.status.success(),
        "CRLF drift must be ignored: {}",
        stdout(&check_crlf)
    );
    assert_eq!(parse_json(&check_crlf)["drift"], "clean");
    let gen_crlf = run_in(&project, &["--json", "gen"]);
    assert!(gen_crlf.status.success());
    assert_eq!(
        parse_json(&gen_crlf)["changed"].as_array().unwrap().len(),
        0
    );

    // A hand-edited generated file is detected as TREL-GEN-0001 (same spec hash).
    fs::write(&types_path, format!("{types_lf}\n// hand edit\n")).unwrap();
    let drift = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(!drift.status.success(), "hand edit must fail check");
    let drift_value = parse_json(&drift);
    assert_eq!(drift_value["ok"], false);
    assert!(
        diagnostic_codes(&drift_value).contains(&"TREL-GEN-0001".to_string()),
        "expected TREL-GEN-0001, got {drift_value}"
    );
    let drift_human = run_in(&project, &["check", "--no-cargo"]);
    assert!(!drift_human.status.success());
    let drift_err = stderr(&drift_human);
    assert!(drift_err.contains("TREL-GEN-0001"), "{drift_err}");
    assert!(drift_err.contains("trel explain"), "{drift_err}");
    // `gen` repairs the hand edit and restores the exact generated content.
    let repair = run_in(&project, &["--json", "gen"]);
    assert!(repair.status.success());
    let repair_changed: Vec<String> = parse_json(&repair)["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert!(repair_changed.contains(&"src/generated/types.rs".to_string()));
    assert_eq!(fs::read_to_string(&types_path).unwrap(), types_lf);
    assert!(run_in(&project, &["check", "--no-cargo"]).status.success());

    // A missing generated file is TREL-GEN-0002 and `gen` restores it.
    let app_path = project.join("src/generated/app.rs");
    let app_content = fs::read_to_string(&app_path).unwrap();
    fs::remove_file(&app_path).unwrap();
    let missing = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(!missing.status.success());
    let missing_value = parse_json(&missing);
    assert!(
        diagnostic_codes(&missing_value).contains(&"TREL-GEN-0002".to_string()),
        "expected TREL-GEN-0002, got {missing_value}"
    );
    assert!(run_in(&project, &["--json", "gen"]).status.success());
    assert_eq!(fs::read_to_string(&app_path).unwrap(), app_content);

    // An unexpected file in src/generated is TREL-GEN-0003.
    let orphan = project.join("src/generated/orphan.rs");
    fs::write(&orphan, "// orphan\n").unwrap();
    let orphan_check = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(!orphan_check.status.success());
    let orphan_value = parse_json(&orphan_check);
    assert!(
        diagnostic_codes(&orphan_value).contains(&"TREL-GEN-0003".to_string()),
        "expected TREL-GEN-0003, got {orphan_value}"
    );
    fs::remove_file(&orphan).unwrap();
    assert!(run_in(&project, &["check", "--no-cargo"]).status.success());

    // Changing app.toml makes generated code stale (TREL-GEN-0002) until `gen` runs.
    let app_toml_path = project.join("app.toml");
    let app_toml = fs::read_to_string(&app_toml_path).unwrap();
    let renamed = app_toml.replace("name    = \"Demo App\"", "name    = \"Renamed App\"");
    assert_ne!(renamed, app_toml);
    fs::write(&app_toml_path, renamed).unwrap();
    let stale = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(!stale.status.success());
    let stale_value = parse_json(&stale);
    assert!(
        diagnostic_codes(&stale_value).contains(&"TREL-GEN-0002".to_string()),
        "expected TREL-GEN-0002, got {stale_value}"
    );
    let regen = run_in(&project, &["--json", "gen"]);
    assert!(regen.status.success());
    assert_eq!(parse_json(&regen)["app"], "Renamed App");
    let final_check = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(final_check.status.success());
    assert_eq!(parse_json(&final_check)["app"], "Renamed App");
}

#[test]
fn sqlite_store_generation_and_path_validation_work_in_a_project() {
    let root = temp_root("sqlite-store");
    let project = scaffold_project(&root, "sqlite-app");
    let app_path = project.join("app.toml");
    let app = fs::read_to_string(&app_path).unwrap();
    let sqlite = app.replace(
        "store   = \"memory\"",
        "store      = \"sqlite\"\nstore_path = \"data/tasks.sqlite3\"",
    );
    assert_ne!(sqlite, app);
    fs::write(&app_path, sqlite).unwrap();

    let gen = run_in(&project, &["--json", "gen"]);
    assert!(gen.status.success(), "gen failed: {}", stderr(&gen));
    let gen_value = parse_json(&gen);
    let files: Vec<String> = gen_value["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert!(files.iter().any(|file| file == "src/generated/store.rs"));
    let store_module = fs::read_to_string(project.join("src/generated/store.rs")).unwrap();
    assert!(store_module.contains("StoreBackend::Sqlite"));
    assert!(store_module.contains("Some(\"data/tasks.sqlite3\".to_string())"));
    let app_rs = fs::read_to_string(project.join("src/generated/app.rs")).unwrap();
    assert!(app_rs.contains("fn store_config() -> Option<StoreConfig>"));
    assert!(app_rs.contains("fn load_from_store"));
    assert!(app_rs.contains("fn save_to_store"));

    let check = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(check.status.success(), "check failed: {}", stderr(&check));
    assert_eq!(parse_json(&check)["drift"], "clean");

    // Unsafe store paths are rejected with TREL-SPEC-0014 at /app/store_path.
    let invalid = fs::read_to_string(&app_path)
        .unwrap()
        .replace("data/tasks.sqlite3", "../escape.sqlite3");
    fs::write(&app_path, invalid).unwrap();
    let bad = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(!bad.status.success());
    let bad_value = parse_json(&bad);
    assert!(diagnostic_codes(&bad_value).contains(&"TREL-SPEC-0014".to_string()));
    assert_eq!(
        bad_value["diagnostics"][0]["location"]["pointer"],
        "/app/store_path"
    );

    let explain = run(&["--json", "explain", "TREL-SPEC-0014"]);
    assert!(explain.status.success());
    let rule = parse_json(&explain);
    assert!(rule["cause"].as_str().unwrap().contains("sqlite"));
    assert!(rule["fix"].as_str().unwrap().contains("sqlite"));
}

#[test]
fn static_commands_explain_catalog_docs_and_errors() {
    let explain = run(&["--json", "explain", "TREL-SPEC-0142"]);
    assert!(explain.status.success(), "{}", stderr(&explain));
    let value = parse_json(&explain);
    assert_eq!(value["code"], "TREL-SPEC-0142");
    assert!(value["title"].as_str().unwrap().contains("column"));
    assert!(!value["cause"].as_str().unwrap().is_empty());
    assert!(!value["fix"].as_str().unwrap().is_empty());
    assert!(!value["example"].as_str().unwrap().is_empty());
    assert_eq!(value["docs"], "trel://diagnostics/TREL-SPEC-0142");

    let gen_rule = run(&["--json", "explain", "TREL-GEN-0001"]);
    assert!(gen_rule.status.success());
    assert_eq!(parse_json(&gen_rule)["code"], "TREL-GEN-0001");

    let runtime_rule = run(&["--json", "explain", "forbidden"]);
    assert!(runtime_rule.status.success());
    assert_eq!(parse_json(&runtime_rule)["code"], "forbidden");

    for code in [
        "runtime/signal-loop",
        "runtime/timer-loop",
        "protocol/invalid-response",
        "checkpoint/invalid",
        "redo/empty",
    ] {
        let rule = run(&["--json", "explain", code]);
        assert!(rule.status.success(), "explain {code}: {}", stderr(&rule));
        let value = parse_json(&rule);
        assert_eq!(value["code"], code);
        assert!(!value["title"].as_str().unwrap().is_empty());
        assert!(!value["cause"].as_str().unwrap().is_empty());
        assert!(!value["fix"].as_str().unwrap().is_empty());
        assert!(!value["example"].as_str().unwrap().is_empty());
    }
    let checkpoint_rule = run(&["--json", "explain", "checkpoint/invalid"]);
    assert!(parse_json(&checkpoint_rule)["cause"]
        .as_str()
        .unwrap()
        .contains("merged (union, deduplicated)"));

    let missing_rule = run(&["--json", "explain", "NOPE"]);
    assert!(!missing_rule.status.success());
    let missing_value = parse_json(&missing_rule);
    assert_eq!(missing_value["ok"], false);
    assert_eq!(missing_value["error"]["code"], "explain/unknown");

    // Human explain output is also valid and exits zero.
    let explain_human = run(&["explain", "TREL-SPEC-0001"]);
    assert!(explain_human.status.success());
    let explain_text = stdout(&explain_human);
    assert!(explain_text.contains("TREL-SPEC-0001"));
    assert!(explain_text.contains("Cause:"));
    assert!(explain_text.contains("Fix:"));
    assert!(explain_text.contains("Example:"));

    let catalog = run(&["catalog"]);
    assert!(catalog.status.success(), "{}", stderr(&catalog));
    let catalog_value = parse_json(&catalog);
    assert_eq!(catalog_value["schema"], 1);
    assert!(catalog_value["patterns"]["table"].is_object());
    assert!(catalog_value["patterns"]["form"].is_object());
    let roles: Vec<&str> = catalog_value["roles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|role| role.as_str().unwrap())
        .collect();
    assert_eq!(roles.len(), 94);
    assert!(roles.contains(&"window"));
    assert!(roles.contains(&"canvas"));
    assert!(catalog_value["components"]["preview_roles"].is_object());

    let table_topic = run(&["catalog", "table"]);
    assert!(table_topic.status.success());
    let table_value = parse_json(&table_topic);
    assert_eq!(table_value["topic"], "table");
    assert!(table_value["value"].is_object());

    let unknown_topic = run(&["catalog", "no-such-topic"]);
    assert!(!unknown_topic.status.success());
    let unknown_value = parse_json(&unknown_topic);
    assert_eq!(unknown_value["ok"], false);
    assert_eq!(unknown_value["error"]["code"], "catalog/unknown");
    assert!(unknown_value["error"]["message"]
        .as_str()
        .unwrap()
        .contains("unknown catalog topic"));

    let docs = run(&["docs", "query", "preview"]);
    assert!(docs.status.success(), "{}", stderr(&docs));
    let docs_value = parse_json(&docs);
    assert_eq!(docs_value["query"], "preview");
    let results = docs_value["results"].as_array().unwrap();
    assert!(!results.is_empty());
    assert!(results[0]["anchor"]
        .as_str()
        .unwrap()
        .starts_with("trel://docs/"));
    assert!(!results[0]["title"].as_str().unwrap().is_empty());
    assert!(results.len() <= 3);

    let docs_missing = run(&["docs", "query", "zzzzzz-no-match"]);
    assert!(docs_missing.status.success());
    assert_eq!(
        parse_json(&docs_missing)["results"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let version = run(&["--version"]);
    assert!(version.status.success());
    assert!(stdout(&version).contains("trel"));
}

#[test]
fn invalid_specs_and_bad_arguments_report_structured_errors() {
    let root = temp_root("errors");
    let project = scaffold_project(&root, "broken-app");

    // Invalid TOML: TREL-SPEC-0001 from gen and check, human and JSON modes.
    fs::write(project.join("app.toml"), "schema = [\n").unwrap();
    let gen_bad = run_in(&project, &["--json", "gen"]);
    assert!(!gen_bad.status.success());
    let gen_value = parse_json(&gen_bad);
    assert_eq!(gen_value["ok"], false);
    assert_eq!(
        diagnostic_codes(&gen_value).first().map(String::as_str),
        Some("TREL-SPEC-0001")
    );

    let check_bad = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(!check_bad.status.success());
    let check_value = parse_json(&check_bad);
    assert_eq!(check_value["ok"], false);
    assert!(diagnostic_codes(&check_value).contains(&"TREL-SPEC-0001".to_string()));
    let first = &check_value["diagnostics"][0];
    let diagnostic_file = first["location"]["file"]
        .as_str()
        .unwrap()
        .replace('\\', "/");
    assert!(
        diagnostic_file.ends_with("/app.toml") || diagnostic_file == "app.toml",
        "unexpected diagnostic file: {diagnostic_file}"
    );
    assert!(first["message"].as_str().unwrap().contains("invalid TOML"));

    let check_human = run_in(&project, &["check", "--no-cargo"]);
    assert!(!check_human.status.success());
    let human_err = stderr(&check_human);
    assert!(human_err.contains("error[TREL-SPEC-0001]"), "{human_err}");
    assert!(human_err.contains("trel explain"), "{human_err}");

    // Valid TOML with missing sections still reports reliable diagnostics.
    fs::write(
        project.join("app.toml"),
        "schema = 1\n[app]\nname = \"Broken\"\n",
    )
    .unwrap();
    let incomplete = run_in(&project, &["check", "--no-cargo", "--format", "json"]);
    assert!(!incomplete.status.success());
    let incomplete_value = parse_json(&incomplete);
    assert!(diagnostic_codes(&incomplete_value)
        .iter()
        .any(|code| code.starts_with("TREL-SPEC-")));
    assert!(diagnostic_codes(&incomplete_value).contains(&"TREL-SPEC-0303".to_string()));

    // Missing project directory is reported as a structured diagnostic, not a panic.
    let missing_dir = root.path.join("does-not-exist");
    let missing_project = run(&[
        "--project",
        &missing_dir.to_string_lossy(),
        "check",
        "--no-cargo",
        "--format",
        "json",
    ]);
    assert!(!missing_project.status.success());
    let missing_value = parse_json(&missing_project);
    assert_eq!(missing_value["ok"], false);
    assert!(diagnostic_codes(&missing_value).contains(&"TREL-SPEC-0002".to_string()));

    // Invalid `trel new` arguments fail clearly and do not create partial projects.
    let bad_name = run_in(&root.path, &["new", "Bad_Name"]);
    assert!(!bad_name.status.success());
    assert!(stderr(&bad_name).contains("invalid project name"));
    let non_empty = run_in(
        &root.path,
        &["new", "another", "--dir", &root.path.to_string_lossy()],
    );
    assert!(!non_empty.status.success());
    assert!(stderr(&non_empty).contains("not empty"));
    assert!(!root.path.join("another").exists());

    // Unknown subcommand/flag is a normal clap error (non-zero, message on stderr).
    let unknown = run(&["definitely-not-a-command"]);
    assert!(!unknown.status.success());
    assert!(!stderr(&unknown).is_empty());
}

#[test]
fn restore_command_reports_file_errors_before_contacting_a_session() {
    let root = temp_root("restore-errors");

    let missing = root.path.join("missing.json");
    let output = run_in(
        &root.path,
        &["--json", "restore", &missing.to_string_lossy()],
    );
    assert!(!output.status.success());
    let value = parse_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["error"]["code"], "checkpoint/io");
    assert!(value["error"]["message"]
        .as_str()
        .unwrap()
        .contains("cannot read checkpoint"));

    let invalid = root.path.join("invalid.json");
    fs::write(&invalid, "{not json").unwrap();
    let output = run_in(
        &root.path,
        &["--json", "restore", &invalid.to_string_lossy()],
    );
    assert!(!output.status.success());
    let value = parse_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["error"]["code"], "checkpoint/invalid");
    assert!(value["error"]["message"]
        .as_str()
        .unwrap()
        .contains("invalid checkpoint JSON"));

    // A syntactically valid file proceeds to the session RPC layer, which fails cleanly
    // without a running session on every platform (Unix socket / Windows loopback TCP).
    let valid = root.path.join("valid.json");
    fs::write(&valid, "{}").unwrap();
    let output = run_in(&root.path, &["--json", "restore", &valid.to_string_lossy()]);
    assert!(!output.status.success());
    assert!(
        !stderr(&output).trim().is_empty(),
        "expected a session error on stderr: {}",
        stderr(&output)
    );
}
