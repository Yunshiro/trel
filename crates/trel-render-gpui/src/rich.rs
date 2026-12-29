//! Structured Markdown rendering helpers for native `RichText`.
//!
//! Reuses the shared `trel-render-html::markdown` parser so native and HTML
//! previews consume the exact same block/inline model. Rendering maps the
//! structured blocks to GPUI elements; no HTML is ever emitted or interpreted.

use gpui::{div, prelude::*, px, AnyElement, SharedString};
use trel_render_html::markdown::{
    Block, ChatBlock, ChatStatus, Inline, ListItem as MdListItem, ListKind, TableAlignment,
};

use crate::components::render::styled_text;
use crate::text::TypeScale;
use crate::theme::{Color, ResolvedTheme};

fn inline_color(theme: &ResolvedTheme) -> Color {
    theme.colors.accent_dot
}

fn render_inlines(inlines: &[Inline], theme: &ResolvedTheme) -> Vec<AnyElement> {
    let mut out = Vec::new();
    for inline in inlines {
        match inline {
            Inline::Text(text) => {
                if !text.is_empty() {
                    out.push(
                        styled_text(
                            div().child(SharedString::from(text.clone())),
                            theme,
                            TypeScale::Body,
                            theme.colors.ink,
                        )
                        .into_any_element(),
                    );
                }
            }
            Inline::Code(code) => {
                out.push(
                    styled_text(
                        div()
                            .px(px(4.0))
                            .rounded(px(theme.radii.sm))
                            .bg(theme.colors.subtle.to_gpui())
                            .child(SharedString::from(code.clone())),
                        theme,
                        TypeScale::Mono,
                        theme.colors.ink,
                    )
                    .into_any_element(),
                );
            }
            Inline::SoftBreak => {
                out.push(
                    styled_text(
                        div().child(SharedString::from("\n")),
                        theme,
                        TypeScale::Body,
                        theme.colors.ink,
                    )
                    .into_any_element(),
                );
            }
            Inline::Emphasis(children) => {
                let element = styled_text(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .italic()
                        .children(render_inlines(children, theme)),
                    theme,
                    TypeScale::Body,
                    theme.colors.ink,
                );
                out.push(element.into_any_element());
            }
            Inline::Strong(children) => {
                out.push(
                    styled_text(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .font(theme.fonts.body.font(700))
                            .children(render_inlines(children, theme)),
                        theme,
                        TypeScale::Body,
                        theme.colors.ink,
                    )
                    .into_any_element(),
                );
            }
            Inline::Strikethrough(children) => {
                out.push(
                    styled_text(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .line_through()
                            .children(render_inlines(children, theme)),
                        theme,
                        TypeScale::Body,
                        theme.colors.ink_muted,
                    )
                    .into_any_element(),
                );
            }
            Inline::Link { label, href } => {
                let mut row = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .children(render_inlines(label, theme));
                row = row.child(
                    styled_text(
                        div().child(SharedString::from(format!(" ({href})"))),
                        theme,
                        TypeScale::Caption,
                        theme.colors.ink_muted,
                    )
                    .into_any_element(),
                );
                out.push(
                    styled_text(row, theme, TypeScale::Body, inline_color(theme))
                        .into_any_element(),
                );
            }
        }
    }
    out
}

fn render_inline_block(inlines: &[Inline], theme: &ResolvedTheme) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .children(render_inlines(inlines, theme))
        .into_any_element()
}

fn render_list_item(
    item: &MdListItem,
    marker: String,
    theme: &ResolvedTheme,
    depth: usize,
) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(theme.spacing.xs))
        .pl(px(depth as f32 * theme.spacing.lg))
        .child(styled_text(
            div().min_w(px(18.0)).child(SharedString::from(marker)),
            theme,
            TypeScale::Body,
            theme.colors.ink_muted,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .flex_1()
                .child(render_inline_block(&item.content, theme)),
        );
    if !item.blocks.is_empty() {
        let nested: Vec<AnyElement> = item
            .blocks
            .iter()
            .map(|block| render_block(block, theme, depth + 1))
            .collect();
        row = row.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .flex_1()
                .children(nested),
        );
    }
    row.into_any_element()
}

