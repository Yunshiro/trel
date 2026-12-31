//! Chat recipe contract tests.
//!
//! Verifies that the built-in `trel_core::recipes::chat` builders produce
//! strict-schema-valid semantic trees, resolve cleanly through the theme style
//! pipeline in both schemes, and render the expected HTML hooks and classes.

use trel_core::recipes::chat;
use trel_core::recipes::chat::ComposerState;
use trel_core::{validate_tree_props, Action, Dimension, Node, NodeStyle, Role, SemanticTree};
use trel_render_html::{render_document, render_document_checked, RenderOptions};
use trel_theme::{
    validate_node_style, CompiledBackground, CompiledStyle, ResolvedColor, StyleResolver, Theme,
    ThemeScheme,
};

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
        chat::assistant_streaming_message(
            "assistant-streaming",
            "Streaming the final polish for the composer toolbar.",
        ),
        chat::reasoning_block(
            "reasoning-1",
            "Planner",
            "Split the composer into input, attachments and toolbar.",
            true,
        ),
        chat::tool_call_block(
            "tool-1",
            "read_file",
            "done · 12ms",
            r#"{"path":"crates/trel-core/src/recipes.rs"}"#,
            true,
        ),
        chat::file_patch_block(
            "patch-1",
            "crates/trel-core/src/recipes.rs",
            "--- a/crates/trel-core/src/recipes.rs\n+++ b/crates/trel-core/src/recipes.rs",
            false,
        ),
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

#[test]
fn extended_chat_recipes_validate_strictly_and_resolve_in_light_and_dark() {
    let theme = Theme::shadcn_zinc();
    let recipes = vec![
        (
            "attachment_item",
            chat::attachment_item("attachment-1", "notes.md", "12 KB · Markdown"),
        ),
        (
            "assistant_streaming_message",
            chat::assistant_streaming_message("streaming-1", "Streaming response body"),
        ),
        (
            "reasoning_block",
            chat::reasoning_block(
                "reasoning-1",
                "Planner",
                "Keep the composer schema-valid.",
                true,
            ),
        ),
        (
            "tool_call_block",
            chat::tool_call_block(
                "tool-1",
                "read_file",
                "done",
                r#"{"path":"crates/trel-core/src/recipes.rs"}"#,
                false,
            ),
        ),
        (
            "file_patch_block",
            chat::file_patch_block(
                "patch-1",
                "crates/trel-core/src/recipes.rs",
                "--- a/crates/trel-core/src/recipes.rs\n+++ b/crates/trel-core/src/recipes.rs",
                true,
            ),
        ),
        (
            "composer_idle",
            chat::composer_with_state("composer-idle", "Draft", ComposerState::idle()),
        ),
        (
            "composer_streaming",
            chat::composer_with_state("composer-busy", "Draft", ComposerState::streaming()),
        ),
        (
            "composer_disabled",
            chat::composer_with_state("composer-disabled", "Draft", ComposerState::disabled()),
        ),
        (
            "composer_attachments",
            chat::composer_with_attachments(
                "composer-attach",
                "Draft",
                vec![
                    chat::attachment_item("composer-attach/file-1", "notes.md", "12 KB"),
                    chat::attachment_item("composer-attach/file-2", "lib.rs", "4 KB"),
                ],
                ComposerState::streaming(),
            ),
        ),
    ];

    for (name, node) in &recipes {
        assert_valid_recipe(name, node.clone());

        for (child, _) in node.flatten() {
            let diagnostics = validate_node_style(child, &theme);
            assert!(
                diagnostics.is_empty(),
                "{name}: node `{}` ({:?}) has style diagnostics: {diagnostics:#?}",
                child.id,
                child.role
            );
        }

        let root_token = match name {
            &"attachment_item" | &"reasoning_block" | &"tool_call_block" | &"file_patch_block" => {
                Some("surface.subtle")
            }
            other if other.starts_with("composer_") => Some("surface.raised"),
            _ => None,
        };
        for (scheme, dark) in [(ThemeScheme::Light, false), (ThemeScheme::Dark, true)] {
            let resolver = StyleResolver::new(&theme, scheme);
            for (child, _) in node.flatten() {
                let compiled = resolver.resolve_node(child);
                assert!(
                    compiled == resolver.resolve_node(child),
                    "{name}: style resolution must be deterministic for `{}`",
                    child.id
                );
            }
            if let Some(token) = root_token {
                let compiled = resolver.resolve_node(node);
                assert_resolved_token(
                    solid_background(&compiled),
                    &theme,
                    token,
                    dark,
                    &format!("{name} root background"),
                );
            }
        }
    }
}

