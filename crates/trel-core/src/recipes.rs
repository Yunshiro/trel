//! Reusable semantic composition recipes built from existing [`Role`]s and
//! [`NodeStyle`] token overrides.
//!
//! Recipes return plain [`Node`] trees. Callers keep ownership of ids, labels,
//! actions and host state, and can splice recipe nodes into any
//! `Window`/`Scaffold`/`Screen` tree. Style fields reference built-in semantic
//! theme tokens (`accent.default`, `surface.raised`, `border.default`,
//! `radius.lg`, `space.md`, ...), so light and dark schemes resolve without
//! hard-coded palette values.
//!
//! All recipe trees pass [`crate::validate_tree_props`] (strict schema
//! validation) and `trel_theme::validate_node_style` with the built-in
//! shadcn/ui Zinc theme.

use crate::builders::{ButtonBuilder, ComboboxBuilder, IconButtonBuilder, TextareaBuilder};
use crate::{
    Action, Align, AlignSelf, Border, BorderSides, ColorRef, Dimension, Edges, FontSize, Justify,
    LineHeight, Node, NodeStyle, Radius, Role, ShadowRef, StyleState, TextStyle,
};

/// Builders for chat-domain semantic compositions.
pub mod chat {
    use super::*;

    /// Maximum height used by [`message_list`] when it virtualizes messages.
    pub const MESSAGE_LIST_MAX_HEIGHT: u32 = 480;

    fn token(name: &str) -> ColorRef {
        ColorRef::token(name)
    }

    fn dim(name: &str) -> Dimension {
        Dimension::Token(name.to_string())
    }

    fn clear_color() -> ColorRef {
        token("surface.canvas").with_alpha(0.0)
    }

    fn clear_border() -> Border {
        Border::all(0.0, clear_color())
    }

    fn body_text(size: &str, weight: u16, line_height: f32) -> TextStyle {
        TextStyle {
            font_size: Some(FontSize::Scale(size.to_string())),
            font_weight: Some(weight),
            line_height: Some(LineHeight::Multiple(line_height)),
            ..TextStyle::default()
        }
    }

    fn user_row_style() -> NodeStyle {
        NodeStyle::new()
            .background(clear_color())
            .foreground(token("text.primary"))
            .border(clear_border())
            .padding(Edges::xy(Dimension::Px(0.0), dim("space.xs")))
            .gap(dim("space.sm"))
            .with_width(Dimension::Percent(100.0))
            .justify(Justify::End)
            .align(Align::Center)
    }

    fn assistant_row_style() -> NodeStyle {
        NodeStyle::new()
            .background(clear_color())
            .foreground(token("text.primary"))
            .border(clear_border())
            .padding(Edges::xy(Dimension::Px(0.0), dim("space.xs")))
            .gap(dim("space.sm"))
            .with_width(Dimension::Percent(100.0))
            .justify(Justify::Start)
            .align(Align::Start)
    }

    fn icon_ghost_style() -> NodeStyle {
        NodeStyle::new()
            .background(clear_color())
            .foreground(token("text.secondary"))
            .border(clear_border())
            .radius(Radius::Token("radius.md".into()))
            .padding(Edges::all(Dimension::Px(0.0)))
            .with_width(Dimension::Px(32.0))
            .with_height(Dimension::Px(32.0))
            .state(
                StyleState::Hover,
                NodeStyle::new()
                    .background(token("surface.hover"))
                    .foreground(token("text.primary")),
            )
            .state(
                StyleState::Pressed,
                NodeStyle::new().background(token("surface.active")),
            )
    }

    /// Right-aligned user message bubble.
    ///
    /// The root `Row` (`id`) spans the available width and aligns its child
    /// Stack bubble (`{id}/bubble`) to the end. The bubble uses the accent
    /// background/foreground tokens, `radius.lg`, padding, and a 78% max width;
    /// the `Text` child (`{id}/text`) carries the message copy.
    pub fn user_message(id: impl Into<String>, content: impl Into<String>) -> Node {
        let id = id.into();
        let bubble_style = NodeStyle::new()
            .background(token("accent.default"))
            .foreground(token("accent.ink"))
            .border(clear_border())
            .radius(Radius::Token("radius.lg".into()))
            .padding(Edges::xy(dim("space.md"), dim("space.sm")))
            .max_width(Dimension::Percent(78.0))
            .align_self(AlignSelf::End)
            .gap(dim("space.xs"));
        let text_style = NodeStyle::new()
            .background(clear_color())
            .foreground(token("accent.ink"))
            .border(clear_border())
            .radius(Radius::Uniform(0.0))
            .padding(Edges::all(Dimension::Px(0.0)))
            .with_width(Dimension::Percent(100.0))
            .text(body_text("sm", 400, 1.5));
        Node::new(id.clone(), Role::Row, "User message")
            .style(user_row_style())
            .child(
                Node::new(format!("{id}/bubble"), Role::Stack, "User message bubble")
                    .style(bubble_style)
                    .child(
                        Node::new(format!("{id}/text"), Role::Text, content.into())
                            .style(text_style),
                    ),
            )
    }