fn render_block(block: &Block, theme: &ResolvedTheme, depth: usize) -> AnyElement {
    match block {
        Block::Heading { level, content } => {
            let scale = match level {
                1 => TypeScale::Display,
                2 => TypeScale::Heading,
                3 => TypeScale::Title,
                _ => TypeScale::Label,
            };
            styled_text(
                div().w_full().child(render_inline_block(content, theme)),
                theme,
                scale,
                theme.colors.ink,
            )
            .into_any_element()
        }
        Block::Paragraph { content } => styled_text(
            div().w_full().child(render_inline_block(content, theme)),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        )
        .into_any_element(),
        Block::List(list) => {
            let mut column = div().flex().flex_col().gap(px(theme.spacing.xs)).w_full();
            for (index, item) in list.items.iter().enumerate() {
                let marker = match list.kind {
                    ListKind::Unordered => "•".to_string(),
                    ListKind::Ordered => format!("{}.", list.start.unwrap_or(1) + index as u64),
                };
                column = column.child(render_list_item(item, marker, theme, depth));
            }
            column.into_any_element()
        }
        Block::BlockQuote { blocks } => div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .pl(px(theme.spacing.md))
            .border_l_2()
            .border_color(theme.colors.hairline.to_hsla())
            .children(blocks.iter().map(|block| render_block(block, theme, depth)))
            .into_any_element(),
        Block::CodeBlock { language, code } => {
            let mut panel = div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .w_full()
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .bg(theme.colors.subtle.to_gpui())
                .p(px(theme.spacing.sm));
            if let Some(language) = language.as_deref().filter(|lang| !lang.is_empty()) {
                panel = panel.child(styled_text(
                    div().child(SharedString::from(language.to_string())),
                    theme,
                    TypeScale::Caption,
                    theme.colors.ink_muted,
                ));
            }
            let lines: Vec<AnyElement> =
                crate::syntax::highlight_code(code, language.as_deref().unwrap_or(""))
                    .into_iter()
                    .map(|line| crate::syntax::render_code_line(&line, theme))
                    .collect();
            panel
                .child(div().flex().flex_col().children(lines))
                .into_any_element()
        }
        Block::Table(table) => {
            let mut rows = Vec::new();
            let header_cells: Vec<AnyElement> = table
                .header
                .iter()
                .enumerate()
                .map(|(index, cell)| {
                    let align = table
                        .alignments
                        .get(index)
                        .copied()
                        .unwrap_or(TableAlignment::None);
                    table_cell(cell, theme, true, align)
                })
                .collect();
            rows.push(
                div()
                    .flex()
                    .flex_row()
                    .w_full()
                    .border_b_1()
                    .border_color(theme.colors.hairline.to_hsla())
                    .children(header_cells)
                    .into_any_element(),
            );
            for row in &table.rows {
                let cells: Vec<AnyElement> = row
                    .iter()
                    .enumerate()
                    .map(|(index, cell)| {
                        let align = table
                            .alignments
                            .get(index)
                            .copied()
                            .unwrap_or(TableAlignment::None);
                        table_cell(cell, theme, false, align)
                    })
                    .collect();
                rows.push(
                    div()
                        .flex()
                        .flex_row()
                        .w_full()
                        .border_b_1()
                        .border_color(theme.colors.hairline.to_hsla())
                        .children(cells)
                        .into_any_element(),
                );
            }
            div()
                .flex()
                .flex_col()
                .w_full()
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(theme.colors.hairline.to_hsla())
                .overflow_hidden()
                .children(rows)
                .into_any_element()
        }
        Block::HorizontalRule => div()
            .w_full()
            .h(px(1.0))
            .bg(theme.colors.hairline.to_gpui())
            .into_any_element(),
        Block::Chat(chat) => render_chat_block(chat, theme),
    }
}

fn status_label(status: Option<ChatStatus>) -> Option<&'static str> {
    status.map(ChatStatus::label)
}

