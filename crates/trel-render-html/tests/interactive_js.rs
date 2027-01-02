use trel_core::Action;
use trel_render_html::gallery::gallery_tree;
use trel_render_html::{render_document, RenderOptions};

#[test]
fn gallery_upload_child_button_has_expected_markup() {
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
}
