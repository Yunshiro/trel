//! Chat recipe contract tests.
//!
//! Verifies that the built-in `trel_core::recipes::chat` builders produce
//! strict-schema-valid semantic trees, resolve cleanly through the theme style
//! pipeline in both schemes, and render the expected HTML hooks and classes.

use trel_core::recipes::chat;
use trel_core::{validate_tree_props, Action, Dimension, Node, NodeStyle, Role, SemanticTree};
use trel_render_html::{render_document, render_document_checked, RenderOptions};
use trel_theme::{validate_node_style, CompiledBackground, StyleResolver, Theme, ThemeScheme};

const ASSISTANT_MARKDOWN: &str = r#"```reasoning title="Plan" status=done
Map the existing chat primitives onto a full-window workspace shell.
```

```tool_call name=read_file id=call-1 status=done
{"path":"crates/trel-core/src/recipes.rs"}
```

## Workspace layout

- Left sidebar with conversations
- Virtualized **message list**
- Composer with model picker and send button

```rust
let user = chat::user_message("user-1", "Hello");
```
"#;

fn conversation() -> Vec<Node> {
    vec![
        chat::user_message("user-1", "Can you wire the streaming chat workspace?"),
        chat::assistant_message("assistant-1", ASSISTANT_MARKDOWN),
        chat::user_message(
            "user-2",
            "Keep the composer schema-valid and add a stop button.",
        ),
    ]
}

fn conversation_items() -> Vec<Node> {
    vec![
        Node::new("conversation-1", Role::ListItem, "Streaming workspace")
            .description("Design · 2m ago")
            .selected(true)
            .action(Action::Click),
        Node::new("conversation-2", Role::ListItem, "Composer polish")
            .description("Toolbar · 1h ago")
            .action(Action::Click),
    ]
}

fn workspace_tree() -> SemanticTree {
    let sidebar = chat::sidebar("sidebar", "T3 Code", conversation_items());
    let main = Node::new("main", Role::Stack, "Chat thread")
        .style(
            NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .flex_1(true),
        )
        .child(chat::message_list("messages", conversation()))
        .child(chat::composer(
            "composer",
            "Ship the workspace with a compact composer test.",
        ));
    let layout = Node::new("workspace/layout", Role::Row, "Workspace layout")
        .style(
            NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0)),
        )
        .child(sidebar)
        .child(main);
    let shell = Node::new("workspace", Role::Scaffold, "T3 Code workspace")
        .style(
            NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0)),
        )
        .child(layout);
    SemanticTree::new(Node::new("app", Role::Window, "T3 Code").child(shell))
}

fn assert_valid_recipe(name: &str, node: Node) {
    let tree = SemanticTree::new(Node::new("app", Role::Window, "Chat").child(node));
    let issues = validate_tree_props(&tree);
    assert!(
        issues.is_empty(),
        "{name} produced strict prop diagnostics: {issues:#?}"
    );
}

#[test]
fn every_recipe_tree_passes_strict_prop_validation() {
    assert_valid_recipe("user_message", chat::user_message("u-1", "Hello"));
    assert_valid_recipe(
        "assistant_message",
        chat::assistant_message("a-1", ASSISTANT_MARKDOWN),
    );
    assert_valid_recipe(
        "message_list",
        chat::message_list("messages", conversation()),
    );
    assert_valid_recipe("composer", chat::composer("composer", "Draft"));
    assert_valid_recipe(
        "sidebar",
        chat::sidebar("sidebar", "T3 Code", conversation_items()),
    );

    let issues = validate_tree_props(&workspace_tree());
    assert!(
        issues.is_empty(),
        "combined workspace tree diagnostics: {issues:#?}"
    );
}

#[test]
fn every_recipe_node_passes_theme_style_validation() {
    let theme = Theme::shadcn_zinc();
    let tree = workspace_tree();
    for (node, _depth) in tree.root.flatten() {
        let diagnostics = validate_node_style(node, &theme);
        assert!(
            diagnostics.is_empty(),
            "node `{}` ({:?}) has style diagnostics: {diagnostics:#?}",
            node.id,
            node.role
        );
    }
}

#[test]
fn representative_html_render_has_expected_hooks_text_and_classes() {
    let tree = workspace_tree();
    let options = RenderOptions::default();
    let html = render_document_checked(&tree, &options).expect("workspace tree is strict-valid");
    assert_eq!(html, render_document(&tree, &options));

    // Node hooks and recipe structure.
    assert!(html.contains(r#"data-node="sidebar""#));
    assert!(html.contains(r#"data-node="sidebar/title""#));
    assert!(html.contains(r#"data-node="messages""#));
    assert!(html.contains(r#"data-node="user-1/bubble""#));
    assert!(html.contains(r#"data-node="user-1/text""#));
    assert!(html.contains(r#"data-node="assistant-1/bubble""#));
    assert!(html.contains(r#"data-node="assistant-1/content""#));
    assert!(html.contains(r#"data-node="composer""#));
    assert!(html.contains(r#"data-node="composer/input""#));
    assert!(html.contains(r#"data-node="composer/model""#));
    assert!(html.contains(r#"data-node="composer/attach""#));
    assert!(html.contains(r#"data-node="composer/stop""#));
    assert!(html.contains(r#"data-node="composer/send""#));

    // Expected role classes from the HTML renderer.
    assert!(html.contains(r#"class="trel-stack""#));
    assert!(html.contains(r#"class="g-row""#));
    assert!(html.contains(r#"class="body-text""#));
    assert!(html.contains(r#"class="trel-richtext""#));
    assert!(html.contains(r#"class="textarea"#));
    assert!(html.contains(r#"class="select"#));
    assert!(html.contains(r#"class="trel-spacer""#));
    assert!(html.contains(r#"class="icon-btn"#));
    assert!(html.contains(r#"class="btn"#));

    // Copy, markdown chat fences and composer content are rendered.
    assert!(html.contains("Can you wire the streaming chat workspace?"));
    assert!(html.contains("Keep the composer schema-valid and add a stop button."));
    assert!(html.contains("Workspace layout"));
    assert!(html.contains("trel-chat-block"));
    assert!(html.contains("trel-codeblock"));
    assert!(html.contains("T3 Code"));
    assert!(html.contains("Attach files"));
    assert!(html.contains("Stop generating"));
    assert!(html.contains("Send"));

    // Explicit token styles are emitted inline on recipe nodes.
    let user_bubble = opening_tag_for(&html, "user-1/bubble");
    assert!(user_bubble.contains("background:#18181B"));
    assert!(user_bubble.contains("color:#FAFAFA"));
    assert!(user_bubble.contains("border-radius:10px"));
    let assistant_bubble = opening_tag_for(&html, "assistant-1/bubble");
    assert!(assistant_bubble.contains("background:#FFFFFF"));
    assert!(assistant_bubble.contains("color:#09090B"));
    assert!(assistant_bubble.contains("border:1px solid #E4E4E7"));
}

fn opening_tag_for<'a>(html: &'a str, node_id: &str) -> &'a str {
    let needle = format!(r#"data-node="{node_id}""#);
    let index = html
        .find(&needle)
        .unwrap_or_else(|| panic!("missing data-node hook for `{node_id}`"));
    let start = html[..index].rfind('<').expect("opening tag start");
    let end = index + html[index..].find('>').expect("opening tag end") + 1;
    &html[start..end]
}

#[test]
fn light_and_dark_resolvers_differ_for_token_styles() {
    let theme = Theme::shadcn_zinc();
    let tree = workspace_tree();
    let light_resolver = StyleResolver::new(&theme, ThemeScheme::Light);
    let dark_resolver = StyleResolver::new(&theme, ThemeScheme::Dark);

    let user_bubble = tree.find("user-1/bubble").expect("user bubble");
    let light = light_resolver.resolve_node(user_bubble);
    let dark = dark_resolver.resolve_node(user_bubble);
    let light_bg = match light.background.expect("light background") {
        CompiledBackground::Color(color) => color.to_hex(),
        other => panic!("expected solid background, got {other:?}"),
    };
    let dark_bg = match dark.background.expect("dark background") {
        CompiledBackground::Color(color) => color.to_hex(),
        other => panic!("expected solid background, got {other:?}"),
    };
    assert_ne!(light_bg, dark_bg);
    assert_eq!(
        light_bg,
        theme
            .resolve_token("accent.default", false)
            .expect("light accent.default")
            .to_ascii_uppercase()
    );
    assert_eq!(
        dark_bg,
        theme
            .resolve_token("accent.default", true)
            .expect("dark accent.default")
            .to_ascii_uppercase()
    );

    let light_fg = light.foreground.expect("light foreground").to_hex();
    let dark_fg = dark.foreground.expect("dark foreground").to_hex();
    assert_ne!(light_fg, dark_fg);

    let assistant_bubble = tree.find("assistant-1/bubble").expect("assistant bubble");
    let light_surface = light_resolver.resolve_node(assistant_bubble);
    let dark_surface = dark_resolver.resolve_node(assistant_bubble);
    let light_surface = match light_surface.background.expect("light surface") {
        CompiledBackground::Color(color) => color.to_hex(),
        other => panic!("expected solid background, got {other:?}"),
    };
    let dark_surface = match dark_surface.background.expect("dark surface") {
        CompiledBackground::Color(color) => color.to_hex(),
        other => panic!("expected solid background, got {other:?}"),
    };
    assert_ne!(light_surface, dark_surface);
}
