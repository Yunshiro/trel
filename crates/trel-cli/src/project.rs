//! Project-level commands: gen, check, test, bless (drift detection lives here).

use serde_json::json;
use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use trel_codegen::Generated;
use trel_spec::{Diagnostic, Spec};

/// Compares text while ignoring CRLF/LF differences introduced by git checkouts on Windows.
fn normalize_newlines(text: &str) -> Cow<'_, str> {
    if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

pub fn normalize_project(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn emit(value: &serde_json::Value, pretty: bool) {
    let text = if pretty {
        serde_json::to_string_pretty(value)
    } else {
        serde_json::to_string(value)
    }
    .unwrap_or_else(|_| "null".into());
    println!("{text}");
}

pub fn package_name(project: &Path) -> Option<String> {
    let text = fs::read_to_string(project.join("Cargo.toml")).ok()?;
    let value: toml::Value = toml::from_str(&text).ok()?;
    value
        .get("package")?
        .get("name")?
        .as_str()
        .map(|s| s.to_string())
}

pub fn crate_ident(project: &Path, spec: &Spec) -> String {
    package_name(project)
        .map(|n| n.replace('-', "_"))
        .unwrap_or_else(|| format!("{}_app", trel_codegen::to_snake(&spec.app.name)))
}

/// Loads + validates the spec and generates all files in memory.
pub fn load_generated(project: &Path) -> Result<(Spec, String, Generated), Vec<Diagnostic>> {
    let spec = trel_spec::load(&project.join("app.toml"))?;
    let crate_name = crate_ident(project, &spec);
    let generated = trel_codegen::generate(&spec, &crate_name)?;
    Ok((spec, crate_name, generated))
}

pub fn report_diagnostics(diags: &[Diagnostic], json_mode: bool, pretty: bool) -> i32 {
    if json_mode {
        emit(&json!({ "ok": false, "diagnostics": diags }), pretty);
    } else {
        for d in diags {
            eprintln!(
                "error[{}] {} at {}#{}",
                d.code, d.message, d.location.file, d.location.pointer
            );
            if let Some(expected) = &d.expected {
                eprintln!("  expected: {expected}");
            }
            if let Some(docs) = &d.docs {
                eprintln!("  docs: {docs}");
            }
        }
        eprintln!("hint: run `trel explain <code>` for details on any diagnostic code");
    }
    1
}

/// Checks that generated files on disk match what the generator produces for the current spec.
pub fn drift_check(project: &Path, generated: &Generated) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for (rel, expected) in &generated.files {
        let path = project.join(rel);
        match fs::read_to_string(&path) {
            Err(_) => diags.push(
                Diagnostic::error(
                    "TREL-GEN-0002",
                    format!("generated file `{rel}` is missing"),
                    rel.clone(),
                    "",
                )
                .with_expected("run `trel gen`"),
            ),
            Ok(actual) if normalize_newlines(&actual).as_ref() == expected.as_str() => {}
            Ok(actual) => {
                let same_hash = if rel.ends_with(".json") {
                    actual.contains(&format!("\"specHash\": \"{}\"", generated.spec_hash))
                } else {
                    actual
                        .lines()
                        .next()
                        .and_then(|l| l.split("spec-hash:").nth(1))
                        .and_then(|r| r.split_whitespace().next())
                        == Some(generated.spec_hash.as_str())
                };
                if same_hash {
                    diags.push(
                        Diagnostic::error(
                            "TREL-GEN-0001",
                            format!(
                                "generated file `{rel}` was modified by hand (spec-hash matches the current spec)"
                            ),
                            rel.clone(),
                            "",
                        )
                        .with_expected(
                            "move the change into app.toml or rules.rs, then run `trel gen`",
                        ),
                    );
                } else {
                    diags.push(
                        Diagnostic::error(
                            "TREL-GEN-0002",
                            format!("generated file `{rel}` is out of date with app.toml"),
                            rel.clone(),
                            "",
                        )
                        .with_expected("run `trel gen`"),
                    );
                }
            }
        }
    }
    // Orphan files in src/generated (top level only).
    let gen_dir = project.join("src/generated");
    if let Ok(entries) = fs::read_dir(&gen_dir) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        for name in names {
            let rel = format!("src/generated/{name}");
            if !generated.files.contains_key(&rel) {
                diags.push(
                    Diagnostic::error(
                        "TREL-GEN-0003",
                        format!("unexpected file `{rel}` in the generated directory"),
                        rel,
                        "",
                    )
                    .with_expected(
                        "move hand-written code out of src/generated and delete this file",
                    ),
                );
            }
        }
    }
    diags
}

