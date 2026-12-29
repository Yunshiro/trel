//! Structured, escaping-first Markdown model and HTML renderer for RichText.
//!
//! The parser produces a small public block/inline tree ([`MarkdownDocument`]) that can be
//! parsed once and consumed by multiple renderers (the HTML preview renderer here and a
//! future native rich-text renderer). Parsing is line-oriented and intentionally tolerant:
//! unclosed fences extend to the end of the input and unclosed inline delimiters stay
//! literal, so streaming/partial chat content can be re-parsed safely on every update.
//!
//! Supported syntax:
//! - blocks: ATX headings (`#`..`######`), paragraphs, nested unordered/ordered lists,
//!   blockquotes, fenced code blocks (```` ``` ```` / `~~~`) with optional language info,
//!   pipe tables with alignment, and horizontal rules;
//! - inline: emphasis (`*`/`_`), strong (`**`/`__`), strikethrough (`~~`), inline code,
//!   safe links (`[label](href)`), backslash escapes, and soft line breaks (`<br>`).
//!
//! Out of scope for this model: raw HTML (always escaped), setext headings, reference
//! links/images, autolinks, incremental block deltas, syntax highlighting, and arbitrary
//! nested block containers inside list items (nested lists and indented continuation lines
//! are supported).
//!
//! Security model: source text is never interpreted as raw HTML. Every text, code, link
//! label, table cell, and language label is escaped at render time, and link targets are
//! filtered through the same allowlist as other preview links (`safe_link_href`). The
//! allowed URL check is applied both while parsing and while rendering, so hand-built
//! [`Inline::Link`] values cannot bypass it.

use crate::escape_html;
use crate::util::safe_link_href;
use std::fmt::Write as _;
use trel_core::Node;

/// A parsed Markdown document: an ordered list of top-level blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownDocument {
    pub blocks: Vec<Block>,
}

/// One block-level Markdown element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// ATX heading (`#` through `######`). Levels are normalized to `1..=6`.
    Heading { level: u8, content: Vec<Inline> },
    /// Paragraph, with single source newlines represented as [`Inline::SoftBreak`].
    Paragraph { content: Vec<Inline> },
    /// Ordered or unordered list.
    List(ListBlock),
    /// Blockquote containing nested blocks (paragraphs, lists, headings, code, ...).
    BlockQuote { blocks: Vec<Block> },
    /// Fenced code block with an optional first-word language/info token.
    CodeBlock {
        language: Option<String>,
        code: String,
    },
    /// Pipe table with a header row, column alignments and optional body rows.
    Table(TableBlock),
    /// Thematic break (`---`, `***`, `___`).
    HorizontalRule,
}

/// Ordered or unordered list metadata and items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListBlock {
    pub kind: ListKind,
    /// Starting number for ordered lists (`Some(n)`), `None` for unordered lists.
    pub start: Option<u64>,
    pub items: Vec<ListItem>,
}

/// List marker style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Unordered,
    Ordered,
}

/// A single list item: inline content plus nested blocks (typically nested lists).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub content: Vec<Inline>,
    pub blocks: Vec<Block>,
}

/// Pipe table: header cells, column alignments and body rows normalized to the header width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableBlock {
    pub header: Vec<Vec<Inline>>,
    pub alignments: Vec<TableAlignment>,
    pub rows: Vec<Vec<Vec<Inline>>>,
}

/// Column alignment declared by the table delimiter row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableAlignment {
    None,
    Left,
    Center,
    Right,
}

/// Inline Markdown node. All text is stored unescaped and escaped only when rendered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Code(String),
    /// Newline inside a paragraph; rendered as a hard break (`<br>`).
    SoftBreak,
    Emphasis(Vec<Inline>),
    Strong(Vec<Inline>),
    Strikethrough(Vec<Inline>),
    /// Link whose `href` passed the safe-link allowlist.
    Link {
        label: Vec<Inline>,
        href: String,
    },
}