#[test]
fn composer_states_toggle_controls_and_attachment_row() {
    let idle = chat::composer_with_state("composer-idle", "Draft", ComposerState::idle());
    assert!(
        idle.find("composer-idle/input")
            .expect("input")
            .state
            .enabled
    );
    assert!(
        !idle
            .find("composer-idle/input")
            .expect("input")
            .state
            .read_only
    );
    assert!(!idle.find("composer-idle/stop").expect("stop").state.enabled);
    assert!(idle.find("composer-idle/send").expect("send").state.enabled);
    assert!(!idle.find("composer-idle/send").expect("send").state.busy);
    let idle_model = idle.find("composer-idle/model").expect("model");
    assert!(idle_model.state.enabled);
    assert_eq!(idle_model.variant.as_deref(), Some("compact"));

    let busy = chat::composer_with_state("composer-busy", "Draft", ComposerState::streaming());
    assert!(
        busy.find("composer-busy/input")
            .expect("input")
            .state
            .read_only
    );
    assert!(
        busy.find("composer-busy/input")
            .expect("input")
            .state
            .enabled
    );
    assert!(busy.find("composer-busy/stop").expect("stop").state.enabled);
    assert!(
        busy.find("composer-busy/attach")
            .expect("attach")
            .state
            .enabled
    );
    let send = busy.find("composer-busy/send").expect("send");
    assert!(send.state.busy);
    assert!(!send.state.enabled);

    let disabled =
        chat::composer_with_state("composer-disabled", "Draft", ComposerState::disabled());
    for id in [
        "composer-disabled/input",
        "composer-disabled/model",
        "composer-disabled/attach",
        "composer-disabled/stop",
        "composer-disabled/send",
    ] {
        let node = disabled.find(id).unwrap_or_else(|| panic!("missing {id}"));
        assert!(!node.state.enabled, "{id} must be disabled");
    }
    assert!(
        !disabled
            .find("composer-disabled/send")
            .expect("send")
            .state
            .busy
    );

    let with_attachments = chat::composer_with_attachments(
        "composer-attach",
        "Draft",
        vec![
            chat::attachment_item("composer-attach/file-1", "notes.md", "12 KB · Markdown"),
            chat::attachment_item("composer-attach/file-2", "lib.rs", "4 KB · Rust"),
        ],
        ComposerState::streaming(),
    );
    let row = with_attachments
        .find("composer-attach/attachments")
        .expect("attachments row");
    assert_eq!(row.role, Role::Wrap);
    assert_eq!(row.children.len(), 2);
    let first = with_attachments
        .find("composer-attach/file-1")
        .expect("first attachment");
    assert_eq!(first.role, Role::ListItem);
    assert_eq!(first.label, "notes.md");
    assert_eq!(first.description.as_deref(), Some("12 KB · Markdown"));
    assert!(first.actions.contains(&Action::Click));
    assert_valid_recipe("composer_with_attachments", with_attachments);
}

#[test]
fn chat_workspace_recipe_resolves_in_light_and_dark() {
    let theme = Theme::shadcn_zinc();
    let tree = workspace_tree();
    let issues = validate_tree_props(&tree);
    assert!(issues.is_empty(), "workspace issues: {issues:#?}");

    for (scheme, dark) in [(ThemeScheme::Light, false), (ThemeScheme::Dark, true)] {
        let resolver = StyleResolver::new(&theme, scheme);
        for (node, _) in tree.root.flatten() {
            let diagnostics = validate_node_style(node, &theme);
            assert!(
                diagnostics.is_empty(),
                "node `{}` ({:?}) has style diagnostics: {diagnostics:#?}",
                node.id,
                node.role
            );
            let compiled = resolver.resolve_node(node);
            if node.id == "assistant-streaming/status/text" {
                assert_eq!(
                    compiled.foreground.expect("status foreground").to_hex(),
                    ResolvedColor::parse(
                        theme
                            .resolve_token("text.secondary", dark)
                            .expect("text.secondary")
                    )
                    .expect("parse text.secondary")
                    .to_hex()
                );
            }
        }
    }
}

fn solid_background(compiled: &CompiledStyle) -> ResolvedColor {
    match compiled
        .background
        .as_ref()
        .expect("expected resolved background")
    {
        CompiledBackground::Color(color) => *color,
        other => panic!("expected solid background, got {other:?}"),
    }
}