    /// Left-aligned assistant message with markdown `RichText` content.
    ///
    /// The root `Row` (`id`) spans the available width and aligns its child
    /// Stack bubble (`{id}/bubble`) to the start. The bubble uses
    /// `surface.raised`, `border.default`, `radius.lg`, padding, and an 88% max
    /// width; the `RichText` child (`{id}/content`) holds the markdown source.
    pub fn assistant_message(id: impl Into<String>, content: impl Into<String>) -> Node {
        assistant_message_impl(id.into(), content.into(), false)
    }

    /// Streaming assistant message with a live footer.
    ///
    /// Identical bubble geometry/token choices to [`assistant_message`] plus a
    /// `{id}/status` row containing a `Spinner` (`{id}/status/spinner`) and a
    /// `Status` line (`{id}/status/text`). Callers update the tree when the
    /// stream finishes and switch to [`assistant_message`].
    pub fn assistant_streaming_message(id: impl Into<String>, content: impl Into<String>) -> Node {
        assistant_message_impl(id.into(), content.into(), true)
    }

    fn assistant_message_impl(id: String, content: String, streaming: bool) -> Node {
        let bubble_style = NodeStyle::new()
            .background(token("surface.raised"))
            .foreground(token("text.primary"))
            .border(Border::all(1.0, token("border.default")))
            .radius(Radius::Token("radius.lg".into()))
            .padding(Edges::all(dim("space.md")))
            .max_width(Dimension::Percent(88.0))
            .align_self(AlignSelf::Start)
            .gap(dim("space.xs"));
        let content_style = NodeStyle::new()
            .background(clear_color())
            .foreground(token("text.primary"))
            .border(clear_border())
            .radius(Radius::Uniform(0.0))
            .padding(Edges::all(Dimension::Px(0.0)))
            .min_height(Dimension::Px(0.0))
            .with_width(Dimension::Percent(100.0))
            .text(body_text("sm", 400, 1.6));
        let mut bubble = Node::new(
            format!("{id}/bubble"),
            Role::Stack,
            "Assistant message bubble",
        )
        .style(bubble_style)
        .child(
            Node::new(
                format!("{id}/content"),
                Role::RichText,
                "Assistant response",
            )
            .value(content)
            .style(content_style),
        );
        if streaming {
            let footer_style = NodeStyle::new()
                .background(clear_color())
                .foreground(token("text.secondary"))
                .border(clear_border())
                .padding(Edges::all(Dimension::Px(0.0)))
                .gap(dim("space.xs"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center)
                .justify(Justify::Start);
            let status_style = NodeStyle::new()
                .background(clear_color())
                .foreground(token("text.secondary"))
                .border(clear_border())
                .radius(Radius::Uniform(0.0))
                .padding(Edges::all(Dimension::Px(0.0)))
                .text(body_text("xs", 400, 1.35));
            let spinner_style = NodeStyle::new()
                .background(clear_color())
                .foreground(token("text.secondary"))
                .border(clear_border());
            bubble = bubble.child(
                Node::new(format!("{id}/status"), Role::Row, "Streaming status")
                    .style(footer_style)
                    .child(
                        Node::new(
                            format!("{id}/status/spinner"),
                            Role::Spinner,
                            "Generating response",
                        )
                        .style(spinner_style),
                    )
                    .child(
                        Node::new(
                            format!("{id}/status/text"),
                            Role::Status,
                            "Streaming response",
                        )
                        .style(status_style),
                    ),
            );
        }
        Node::new(id.clone(), Role::Row, "Assistant message")
            .style(assistant_row_style())
            .child(bubble)
    }

    /// Attachment chip/list item used above the composer or inside a message.
    ///
    /// A `ListItem` (`id`) showing `name` with `meta` as its description, an
    /// optional `click` action and `surface.subtle` / `surface.hover` token
    /// styling.
    pub fn attachment_item(
        id: impl Into<String>,
        name: impl Into<String>,
        meta: impl Into<String>,
    ) -> Node {
        let style = NodeStyle::new()
            .background(token("surface.subtle"))
            .foreground(token("text.primary"))
            .border(Border::all(1.0, token("border.default")))
            .radius(Radius::Token("radius.md".into()))
            .padding(Edges::xy(dim("space.sm"), dim("space.xs")))
            .gap(dim("space.xs"))
            .text(body_text("sm", 400, 1.35))
            .state(
                StyleState::Hover,
                NodeStyle::new().background(token("surface.hover")),
            )
            .state(
                StyleState::Selected,
                NodeStyle::new().background(token("surface.selected")),
            );
        Node::new(id, Role::ListItem, name)
            .description(meta)
            .action(Action::Click)
            .style(style)
    }

    fn transcript_block_style() -> NodeStyle {
        NodeStyle::new()
            .background(token("surface.subtle"))
            .foreground(token("text.primary"))
            .border(Border::all(1.0, token("border.default")))
            .radius(Radius::Token("radius.md".into()))
            .padding(Edges::all(dim("space.sm")))
            .gap(dim("space.xs"))
            .with_width(Dimension::Percent(100.0))
            .text(body_text("sm", 500, 1.35))
    }

    fn transcript_body_style() -> NodeStyle {
        NodeStyle::new()
            .background(clear_color())
            .foreground(token("text.secondary"))
            .border(clear_border())
            .radius(Radius::Uniform(0.0))
            .padding(Edges::all(Dimension::Px(0.0)))
            .with_width(Dimension::Percent(100.0))
            .text(body_text("sm", 400, 1.6))
    }

    /// Collapsible reasoning transcript block (`ExpansionTile` + `RichText`).
    ///
    /// `id` is the `ExpansionTile`, `{id}/content` is the markdown body, and
    /// `expanded` sets the initial open state.
    pub fn reasoning_block(
        id: impl Into<String>,
        title: impl Into<String>,
        content: impl Into<String>,
        expanded: bool,
    ) -> Node {
        let id = id.into();
        let body = Node::new(format!("{id}/content"), Role::RichText, "Reasoning content")
            .value(content)
            .style(transcript_body_style());
        Node::new(id, Role::ExpansionTile, title)
            .description("Reasoning")
            .expanded(expanded)
            .action(Action::Click)
            .style(transcript_block_style())
            .child(body)
    }

    /// Collapsible tool-call block (`ExpansionTile` + `CodeViewer`).
    ///
    /// `detail` is the short header description (for example the tool status)
    /// and `output` is the tool result rendered as code.
    pub fn tool_call_block(
        id: impl Into<String>,
        title: impl Into<String>,
        detail: impl Into<String>,
        output: impl Into<String>,
        expanded: bool,
    ) -> Node {
        let id = id.into();
        let body = Node::new(format!("{id}/output"), Role::CodeViewer, "Tool output").value(output);
        Node::new(id, Role::ExpansionTile, title)
            .description(detail)
            .expanded(expanded)
            .action(Action::Click)
            .style(transcript_block_style())
            .child(body)
    }

    /// Collapsible file-patch block (`ExpansionTile` + diff `CodeViewer`).
    ///
    /// `path` is the changed file path; the patch source is rendered in a
    /// `diff`-flagged `CodeViewer` (`{id}/patch`).
    pub fn file_patch_block(
        id: impl Into<String>,
        path: impl Into<String>,
        patch: impl Into<String>,
        expanded: bool,
    ) -> Node {
        let id = id.into();
        let body = Node::new(format!("{id}/patch"), Role::CodeViewer, "File patch")
            .value(patch)
            .description("diff");
        Node::new(id, Role::ExpansionTile, path)
            .description("File patch")
            .expanded(expanded)
            .action(Action::Click)
            .style(transcript_block_style())
            .child(body)
    }

    /// Virtualized chat message list.
    ///
    /// Returns a `List` (`id`) holding `messages` with the schema-valid
    /// `virtual max-h=480` description tokens and a full-width flex column
    /// style. The GPUI virtual list also recognizes `stick-bottom` (plus
    /// `item-h`/`overscan`), but those tokens are not declared by the core
    /// `List` schema and would fail strict `validate_tree_props`;
    /// [`MESSAGE_LIST_MAX_HEIGHT`] matches the `max-h` value used here.
    pub fn message_list(id: impl Into<String>, messages: Vec<Node>) -> Node {
        let style = NodeStyle::new()
            .background(clear_color())
            .foreground(token("text.primary"))
            .border(clear_border())
            .padding(Edges::xy(dim("space.sm"), dim("space.xs")))
            .gap(dim("space.sm"))
            .with_width(Dimension::Percent(100.0))
            .flex_1(true);
        Node::new(id, Role::List, "Chat messages")
            .description(format!("virtual max-h={MESSAGE_LIST_MAX_HEIGHT}"))
            .style(style)
            .children(messages)
    }

    /// Composer interaction state used by [`composer_with_state`] and
    /// [`composer_with_attachments`].
    ///
    /// * `busy` — an assistant response is streaming: the textarea becomes
    ///   read-only, the stop button is enabled and the send button reports
    ///   `busy` + disabled.
    /// * `disabled` — the whole composer is disabled (input, model picker and
    ///   all action buttons).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ComposerState {
        pub busy: bool,
        pub disabled: bool,
    }