impl MarkdownDocument {
    /// Parses Markdown source into structured blocks.
    ///
    /// Tolerates CRLF/LF input, unclosed fenced code blocks (extending to EOF), and
    /// unmatched inline delimiters (kept as literal text). No input is treated as HTML.
    pub fn parse(source: &str) -> Self {
        let lines: Vec<&str> = source.lines().collect();
        Self {
            blocks: parse_blocks(&lines),
        }
    }

    /// Renders this document to escaped HTML with the preview stylesheet's classes.
    pub fn render_html(&self) -> String {
        let mut out = String::new();
        render_blocks(&self.blocks, &mut out);
        out
    }
}

/// Convenience helper: parse Markdown source and render it to escaped HTML.
pub fn render_markdown_html(source: &str) -> String {
    MarkdownDocument::parse(source).render_html()
}

/// Renders inline nodes to escaped HTML. Link targets are re-validated against the
/// safe-link allowlist, so manually constructed models are safe as well.
pub fn render_inline_html(inlines: &[Inline]) -> String {
    let mut out = String::new();
    render_inlines(inlines, &mut out);
    out
}

pub(crate) fn render_markdown_block(node: &Node) -> String {
    let source = node.value.clone().unwrap_or_else(|| node.label.clone());
    render_markdown_html(&source)
}

// ---- Block parsing -------------------------------------------------------------------

const MAX_BLOCK_DEPTH: usize = 32;

fn parse_blocks(lines: &[&str]) -> Vec<Block> {
    parse_blocks_depth(lines, 0)
}

fn parse_blocks_depth(lines: &[&str], depth: usize) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if let Some((fence_char, fence_len, info)) = parse_fence_open(line) {
            i += 1;
            let mut code_lines = Vec::new();
            while i < lines.len() {
                if is_fence_close(lines[i], fence_char, fence_len) {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            let language = info
                .split_whitespace()
                .next()
                .map(|token| token.to_string())
                .filter(|token| !token.is_empty());
            blocks.push(Block::CodeBlock {
                language,
                code: code_lines.join("\n"),
            });
            continue;
        }
        if is_horizontal_rule(line) {
            blocks.push(Block::HorizontalRule);
            i += 1;
            continue;
        }
        if let Some((level, text)) = parse_heading(line) {
            blocks.push(Block::Heading {
                level,
                content: parse_inline(text),
            });
            i += 1;
            continue;
        }
        if is_blockquote_line(line) {
            let mut quote_lines = Vec::new();
            while i < lines.len() && is_blockquote_line(lines[i]) {
                quote_lines.push(strip_blockquote_prefix(lines[i]));
                i += 1;
            }
            let inner = if depth < MAX_BLOCK_DEPTH {
                parse_blocks_depth(&quote_lines, depth + 1)
            } else {
                vec![Block::Paragraph {
                    content: parse_inline(&quote_lines.join("\n")),
                }]
            };
            blocks.push(Block::BlockQuote { blocks: inner });
            continue;
        }
        if is_table_start(lines, i) {
            if let Some((table, next)) = parse_table(lines, i) {
                blocks.push(Block::Table(table));
                i = next;
                continue;
            }
        }
        if let Some(marker) = parse_list_marker(line) {
            let (list, next) = parse_list(lines, i, &marker, depth);
            blocks.push(Block::List(list));
            i = next;
            continue;
        }
        let mut para_lines = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let next = lines[i];
            if next.trim().is_empty()
                || parse_fence_open(next).is_some()
                || is_horizontal_rule(next)
                || parse_heading(next).is_some()
                || is_blockquote_line(next)
                || parse_list_marker(next).is_some()
                || is_table_start(lines, i)
            {
                break;
            }
            para_lines.push(next.trim());
            i += 1;
        }
        blocks.push(Block::Paragraph {
            content: parse_inline(&para_lines.join("\n")),
        });
    }
    blocks
}

fn parse_fence_open(line: &str) -> Option<(char, usize, &str)> {
    let (columns, start) = leading_indent(line);
    if columns > 3 {
        return None;
    }
    let rest = &line[start..];
    let first = rest.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = rest.chars().take_while(|ch| *ch == first).count();
    if len < 3 {
        return None;
    }
    let info = &rest[len..];
    if first == '`' && info.contains('`') {
        return None;
    }
    Some((first, len, info.trim()))
}

