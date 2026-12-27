use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use trel_core::Action;
use trel_render_html::gallery::gallery_tree;
use trel_render_html::{render_document, RenderOptions};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn gallery_upload_child_button_has_expected_markup_and_client_behaves_in_node() {
    let tree = gallery_tree();
    let html = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );

    // Gallery Upload itself declares no action, while the nested Browse files button is a
    // normal clickable child that the client script must route through generic activation.
    assert!(html.contains(r#"data-node="gallery/p1controls/upload" data-trel-upload>"#));
    assert!(html.contains(r#"data-node="gallery/p1controls/upload-btn""#));
    assert!(html.contains(">Browse files</button>"));
    assert!(html.contains(r#"data-trel-action="set-value" data-trel-arg="4""#));

    // Keep the declared-action upload markup covered too (child button inside an actionable Upload).
    let mut upload = trel_core::Node::new("upload-host", trel_core::Role::Upload, "Upload");
    upload.actions.push(Action::Drag);
    upload.children.push(
        trel_core::Node::new("upload-child", trel_core::Role::Button, "Browse files")
            .action(Action::Click),
    );
    let upload_tree = trel_core::SemanticTree::new(
        trel_core::Node::new("app", trel_core::Role::Window, "Demo")
            .child(trel_core::Node::new("screen", trel_core::Role::Screen, "Demo").child(upload)),
    );
    let upload_html = render_document(&upload_tree, &RenderOptions::default());
    assert!(upload_html.contains(
        r#"data-node="upload-host" data-trel-upload data-trel-action="drag" tabindex="0""#
    ));
    assert!(upload_html.contains(r#"data-node="upload-child""#));

    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let harness = manifest_dir.join("tests").join("js_harness.js");
    assert!(
        harness.is_file(),
        "missing JS harness at {}",
        harness.display()
    );

    let unique = format!(
        "trel-render-html-js-{}-{}.html",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let gallery_path = std::env::temp_dir().join(unique);
    std::fs::write(&gallery_path, &html).expect("write gallery fixture");
    let _cleanup = TempFile(gallery_path.clone());

    // Renderer fixture: disabled/undeclared-looking controls never emit request hooks,
    // disabled Upload has no picker/tabindex, and fractional rating 2.5 tabs to star 2.
    let mut disabled_upload = trel_core::Node::new(
        "upload-disabled",
        trel_core::Role::Upload,
        "Disabled upload",
    )
    .actions(&[Action::Drag, Action::Click])
    .enabled(false);
    disabled_upload.description = Some("CSV or JSON".into());
    let mut disabled_tag =
        trel_core::Node::new("tag-disabled", trel_core::Role::TagInput, "Locked labels")
            .value("alpha, beta")
            .action(Action::SetText)
            .enabled(false);
    disabled_tag.description = Some("Add label".into());
    let undeclared_tag =
        trel_core::Node::new("tag-undeclared", trel_core::Role::TagInput, "Static labels")
            .value("alpha, beta");
    let mut half_rating = trel_core::Node::new("rating-half", trel_core::Role::Rating, "Half")
        .value("2.5")
        .action(Action::SetValue);
    half_rating.description = Some("Rounded".into());
    let disabled_rating =
        trel_core::Node::new("rating-disabled", trel_core::Role::Rating, "Locked rating")
            .value("3")
            .action(Action::SetValue)
            .enabled(false);
    let disabled_button =
        trel_core::Node::new("btn-disabled", trel_core::Role::Button, "Disabled action")
            .action(Action::Click)
            .enabled(false);
    let plain_button = trel_core::Node::new("btn-plain", trel_core::Role::Button, "Plain");
    let plain_input =
        trel_core::Node::new("input-plain", trel_core::Role::TextInput, "Plain input")
            .value("plain");
    let disabled_input =
        trel_core::Node::new("input-disabled", trel_core::Role::TextInput, "Locked input")
            .value("locked")
            .action(Action::SetText)
            .enabled(false);
    let plain_slider =
        trel_core::Node::new("slider-plain", trel_core::Role::Slider, "Plain slider")
            .value("10")
            .description("suffix=%");
    let plain_row = trel_core::Node::new("row-plain", trel_core::Role::Row, "Plain row");
    let disabled_row = trel_core::Node::new("row-disabled", trel_core::Role::Row, "Locked row")
        .action(Action::Select)
        .enabled(false);
    let selectable_row = trel_core::Node::new("row-select", trel_core::Role::Row, "Selectable row")
        .action(Action::Select);

    let fixture_tree = trel_core::SemanticTree::new(
        trel_core::Node::new("app", trel_core::Role::Window, "Fixture").child(
            trel_core::Node::new("screen", trel_core::Role::Screen, "Fixture").children(vec![
                disabled_upload,
                disabled_tag,
                undeclared_tag,
                half_rating,
                disabled_rating,
                disabled_button,
                plain_button,
                plain_input,
                disabled_input,
                plain_slider,
                plain_row,
                disabled_row,
                selectable_row,
            ]),
        ),
    );
    let fixture_html = render_document(
        &fixture_tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    let fixture_path = std::env::temp_dir().join(format!(
        "trel-render-html-js-fixture-{}-{}.html",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&fixture_path, &fixture_html).expect("write JS fixture");
    let _fixture_cleanup = TempFile(fixture_path.clone());

    let output = match Command::new("node")
        .arg(&harness)
        .arg("--gallery")
        .arg(&gallery_path)
        .arg("--fixture")
        .arg(&fixture_path)
        .output()
    {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!(
                "skipping interactive JS behavior harness: `node` not found in PATH ({error})"
            );
            return;
        }
        Err(error) => panic!("failed to launch node for JS harness: {error}"),
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "interactive JS harness failed (status {:?})\nstdout:\n{stdout}\nstderr:\n{stderr}",
        output.status.code()
    );
    assert!(
        stdout.contains("interactive JS harness ok:"),
        "harness did not report success:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}