    impl ComposerState {
        pub const fn idle() -> Self {
            Self {
                busy: false,
                disabled: false,
            }
        }

        pub const fn streaming() -> Self {
            Self {
                busy: true,
                disabled: false,
            }
        }

        pub const fn disabled() -> Self {
            Self {
                busy: false,
                disabled: true,
            }
        }
    }

    /// Complete composer block with textarea, model picker and action toolbar.
    ///
    /// The root Stack (`id`) owns the composer surface styling (background,
    /// border, radius, padding, gap, shadow). Children are the `Textarea`
    /// (`{id}/input`), and a toolbar `Row` (`{id}/toolbar`) containing the
    /// model `Combobox` (`{id}/model`), a flex `Spacer` (`{id}/spacer`),
    /// attachment/stop `IconButton`s (`{id}/attach`, `{id}/stop`) and the
    /// accent `Button` (`{id}/send`).
    pub fn composer(id: impl Into<String>, value: impl Into<String>) -> Node {
        composer_with_attachments(id, value, Vec::new(), ComposerState::idle())
    }

    /// Composer block in an explicit [`ComposerState`] (`busy`/`disabled`).
    pub fn composer_with_state(
        id: impl Into<String>,
        value: impl Into<String>,
        state: ComposerState,
    ) -> Node {
        composer_with_attachments(id, value, Vec::new(), state)
    }

