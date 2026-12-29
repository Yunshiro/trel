//! Minimal native-window example for `trel-render-gpui`.
//!
//! Run with:
//! `cargo run -p trel-render-gpui --example hello`
//!
//! This opens a real GPUI window on the host platform. On headless CI the
//! mock-platform tests and `trel-bench` are the supported way to exercise the
//! renderer instead.

use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_gpui::{run, ActionEvent, ColorScheme, RenderOptions};

fn main() {
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "Trel GPUI Demo").child(
            Node::new("screen", Role::Screen, "Demo")
                .child(Node::new("title", Role::Heading, "Hello from GPUI"))
                .child(
                    Node::new("body", Role::Text, "Native rendering from a semantic tree")
                        .value("trel-render-gpui"),
                )
                .child(Node::new("actions", Role::Row, "Actions").children(vec![
                        Node::new("primary", Role::Button, "Primary")
                            .description("primary")
                            .action(Action::Click),
                        Node::new("secondary", Role::Button, "Secondary").action(Action::Click),
                    ])),
        ),
    );

    let options = RenderOptions::default()
        .title("Trel GPUI Demo")
        .size(960.0, 640.0)
        .color_scheme(ColorScheme::Light)
        .on_action(|event: ActionEvent| {
            println!(
                "action: {} {} {:?}",
                event.node_id,
                event.role.as_str(),
                event.action
            );
        });
    run(tree, options);
}