fn assert_resolved_token(
    actual: ResolvedColor,
    theme: &Theme,
    token: &str,
    dark: bool,
    label: &str,
) {
    let expected = ResolvedColor::parse(
        theme
            .resolve_token(token, dark)
            .unwrap_or_else(|| panic!("missing theme token `{token}`")),
    )
    .unwrap_or_else(|| panic!("cannot parse theme token `{token}`"));
    assert_eq!(
        actual.to_hex(),
        expected.to_hex(),
        "{label} must resolve to {token} (dark={dark})"
    );
}

fn relative_luminance(color: ResolvedColor) -> f32 {
    let channel = |value: u8| {
        let normalized = f32::from(value) / 255.0;
        if normalized <= 0.03928 {
            normalized / 12.92
        } else {
            ((normalized + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

fn contrast_ratio(foreground: ResolvedColor, background: ResolvedColor) -> f32 {
    let foreground = relative_luminance(foreground);
    let background = relative_luminance(background);
    let (light, dark) = if foreground >= background {
        (foreground, background)
    } else {
        (background, foreground)
    };
    (light + 0.05) / (dark + 0.05)
}

#[test]
fn chat_message_contrast_tokens_hold_in_light_and_dark() {
    let theme = Theme::shadcn_zinc();
    let tree = workspace_tree();

    for (scheme, dark) in [(ThemeScheme::Light, false), (ThemeScheme::Dark, true)] {
        let resolver = StyleResolver::new(&theme, scheme);
        let user_bubble = resolver.resolve_node(tree.find("user-1/bubble").expect("user bubble"));
        let user_background = solid_background(&user_bubble);
        let user_foreground = user_bubble.foreground.expect("user bubble foreground");
        assert_resolved_token(
            user_background,
            &theme,
            "accent.default",
            dark,
            "user bubble bg",
        );
        assert_resolved_token(
            user_foreground,
            &theme,
            "accent.ink",
            dark,
            "user bubble fg",
        );
        let user_text = resolver.resolve_node(tree.find("user-1/text").expect("user text"));
        assert_resolved_token(
            user_text.foreground.expect("user text foreground"),
            &theme,
            "accent.ink",
            dark,
            "user message text",
        );
        assert!(
            contrast_ratio(user_foreground, user_background) >= 4.5,
            "user message contrast below 4.5 in {scheme:?}"
        );

        let assistant_bubble =
            resolver.resolve_node(tree.find("assistant-1/bubble").expect("assistant bubble"));
        let assistant_background = solid_background(&assistant_bubble);
        let assistant_foreground = assistant_bubble
            .foreground
            .expect("assistant bubble foreground");
        assert_resolved_token(
            assistant_background,
            &theme,
            "surface.raised",
            dark,
            "assistant bubble bg",
        );
        assert_resolved_token(
            assistant_foreground,
            &theme,
            "text.primary",
            dark,
            "assistant bubble fg",
        );
        let assistant_content =
            resolver.resolve_node(tree.find("assistant-1/content").expect("assistant content"));
        assert_resolved_token(
            assistant_content.foreground.expect("assistant content fg"),
            &theme,
            "text.primary",
            dark,
            "assistant content fg",
        );
        assert!(
            contrast_ratio(assistant_foreground, assistant_background) >= 4.5,
            "assistant message contrast below 4.5 in {scheme:?}"
        );
        let assistant_text_color = assistant_content
            .text
            .as_ref()
            .and_then(|text| text.color)
            .unwrap_or(assistant_content.foreground.expect("content fg"));
        assert!(
            contrast_ratio(assistant_text_color, assistant_background) >= 4.5,
            "assistant text contrast below 4.5 in {scheme:?}"
        );

        // Composer surface and input remain readable in both schemes.
        let composer = resolver.resolve_node(tree.find("composer").expect("composer"));
        let composer_bg = solid_background(&composer);
        let composer_fg = composer.foreground.expect("composer foreground");
        assert_resolved_token(composer_bg, &theme, "surface.raised", dark, "composer bg");
        assert_resolved_token(composer_fg, &theme, "text.primary", dark, "composer fg");
        assert!(
            contrast_ratio(composer_fg, composer_bg) >= 4.5,
            "composer contrast below 4.5 in {scheme:?}"
        );
        let input = resolver.resolve_node(tree.find("composer/input").expect("composer input"));
        assert_resolved_token(
            solid_background(&input),
            &theme,
            "surface.canvas",
            dark,
            "composer input bg",
        );
        assert!(
            contrast_ratio(
                input.foreground.expect("input fg"),
                solid_background(&input)
            ) >= 4.5,
            "composer input contrast below 4.5 in {scheme:?}"
        );
    }
}