    /// Composer block with attachment items and an explicit [`ComposerState`].
    ///
    /// When `attachments` is non-empty a `Wrap` row (`{id}/attachments`) is
    /// inserted between the textarea and toolbar holding the supplied nodes
    /// (typically [`attachment_item`] children).
    pub fn composer_with_attachments(
        id: impl Into<String>,
        value: impl Into<String>,
        attachments: Vec<Node>,
        state: ComposerState,
    ) -> Node {
        let id = id.into();
        let container_style = NodeStyle::new()
            .background(token("surface.raised"))
            .foreground(token("text.primary"))
            .border(Border::all(1.0, token("border.default")))
            .radius(Radius::Token("radius.lg".into()))
            .padding(Edges::all(dim("space.md")))
            .gap(dim("space.sm"))
            .with_width(Dimension::Percent(100.0))
            .shadow(ShadowRef::Elevation(1));
        let input_style = NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(Border::all(1.0, token("border.default")))
            .radius(Radius::Token("radius.md".into()))
            .padding(Edges::xy(dim("space.sm"), dim("space.sm")))
            .min_height(Dimension::Px(72.0))
            .with_width(Dimension::Percent(100.0))
            .text(body_text("sm", 400, 1.5));
        let input = TextareaBuilder::new(format!("{id}/input"), "Message")
            .value(value)
            .hint("Ask anything, @ to mention files")
            .on_change()
            .build()
            .style(input_style);
        let input = if state.busy {
            let mut input = input;
            input.state.read_only = true;
            input
        } else {
            input
        };
        let input = input.enabled(!state.disabled);

        let toolbar_style = NodeStyle::new()
            .background(clear_color())
            .foreground(token("text.primary"))
            .border(clear_border())
            .padding(Edges::all(Dimension::Px(0.0)))
            .gap(dim("space.xs"))
            .with_width(Dimension::Percent(100.0))
            .align(Align::Center)
            .justify(Justify::SpaceBetween);
        let model_style = NodeStyle::new()
            .background(token("surface.canvas"))
            .foreground(token("text.primary"))
            .border(Border::all(1.0, token("border.default")))
            .radius(Radius::Token("radius.md".into()))
            .padding(Edges::xy(dim("space.sm"), dim("space.xs")))
            .with_width(Dimension::Px(180.0))
            .with_height(Dimension::Px(32.0))
            .text(body_text("sm", 400, 1.4));
        let model = ComboboxBuilder::new(format!("{id}/model"), "Model")
            .value("T3 Code")
            .options(["T3 Code", "GPT-5", "Claude Sonnet"])
            .on_select()
            .build()
            .variant("compact")
            .style(model_style)
            .enabled(!state.disabled);
        let spacer = Node::new(format!("{id}/spacer"), Role::Spacer, "")
            .style(NodeStyle::new().flex_1(true));
        let attach = IconButtonBuilder::new(format!("{id}/attach"), "Attach files")
            .icon("upload")
            .ghost()
            .on_click()
            .build()
            .style(icon_ghost_style())
            .enabled(!state.disabled);
        let stop = IconButtonBuilder::new(format!("{id}/stop"), "Stop generating")
            .icon("x")
            .ghost()
            .on_click()
            .build()
            .style(icon_ghost_style())
            .enabled(state.busy && !state.disabled);
        let send_style = NodeStyle::new()
            .background(token("accent.default"))
            .foreground(token("accent.ink"))
            .border(clear_border())
            .radius(Radius::Token("radius.md".into()))
            .padding(Edges::xy(dim("space.md"), dim("space.xs")))
            .with_height(Dimension::Px(32.0))
            .text(body_text("sm", 500, 1.25))
            .state(
                StyleState::Hover,
                NodeStyle::new().background(token("accent.hover")),
            );
        let send = ButtonBuilder::new(format!("{id}/send"), "Send")
            .on_click()
            .build()
            .style(send_style)
            .busy(state.busy)
            .enabled(!state.disabled && !state.busy);
        let toolbar = Node::new(format!("{id}/toolbar"), Role::Row, "Composer toolbar")
            .style(toolbar_style)
            .child(model)
            .child(spacer)
            .child(attach)
            .child(stop)
            .child(send);

        let mut root = Node::new(id.clone(), Role::Stack, "Message composer")
            .style(container_style)
            .child(input);
        if !attachments.is_empty() {
            let attachments_style = NodeStyle::new()
                .background(clear_color())
                .foreground(token("text.primary"))
                .border(clear_border())
                .padding(Edges::all(Dimension::Px(0.0)))
                .gap(dim("space.xs"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center)
                .justify(Justify::Start);
            root = root.child(
                Node::new(format!("{id}/attachments"), Role::Wrap, "Attachments")
                    .style(attachments_style)
                    .children(attachments),
            );
        }
        root.child(toolbar)
    }

    /// Conversation sidebar with a title and scrollable conversation list.
    ///
    /// The root Stack (`id`) is a 260px-wide full-height column using
    /// `sidebar.bg`/`sidebar.fg` and a right `sidebar.border` edge. Children
    /// are a `Heading` (`{id}/title`) and a flex `List` (`{id}/conversations`)
    /// holding `conversations` (typically `ListItem` nodes).
    pub fn sidebar(
        id: impl Into<String>,
        title: impl Into<String>,
        conversations: Vec<Node>,
    ) -> Node {
        let id = id.into();
        let container_style = NodeStyle::new()
            .background(token("sidebar.bg"))
            .foreground(token("sidebar.fg"))
            .border(Border {
                width: Some(1.0),
                color: Some(token("sidebar.border")),
                style: None,
                sides: Some(BorderSides {
                    top: false,
                    right: true,
                    bottom: false,
                    left: false,
                }),
            })
            .padding(Edges::all(dim("space.md")))
            .gap(dim("space.sm"))
            .with_width(Dimension::Px(260.0))
            .with_height(Dimension::Percent(100.0))
            .shrink(0.0);
        let title_style = NodeStyle::new()
            .foreground(token("sidebar.fg"))
            .text(TextStyle {
                font_size: Some(FontSize::Scale("lg".into())),
                font_weight: Some(600),
                line_height: Some(LineHeight::Multiple(1.2)),
                ..TextStyle::default()
            });
        let list_style = NodeStyle::new()
            .foreground(token("sidebar.fg"))
            .padding(Edges::all(Dimension::Px(0.0)))
            .gap(dim("space.xs"))
            .with_width(Dimension::Percent(100.0))
            .flex_1(true);
        Node::new(id.clone(), Role::Stack, "Conversations sidebar")
            .style(container_style)
            .child(Node::new(format!("{id}/title"), Role::Heading, title.into()).style(title_style))
            .child(
                Node::new(format!("{id}/conversations"), Role::List, "Conversations")
                    .style(list_style)
                    .children(conversations),
            )
    }
}