fn is_fence_close(line: &str, fence_char: char, min_len: usize) -> bool {
    let (columns, start) = leading_indent(line);
    if columns > 3 {
        return false;
    }
    let rest = &line[start..];
    let run = rest.chars().take_while(|ch| *ch == fence_char).count();
    if run < min_len {
        return false;
    }
    rest[run..].trim().is_empty()
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let (columns, start) = leading_indent(line);
    if columns > 3 {
        return None;
    }
    let rest = &line[start..];
    let hashes = rest.bytes().take_while(|byte| *byte == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let after = &rest[hashes..];
    if !after.is_empty() && !after.starts_with(' ') && !after.starts_with('\t') {
        return None;
    }
    let content = after.trim();
    let without_closing = content.trim_end_matches('#');
    let content = if without_closing.len() != content.len()
        && (without_closing.is_empty() || without_closing.ends_with([' ', '\t']))
    {
        without_closing.trim_end()
    } else {
        content
    };
    Some((hashes as u8, content))
}

fn is_horizontal_rule(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() < 3 {
        return false;
    }
    let mut marker: Option<char> = None;
    let mut count = 0usize;
    for ch in trimmed.chars() {
        if ch == ' ' || ch == '\t' {
            continue;
        }
        if !matches!(ch, '-' | '*' | '_') {
            return false;
        }
        match marker {
            None => {
                marker = Some(ch);
                count = 1;
            }
            Some(expected) if expected == ch => count += 1,
            Some(_) => return false,
        }
    }
    count >= 3
}

fn is_blockquote_line(line: &str) -> bool {
    let (columns, start) = leading_indent(line);
    columns <= 3 && line[start..].starts_with('>')
}

fn strip_blockquote_prefix(line: &str) -> &str {
    let (_, start) = leading_indent(line);
    let rest = line[start..].strip_prefix('>').unwrap_or("").trim_start();
    rest
}

/// Returns `(indent_columns, byte_offset)` for the leading whitespace of `line`.
fn leading_indent(line: &str) -> (usize, usize) {
    let mut columns = 0usize;
    let mut offset = 0usize;
    for (index, ch) in line.char_indices() {
        match ch {
            ' ' => {
                columns += 1;
                offset = index + 1;
            }
            '\t' => {
                columns += 4;
                offset = index + 1;
            }
            _ => break,
        }
    }
    if offset == 0 && !line.is_empty() {
        (0, 0)
    } else {
        (columns, offset)
    }
}

// ---- Tables --------------------------------------------------------------------------

fn is_table_start(lines: &[&str], index: usize) -> bool {
    if index + 1 >= lines.len() {
        return false;
    }
    let header = lines[index];
    let separator = lines[index + 1];
    if !header.contains('|') || !separator.contains('|') {
        return false;
    }
    let header_cells = split_table_row(header);
    if header_cells.is_empty() {
        return false;
    }
    let separator_cells = split_table_row(separator);
    if separator_cells.len() != header_cells.len() {
        return false;
    }
    separator_cells
        .iter()
        .all(|cell| parse_alignment(cell).is_some())
}

fn parse_table(lines: &[&str], start: usize) -> Option<(TableBlock, usize)> {
    let header_cells = split_table_row(lines[start]);
    let separator_cells = split_table_row(lines[start + 1]);
    if header_cells.is_empty() || header_cells.len() != separator_cells.len() {
        return None;
    }
    let alignments: Vec<TableAlignment> = separator_cells
        .iter()
        .map(|cell| parse_alignment(cell))
        .collect::<Option<Vec<_>>>()?;
    let header: Vec<Vec<Inline>> = header_cells.iter().map(|cell| parse_inline(cell)).collect();
    let width = header.len();
    let mut rows = Vec::new();
    let mut i = start + 2;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() || !line.contains('|') {
            break;
        }
        let cells = split_table_row(line);
        let mut row = Vec::with_capacity(width);
        for column in 0..width {
            let cell = cells.get(column).map(String::as_str).unwrap_or("");
            row.push(parse_inline(cell));
        }
        rows.push(row);
        i += 1;
    }
    Some((
        TableBlock {
            header,
            alignments,
            rows,
        },
        i,
    ))
}