fn render_chat_block(chat: &ChatBlock, theme: &ResolvedTheme) -> AnyElement {
    let (kind, title, status, body, is_patch) = match chat {
        ChatBlock::Reasoning(block) => (
            "Reasoning",
            block
                .title
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "Reasoning".to_string()),
            block.status,
            block.content.clone(),
            false,
        ),
        ChatBlock::ToolCall(block) => {
            let title = match (block.name.as_deref(), block.id.as_deref()) {
                (Some(name), Some(id)) => format!("{name} ({id})"),
                (Some(name), None) => name.to_string(),
                (None, Some(id)) => format!("Tool ({id})"),
                (None, None) => "Tool call".to_string(),
            };
            (
                "Tool call",
                title,
                block.status,
                block.content.clone(),
                false,
            )
        }
        ChatBlock::FilePatch(block) => {
            let path = block
                .path
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "File patch".to_string());
            ("File patch", path, block.status, block.patch.clone(), true)
        }
    };
    let mut header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.xs))
        .child(styled_text(
            div().child(SharedString::from(format!("{kind}: {title}"))),
            theme,
            TypeScale::Label,
            theme.colors.ink,
        ));
    if let Some(label) = status_label(status) {
        let tone = match status {
            Some(ChatStatus::Error) => theme.colors.ink,
            Some(ChatStatus::Done) => theme.colors.ink_muted,
            _ => theme.colors.accent_dot,
        };
        header = header.child(styled_text(
            div().child(SharedString::from(label)),
            theme,
            TypeScale::Caption,
            tone,
        ));
    }
    let body: AnyElement = if is_patch {
        let lines: Vec<AnyElement> = crate::syntax::highlight_code(&body, "diff")
            .into_iter()
            .map(|line| crate::syntax::render_code_line(&line, theme))
            .collect();
        div().flex().flex_col().children(lines).into_any_element()
    } else {
        styled_text(
            div().child(SharedString::from(body)),
            theme,
            TypeScale::Small,
            theme.colors.ink_secondary,
        )
        .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .rounded(px(theme.radii.md))
        .border_1()
        .border_color(theme.colors.hairline.to_hsla())
        .bg(theme.colors.subtle.to_gpui())
        .p(px(theme.spacing.sm))
        .child(header)
        .child(body)
        .into_any_element()
}

fn table_cell(
    content: &[Inline],
    theme: &ResolvedTheme,
    header: bool,
    align: TableAlignment,
) -> AnyElement {
    let mut cell = styled_text(
        div()
            .flex_1()
            .px(px(theme.spacing.sm))
            .py(px(6.0))
            .child(render_inline_block(content, theme)),
        theme,
        if header {
            TypeScale::Label
        } else {
            TypeScale::Small
        },
        if header {
            theme.colors.ink
        } else {
            theme.colors.ink_secondary
        },
    );
    if header {
        cell = cell.font(theme.fonts.body.font(650));
    }
    let justify = match align {
        TableAlignment::Center => cell.justify_center(),
        TableAlignment::Right => cell.justify_end(),
        TableAlignment::Left | TableAlignment::None => cell.justify_start(),
    };
    justify.into_any_element()
}

/// Renders structured Markdown blocks for a `RichText` node.
pub fn render_markdown_blocks(source: &str, theme: &ResolvedTheme) -> AnyElement {
    let doc = trel_render_html::markdown::MarkdownDocument::parse(source);
    if doc.blocks.is_empty() {
        return styled_text(
            div().child(SharedString::from("")),
            theme,
            TypeScale::Body,
            theme.colors.ink,
        )
        .into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .children(doc.blocks.iter().map(|block| render_block(block, theme, 0)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ColorScheme, ResolvedTheme};
    use trel_theme::Theme;

    #[test]
    fn markdown_model_is_reused_for_native_blocks() {
        let doc = trel_render_html::markdown::MarkdownDocument::parse(
            "# Title\n\n- **bold** and `code`\n\n```rust\nlet x = 1;\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n> quote\n\n---",
        );
        assert!(matches!(doc.blocks[0], Block::Heading { level: 1, .. }));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::List(_))));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::CodeBlock { .. })));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table(_))));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::BlockQuote { .. })));
        assert!(doc
            .blocks
            .iter()
            .any(|block| matches!(block, Block::HorizontalRule)));
        let theme = ResolvedTheme::new(&Theme::light(), ColorScheme::Light);
        let _ = render_markdown_blocks("plain", &theme);
    }
}
