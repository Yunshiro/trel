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

    let output = match Command::new("node")
        .arg(&harness)
        .arg("--gallery")
        .arg(&gallery_path)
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