fn parse_alignment(cell: &str) -> Option<TableAlignment> {
    let cell = cell.trim();
    if cell.is_empty() {
        return None;
    }
    let left = cell.starts_with(':');
    let right = cell.ends_with(':');
    let without_left = cell.strip_prefix(':').unwrap_or(cell);
    let core = without_left.strip_suffix(':').unwrap_or(without_left);
    if core.is_empty() || !core.chars().all(|ch| ch == '-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => TableAlignment::Center,
        (true, false) => TableAlignment::Left,
        (false, true) => TableAlignment::Right,
        (false, false) => TableAlignment::None,
    })
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut text = line.trim();
    if let Some(rest) = text.strip_prefix('|') {
        text = rest;
    }
    if text.ends_with('|') {
        let bytes = text.as_bytes();
        let mut backslashes = 0usize;
        let mut index = bytes.len() - 1;
        while index > 0 && bytes[index - 1] == b'\\' {
            backslashes += 1;
            index -= 1;
        }
        if backslashes % 2 == 0 {
            text = &text[..text.len() - 1];
        }
    }
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    let mut in_code = false;
    let mut code_ticks = 0usize;
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if matches!(chars.peek(), Some('|')) && !in_code {
                current.push('|');
                chars.next();
                continue;
            }
            current.push(ch);
            continue;
        }
        if ch == '`' {
            let mut count = 1usize;
            while matches!(chars.peek(), Some('`')) {
                chars.next();
                count += 1;
            }
            for _ in 0..count {
                current.push('`');
            }
            if !in_code {
                in_code = true;
                code_ticks = count;
            } else if count == code_ticks {
                in_code = false;
                code_ticks = 0;
            }
            continue;
        }
        if ch == '|' && !in_code {
            cells.push(current.trim().to_string());
            current.clear();
            continue;
        }
        current.push(ch);
    }
    cells.push(current.trim().to_string());
    cells
}

// ---- Lists ---------------------------------------------------------------------------

struct ListMarker {
    indent: usize,
    kind: ListKind,
    number: Option<u64>,
    content_start: usize,
}

fn parse_list_marker(line: &str) -> Option<ListMarker> {
    let (indent, start) = leading_indent(line);
    let rest = &line[start..];
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    match first {
        '-' | '*' | '+' => {
            let after = start + first.len_utf8();
            let remainder = &line[after..];
            if !remainder.is_empty() && !remainder.starts_with([' ', '\t']) {
                return None;
            }
            Some(ListMarker {
                indent,
                kind: ListKind::Unordered,
                number: None,
                content_start: after + (remainder.len() - remainder.trim_start().len()),
            })
        }
        '0'..='9' => {
            let mut digit_end = 0usize;
            for (index, ch) in rest.char_indices() {
                if ch.is_ascii_digit() {
                    digit_end = index + ch.len_utf8();
                } else {
                    break;
                }
            }
            if digit_end == 0 {
                return None;
            }
            let delimiter = rest[digit_end..].chars().next()?;
            if delimiter != '.' && delimiter != ')' {
                return None;
            }
            let after = start + digit_end + delimiter.len_utf8();
            let remainder = &line[after..];
            if !remainder.is_empty() && !remainder.starts_with([' ', '\t']) {
                return None;
            }
            let number = rest[..digit_end].parse::<u64>().unwrap_or(1);
            Some(ListMarker {
                indent,
                kind: ListKind::Ordered,
                number: Some(number),
                content_start: after + (remainder.len() - remainder.trim_start().len()),
            })
        }
        _ => None,
    }
}

