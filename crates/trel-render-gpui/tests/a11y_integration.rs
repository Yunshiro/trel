//! GPUI built-in accessibility integration: Trel semantic nodes must appear in
//! the AccessKit tree that GPUI builds (synthetic children on the root).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{px, size, TestAppContext, VisualTestContext};
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_gpui::{ActionEvent, RenderOptions, TrelView};

#[test]
fn semantic_nodes_appear_in_gpui_accessibility_tree() {
    let actions: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&actions);
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "Accessible Demo").child(
            Node::new("screen", Role::Screen, "Demo")
                .child(Node::new("title", Role::Heading, "Trel Accessibility"))
                .child(Node::new("body", Role::Text, "Visible semantic body"))
                .child(
                    Node::new("save", Role::Button, "Save changes")
                        .description("primary")
                        .action(Action::Click),
                )
                .child(
                    Node::new("name", Role::TextInput, "Project name")
                        .value("trel")
                        .action(Action::SetText),
                )
                .child(
                    Node::new("notify", Role::Checkbox, "Notify me")
                        .checked(true)
                        .action(Action::Click),
                ),
        ),
    );
    let mut app = TestAppContext::single();
    let window = app.open_window(size(px(800.0), px(600.0)), |_, _| {
        TrelView::new(tree, &options)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.simulate_accessibility_activation();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    // A second frame commits the active a11y tree after the activation flag.
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();

    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("GPUI should have captured an a11y tree");
    for needle in [
        "Trel Accessibility",
        "Visible semantic body",
        "Save changes",
        "Project name",
        "Notify me",
        "\"role\": \"Button\"",
        "\"role\": \"TextInput\"",
        "\"role\": \"CheckBox\"",
    ] {
        assert!(
            json.contains(needle),
            "GPUI a11y tree missing `{needle}`:\n{json}"
        );
    }
    assert!(
        json.contains("\"synthetic\": true"),
        "Trel semantic nodes should be published as GPUI synthetic children:\n{json}"
    );
}