pub fn cmd_gen(project: &Path, json_mode: bool, pretty: bool) -> i32 {
    let (spec, _crate_name, generated) = match load_generated(project) {
        Ok(v) => v,
        Err(diags) => return report_diagnostics(&diags, json_mode, pretty),
    };
    let mut changed = Vec::new();
    let mut files = Vec::new();
    for (rel, content) in &generated.files {
        let path = project.join(rel);
        let existing = fs::read_to_string(&path).ok();
        let up_to_date = existing
            .as_deref()
            .map(|text| normalize_newlines(text).as_ref() == content.as_str())
            .unwrap_or(false);
        if !up_to_date {
            if let Some(parent) = path.parent() {
                if let Err(e) = fs::create_dir_all(parent) {
                    eprintln!("error: cannot create {}: {e}", parent.display());
                    return 1;
                }
            }
            if let Err(e) = fs::write(&path, content) {
                eprintln!("error: cannot write {}: {e}", path.display());
                return 1;
            }
            changed.push(rel.clone());
        }
        files.push(rel.clone());
    }
    if json_mode {
        emit(
            &json!({
                "ok": true,
                "app": spec.app.name,
                "specHash": generated.spec_hash,
                "files": files,
                "changed": changed,
            }),
            pretty,
        );
    } else {
        println!(
            "generated {} files (spec-hash {}); {} changed",
            files.len(),
            generated.spec_hash,
            changed.len()
        );
        for f in &changed {
            println!("  updated {f}");
        }
    }
    0
}

pub fn cmd_check(project: &Path, format_json: bool, no_cargo: bool, pretty: bool) -> i32 {
    let (spec, _crate_name, generated) = match load_generated(project) {
        Ok(v) => v,
        Err(diags) => return report_diagnostics(&diags, format_json, pretty),
    };
    let drift = drift_check(project, &generated);
    if !drift.is_empty() {
        return report_diagnostics(&drift, format_json, pretty);
    }

    let mut cargo_status = "skipped";
    if !no_cargo {
        let status = Command::new("cargo")
            .arg("check")
            .arg("--quiet")
            .current_dir(project)
            .status();
        match status {
            Ok(s) if s.success() => cargo_status = "passed",
            _ => {
                let diag = Diagnostic::error(
                    "TREL-BUILD-0001",
                    "cargo check failed (see the compiler output above)",
                    "Cargo.toml",
                    "",
                )
                .with_expected("fix the Rust errors reported by cargo");
                return report_diagnostics(&[diag], format_json, pretty);
            }
        }
    }

    let declared = spec
        .table_screen()
        .and_then(|s| spec.intents_for(&s.name).map(|v| v.len()))
        .unwrap_or(0);
    if format_json {
        emit(
            &json!({
                "ok": true,
                "app": spec.app.name,
                "specHash": generated.spec_hash,
                "screens": spec.screens.len(),
                "dialogs": spec.dialogs.len(),
                "declaredIntents": declared,
                "generatedFiles": generated.files.len(),
                "drift": "clean",
                "cargoCheck": cargo_status,
            }),
            pretty,
        );
    } else {
        println!(
            "✓ spec ok ({}: {} screen, {} dialog, {} declared intents)",
            spec.app.name,
            spec.screens.len(),
            spec.dialogs.len(),
            declared
        );
        println!(
            "✓ generated files up to date ({} files, spec-hash {})",
            generated.files.len(),
            generated.spec_hash
        );
        if cargo_status == "passed" {
            println!("✓ cargo check passed");
        } else {
            println!("- cargo check skipped");
        }
    }
    0
}

pub fn cmd_cargo_test(project: &Path, args: &[String], bless: bool) -> i32 {
    let (_spec, _crate_name, generated) = match load_generated(project) {
        Ok(v) => v,
        Err(diags) => return report_diagnostics(&diags, false, false),
    };
    let drift = drift_check(project, &generated);
    if !drift.is_empty() {
        return report_diagnostics(&drift, false, false);
    }
    let mut cmd = Command::new("cargo");
    cmd.arg("test").current_dir(project);
    if !args.is_empty() {
        cmd.arg("--");
        cmd.args(args);
    }
    if bless {
        cmd.env("TREL_BLESS", "1");
        println!("blessing semantic snapshots (TREL_BLESS=1 cargo test)…");
    }
    match cmd.status() {
        Ok(status) if status.success() => 0,
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("error: failed to run cargo test: {e}");
            1
        }
    }
}