fn parse_list(
    lines: &[&str],
    start: usize,
    first: &ListMarker,
    depth: usize,
) -> (ListBlock, usize) {
    let base_indent = first.indent;
    let kind = first.kind;
    let start_number = first.number;
    let mut items = Vec::new();
    let mut i = start;
    while i < lines.len() {
        // Allow blank lines between items of the same list.
        let mut probe = i;
        while probe < lines.len() && lines[probe].trim().is_empty() {
            probe += 1;
        }
        if probe != i {
            let continues = probe < lines.len()
                && parse_list_marker(lines[probe])
                    .is_some_and(|marker| marker.indent == base_indent && marker.kind == kind);
            if !continues {
                break;
            }
            i = probe;
        }
        let line = lines[i];
        let Some(marker) = parse_list_marker(line) else {
            break;
        };
        if marker.indent != base_indent || marker.kind != kind {
            break;
        }
        let mut content_parts: Vec<String> = Vec::new();
        let first_content = line[marker.content_start..].trim().to_string();
        if !first_content.is_empty() {
            content_parts.push(first_content);
        }
        i += 1;
        let mut item_blocks: Vec<Block> = Vec::new();
        while i < lines.len() {
            let next = lines[i];
            if next.trim().is_empty() {
                let mut look = i + 1;
                while look < lines.len() && lines[look].trim().is_empty() {
                    look += 1;
                }
                if look >= lines.len() {
                    break;
                }
                let (next_indent, _) = leading_indent(lines[look]);
                if next_indent > base_indent {
                    i += 1;
                    continue;
                }
                break;
            }
            let (next_indent, _) = leading_indent(next);
            if next_indent <= base_indent {
                break;
            }
            if depth < MAX_BLOCK_DEPTH {
                if let Some(nested_marker) = parse_list_marker(next) {
                    if nested_marker.indent > base_indent {
                        let (nested, next_i) = parse_list(lines, i, &nested_marker, depth + 1);
                        item_blocks.push(Block::List(nested));
                        i = next_i;
                        continue;
                    }
                }
            }
            content_parts.push(next.trim().to_string());
            i += 1;
        }
        let content = if content_parts.is_empty() {
            Vec::new()
        } else {
            parse_inline(&content_parts.join("\n"))
        };
        items.push(ListItem {
            content,
            blocks: item_blocks,
        });
    }
    (
        ListBlock {
            kind,
            start: start_number,
            items,
        },
        i,
    )
}

// ---- Inline parsing ------------------------------------------------------------------

const MAX_INLINE_DEPTH: usize = 16;

fn parse_inline(text: &str) -> Vec<Inline> {
    parse_inline_depth(text, 0)
}

fn parse_inline_depth(text: &str, depth: usize) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'\\' && i + 1 < bytes.len() {
            let Some(next) = text[i + 1..].chars().next() else {
                break;
            };
            if next.is_ascii_punctuation() {
                buf.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
        }
        if byte == b'\n' {
            flush_text(&mut out, &mut buf);
            out.push(Inline::SoftBreak);
            i += 1;
            continue;
        }
        if byte == b'`' {
            if let Some((code, next)) = parse_code_span(text, i) {
                flush_text(&mut out, &mut buf);
                out.push(Inline::Code(code));
                i = next;
            } else {
                let next = skip_code_span(text, i);
                buf.push_str(&text[i..next]);
                i = next;
            }
            continue;
        }
        if byte == b'[' && depth < MAX_INLINE_DEPTH {
            if let Some((inline, next)) = try_link(text, i, depth) {
                flush_text(&mut out, &mut buf);
                out.push(inline);
                i = next;
                continue;
            }
        }
        if matches!(byte, b'*' | b'_' | b'~') && depth < MAX_INLINE_DEPTH {
            if let Some((inline, next)) = try_emphasis(text, i, depth) {
                flush_text(&mut out, &mut buf);
                out.push(inline);
                i = next;
                continue;
            }
        }
        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        buf.push(ch);
        i += ch.len_utf8();
    }
    flush_text(&mut out, &mut buf);
    out
}

fn flush_text(out: &mut Vec<Inline>, buf: &mut String) {
    if buf.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(Inline::Text(existing)) => existing.push_str(buf),
        _ => out.push(Inline::Text(std::mem::take(buf))),
    }
    buf.clear();
}

fn parse_code_span(text: &str, start: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i] == b'`' {
        i += 1;
    }
    let run_len = i - start;
    let content_start = i;
    let mut search = i;
    while search < bytes.len() {
        if bytes[search] == b'`' {
            let closing_start = search;
            while search < bytes.len() && bytes[search] == b'`' {
                search += 1;
            }
            if search - closing_start == run_len {
                return Some((text[content_start..closing_start].to_string(), search));
            }
        } else {
            search += 1;
        }
    }
    None
}

fn skip_code_span(text: &str, start: usize) -> usize {
    if let Some((_, next)) = parse_code_span(text, start) {
        return next;
    }
    let bytes = text.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i] == b'`' {
        i += 1;
    }
    i
}

fn try_link(text: &str, start: usize, depth: usize) -> Option<(Inline, usize)> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    let mut bracket_depth = 1usize;
    let mut label_end = None;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'\\' && i + 1 < bytes.len() {
            let next = text[i + 1..].chars().next()?;
            i += 1 + next.len_utf8();
            continue;
        }
        if byte == b'`' {
            let next = skip_code_span(text, i);
            i = if next > i { next } else { i + 1 };
            continue;
        }
        if byte == b'[' {
            bracket_depth += 1;
            i += 1;
            continue;
        }
        if byte == b']' {
            bracket_depth -= 1;
            if bracket_depth == 0 {
                label_end = Some(i);
                break;
            }
            i += 1;
            continue;
        }
        let Some(ch) = text[i..].chars().next() else {
            break;
        };
        i += ch.len_utf8();
    }
    let label_end = label_end?;
    if bytes.get(label_end + 1) != Some(&b'(') {
        return None;
    }
    let url_start = label_end + 2;
    let mut j = url_start;
    let mut paren_depth = 1usize;
    let mut url_end = None;
    while j < bytes.len() {
        let byte = bytes[j];
        if byte == b'\\' && j + 1 < bytes.len() {
            let next = text[j + 1..].chars().next()?;
            j += 1 + next.len_utf8();
            continue;
        }
        if byte == b'(' {
            paren_depth += 1;
            j += 1;
            continue;
        }
        if byte == b')' {
            paren_depth -= 1;
            if paren_depth == 0 {
                url_end = Some(j);
                j += 1;
                break;
            }
            j += 1;
            continue;
        }
        if byte == b'\n' || byte == b'\r' || byte == 0 {
            return None;
        }
        if byte == b'`' {
            let next = skip_code_span(text, j);
            j = if next > j { next } else { j + 1 };
            continue;
        }
        let Some(ch) = text[j..].chars().next() else {
            break;
        };
        j += ch.len_utf8();
    }
    let url_end = url_end?;
    let href_raw = text[url_start..url_end].trim();
    if href_raw.chars().any(char::is_control) {
        return None;
    }
    let href = safe_link_href(href_raw)?;
    let label = parse_inline_depth(&text[start + 1..label_end], depth + 1);
    Some((
        Inline::Link {
            label,
            href: href.to_string(),
        },
        j,
    ))
}

fn try_emphasis(text: &str, start: usize, depth: usize) -> Option<(Inline, usize)> {
    let bytes = text.as_bytes();
    let marker_char = bytes[start];
    if marker_char == b'~' {
        if bytes.get(start + 1) != Some(&b'~') {
            return None;
        }
        let inner_start = start + 2;
        let first = text[inner_start..].chars().next()?;
        if first.is_whitespace() {
            return None;
        }
        let end = find_closing(text, inner_start, 2, marker_char)?;
        let inner = parse_inline_depth(&text[inner_start..end], depth + 1);
        if inner.is_empty() {
            return None;
        }
        return Some((Inline::Strikethrough(inner), end + 2));
    }
    if marker_char != b'*' && marker_char != b'_' {
        return None;
    }
    if marker_char == b'_' {
        if let Some(previous) = text[..start].chars().next_back() {
            if previous.is_alphanumeric() {
                return None;
            }
        }
    }
    let mut run = 0usize;
    while start + run < bytes.len() && bytes[start + run] == marker_char {
        run += 1;
    }
    if run == 0 {
        return None;
    }
    let attempts: &[usize] = if run >= 3 { &[3, 2, 1] } else { &[] };
    let single_attempt = [run];
    let candidates = if run <= 3 {
        &single_attempt[..]
    } else {
        attempts
    };
    for &marker_len in candidates {
        if marker_len == 0 || marker_len > run {
            continue;
        }
        let inner_start = start + marker_len;
        if inner_start >= bytes.len() {
            continue;
        }
        let Some(first) = text[inner_start..].chars().next() else {
            continue;
        };
        if first.is_whitespace() {
            continue;
        }
        let Some(end) = find_closing(text, inner_start, marker_len, marker_char) else {
            continue;
        };
        let Some(previous) = text[..end].chars().next_back() else {
            continue;
        };
        if previous.is_whitespace() {
            continue;
        }
        if marker_char == b'_' {
            if let Some(next) = text[end + marker_len..].chars().next() {
                if next.is_alphanumeric() {
                    continue;
                }
            }
        }
        if end <= inner_start {
            continue;
        }
        let inner = parse_inline_depth(&text[inner_start..end], depth + 1);
        if inner.is_empty() {
            continue;
        }
        let inline = match marker_len {
            1 => Inline::Emphasis(inner),
            2 => Inline::Strong(inner),
            _ => Inline::Strong(vec![Inline::Emphasis(inner)]),
        };
        return Some((inline, end + marker_len));
    }
    None
}

fn find_closing(text: &str, from: usize, marker_len: usize, marker_char: u8) -> Option<usize> {
    // Prefer an exact-length run first (so inner `**` does not close a single `*` early);
    // when none exists, allow consuming a suffix of a longer run (e.g. `**bold *nested***`).
    for allow_longer in [false, true] {
        let bytes = text.as_bytes();
        let mut i = from;
        while i < bytes.len() {
            let byte = bytes[i];
            if byte == b'\\' && i + 1 < bytes.len() {
                let next = text[i + 1..].chars().next()?;
                i += 1 + next.len_utf8();
                continue;
            }
            if byte == b'`' {
                let next = skip_code_span(text, i);
                i = if next > i { next } else { i + 1 };
                continue;
            }
            if byte == marker_char {
                let run_start = i;
                while i < bytes.len() && bytes[i] == marker_char {
                    i += 1;
                }
                let run_len = i - run_start;
                let usable = run_len == marker_len || (allow_longer && run_len > marker_len);
                if usable && run_start >= from {
                    let Some(previous) = text[..run_start].chars().next_back() else {
                        continue;
                    };
                    if !previous.is_whitespace() {
                        let closing_start = run_start + (run_len - marker_len);
                        if closing_start > from {
                            return Some(closing_start);
                        }
                    }
                }
                continue;
            }
            let Some(ch) = text[i..].chars().next() else {
                break;
            };
            i += ch.len_utf8();
        }
    }
    None
}

// ---- HTML rendering ------------------------------------------------------------------

fn render_blocks(blocks: &[Block], out: &mut String) {
    for block in blocks {
        match block {
            Block::Heading { level, content } => {
                let level = (*level).clamp(1, 6);
                let _ = write!(out, "<h{level}>{}</h{level}>", render_inline_html(content));
            }
            Block::Paragraph { content } => {
                let _ = write!(out, "<p>{}</p>", render_inline_html(content));
            }
            Block::List(list) => render_list(list, out),
            Block::BlockQuote { blocks } => {
                out.push_str("<blockquote>");
                render_blocks(blocks, out);
                out.push_str("</blockquote>");
            }
            Block::CodeBlock { language, code } => {
                render_code_block(language.as_deref(), code, out)
            }
            Block::Table(table) => render_table(table, out),
            Block::HorizontalRule => out.push_str("<hr>"),
        }
    }
}

fn render_list(list: &ListBlock, out: &mut String) {
    match list.kind {
        ListKind::Unordered => out.push_str("<ul>"),
        ListKind::Ordered => {
            if let Some(start) = list.start.filter(|start| *start != 1) {
                let _ = write!(out, "<ol start=\"{start}\">");
            } else {
                out.push_str("<ol>");
            }
        }
    }
    for item in &list.items {
        out.push_str("<li>");
        out.push_str(&render_inline_html(&item.content));
        render_blocks(&item.blocks, out);
        out.push_str("</li>");
    }
    out.push_str(match list.kind {
        ListKind::Unordered => "</ul>",
        ListKind::Ordered => "</ol>",
    });
}

fn render_code_block(language: Option<&str>, code: &str, out: &mut String) {
    let language = language.and_then(safe_language_token);
    out.push_str(r#"<div class="trel-codeblock" data-trel-codeblock>"#);
    out.push_str(r#"<div class="trel-codeblock-head">"#);
    if let Some(language) = &language {
        let _ = write!(
            out,
            r#"<span class="trel-codeblock-lang">{}</span>"#,
            escape_html(language)
        );
    }
    out.push_str(
        r#"<button class="trel-codeblock-copy" type="button" data-trel-copy-code aria-label="Copy code">Copy</button>"#,
    );
    out.push_str("</div>");
    out.push_str(r#"<pre class="trel-codeblock-pre"><code"#);
    if let Some(language) = &language {
        let _ = write!(out, r#" class="language-{}""#, escape_html(language));
    }
    out.push('>');
    out.push_str(&escape_html(code));
    out.push_str("</code></pre></div>");
}

fn safe_language_token(raw: &str) -> Option<String> {
    let token: String = raw
        .trim()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '.' | '#'))
        .take(32)
        .collect();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

fn render_table(table: &TableBlock, out: &mut String) {
    out.push_str(r#"<div class="trel-md-tablewrap"><table class="trel-md-table"><thead><tr>"#);
    for (index, cell) in table.header.iter().enumerate() {
        let alignment = table
            .alignments
            .get(index)
            .copied()
            .unwrap_or(TableAlignment::None);
        let _ = write!(
            out,
            "<th{}>{}</th>",
            alignment_attr(alignment),
            render_inline_html(cell)
        );
    }
    out.push_str("</tr></thead><tbody>");
    for row in &table.rows {
        out.push_str("<tr>");
        for index in 0..table.header.len() {
            let content = row
                .get(index)
                .map(|cell| render_inline_html(cell))
                .unwrap_or_default();
            let alignment = table
                .alignments
                .get(index)
                .copied()
                .unwrap_or(TableAlignment::None);
            let _ = write!(out, "<td{}>{}</td>", alignment_attr(alignment), content);
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div>");
}

fn alignment_attr(alignment: TableAlignment) -> &'static str {
    match alignment {
        TableAlignment::None => "",
        TableAlignment::Left => r#" data-align="left""#,
        TableAlignment::Center => r#" data-align="center""#,
        TableAlignment::Right => r#" data-align="right""#,
    }
}

fn render_inlines(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text(text) => out.push_str(&escape_html(text)),
            Inline::Code(code) => {
                out.push_str("<code>");
                out.push_str(&escape_html(code));
                out.push_str("</code>");
            }
            Inline::SoftBreak => out.push_str("<br>"),
            Inline::Emphasis(children) => {
                out.push_str("<em>");
                render_inlines(children, out);
                out.push_str("</em>");
            }
            Inline::Strong(children) => {
                out.push_str("<strong>");
                render_inlines(children, out);
                out.push_str("</strong>");
            }
            Inline::Strikethrough(children) => {
                out.push_str("<del>");
                render_inlines(children, out);
                out.push_str("</del>");
            }
            Inline::Link { label, href } => {
                if let Some(safe) = safe_link_href(href) {
                    let _ = write!(
                        out,
                        r#"<a href="{}" rel="noopener noreferrer">"#,
                        escape_html(safe)
                    );
                    render_inlines(label, out);
                    out.push_str("</a>");
                } else {
                    render_inlines(label, out);
                }
            }
        }
    }
}
