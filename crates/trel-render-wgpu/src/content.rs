//! Pure content parsing and asset helpers shared by the scene builder.
//!
//! Nothing in this module touches GPU state: Markdown/code/chart/calendar
//! parsing, safe path helpers, color parsing, path construction and local
//! image decoding are all deterministic and unit-testable.

use std::collections::{HashMap, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::paint::RgbaImage;
use crate::theme::WgpuTheme;
use crate::types::{Color, PathCommand, PathOp, Point, Rect};

// ---------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------

/// Block-level Markdown node produced by [`parse_markdown_blocks`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkdownBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    CodeBlock {
        lang: String,
        text: String,
    },
    Bullet(String),
    Numbered {
        index: u32,
        text: String,
    },
    Quote(String),
    Rule,
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

fn is_rule_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() < 3 {
        return false;
    }
    let mut marker: Option<char> = None;
    let mut count = 0usize;
    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if matches!(ch, '-' | '*' | '_') {
            match marker {
                None => marker = Some(ch),
                Some(existing) if existing == ch => {}
                Some(_) => return false,
            }
            count += 1;
        } else {
            return false;
        }
    }
    count >= 3
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    // A table separator is a row of `---` cells delimited by pipes. A bare
    // `---` is a horizontal rule, not a table separator.
    if !trimmed.contains('|') {
        return false;
    }
    let cells: Vec<&str> = trimmed
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect();
    !cells.is_empty()
        && cells.iter().all(|cell| {
            !cell.is_empty()
                && cell.chars().all(|ch| ch == '-' || ch == ':' || ch == ' ')
                && cell.chars().any(|ch| ch == '-')
        })
}

/// Applies the ATX closing-`#` rule: trailing runs of `#` are removed only
/// when preceded by whitespace (or when they are the entire content). A
/// heading like `# C#` keeps its trailing `#`.
fn strip_atx_closing_hashes(text: &str) -> &str {
    let trimmed = text.trim();
    let without = trimmed.trim_end_matches('#');
    if without.len() == trimmed.len() {
        return trimmed;
    }
    if without.is_empty() || without.chars().last().is_some_and(char::is_whitespace) {
        without.trim_end()
    } else {
        trimmed
    }
}

fn split_table_row(line: &str) -> Vec<String> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn parse_ordered_item(trimmed: &str) -> Option<(u32, String)> {
    let digits: String = trimmed
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    let rest = trimmed[digits.len()..].trim_start();
    let rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?;
    let rest = rest.strip_prefix(' ').or_else(|| rest.strip_prefix('\t'))?;
    let index = digits.parse::<u32>().ok()?;
    Some((index, rest.trim().to_string()))
}

/// Parses a practical Markdown subset into block-level items.
///
/// Supports ATX headings, fenced code blocks, unordered/ordered list items,
/// blockquotes, horizontal rules, pipe tables and paragraphs.
pub fn parse_markdown_blocks(source: &str) -> Vec<MarkdownBlock> {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut quote: Vec<String> = Vec::new();
    let mut i = 0usize;

    fn flush_paragraph(paragraph: &mut Vec<String>, blocks: &mut Vec<MarkdownBlock>) {
        if !paragraph.is_empty() {
            let text = paragraph.join(" ").trim().to_string();
            paragraph.clear();
            if !text.is_empty() {
                blocks.push(MarkdownBlock::Paragraph(text));
            }
        }
    }

    fn flush_quote(quote: &mut Vec<String>, blocks: &mut Vec<MarkdownBlock>) {
        if !quote.is_empty() {
            let text = quote.join(" ").trim().to_string();
            quote.clear();
            if !text.is_empty() {
                blocks.push(MarkdownBlock::Quote(text));
            }
        }
    }

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        // Fenced code blocks.
        if let Some(rest) = trimmed.strip_prefix("```") {
            flush_paragraph(&mut paragraph, &mut blocks);
            flush_quote(&mut quote, &mut blocks);
            let lang = rest.trim().to_string();
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1; // skip closing fence
            }
            blocks.push(MarkdownBlock::CodeBlock {
                lang,
                text: code.join("\n"),
            });
            continue;
        }

        // Pipe table: header row followed by separator row.
        if trimmed.contains('|')
            && !trimmed.is_empty()
            && i + 1 < lines.len()
            && is_table_separator(lines[i + 1])
        {
            flush_paragraph(&mut paragraph, &mut blocks);
            flush_quote(&mut quote, &mut blocks);
            let headers = split_table_row(trimmed);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let row = lines[i].trim();
                if row.is_empty() || !row.contains('|') {
                    break;
                }
                rows.push(split_table_row(row));
                i += 1;
            }
            blocks.push(MarkdownBlock::Table { headers, rows });
            continue;
        }

        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph, &mut blocks);
            flush_quote(&mut quote, &mut blocks);
            i += 1;
            continue;
        }

        // Headings.
        if trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|ch| *ch == '#').count();
            if (1..=6).contains(&level) {
                let rest = &trimmed[level..];
                if let Some(text) = rest.strip_prefix(' ') {
                    flush_paragraph(&mut paragraph, &mut blocks);
                    flush_quote(&mut quote, &mut blocks);
                    blocks.push(MarkdownBlock::Heading {
                        level: level as u8,
                        text: strip_atx_closing_hashes(text).to_string(),
                    });
                    i += 1;
                    continue;
                }
            }
        }

        // Horizontal rule (checked before bullet list so `---` is a rule).
        if is_rule_line(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            flush_quote(&mut quote, &mut blocks);
            blocks.push(MarkdownBlock::Rule);
            i += 1;
            continue;
        }

        // Blockquote.
        if let Some(rest) = trimmed.strip_prefix('>') {
            flush_paragraph(&mut paragraph, &mut blocks);
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            quote.push(rest.trim().to_string());
            i += 1;
            continue;
        }
        flush_quote(&mut quote, &mut blocks);

        // Bullet list.
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(MarkdownBlock::Bullet(rest.trim().to_string()));
            i += 1;
            continue;
        }

        // Ordered list.
        if let Some((index, text)) = parse_ordered_item(trimmed) {
            flush_paragraph(&mut paragraph, &mut blocks);
            blocks.push(MarkdownBlock::Numbered { index, text });
            i += 1;
            continue;
        }

        paragraph.push(trimmed.to_string());
        i += 1;
    }
    flush_paragraph(&mut paragraph, &mut blocks);
    flush_quote(&mut quote, &mut blocks);
    blocks
}

// ---------------------------------------------------------------------------
// Code viewer tokenization
// ---------------------------------------------------------------------------

/// Token class used for simple syntax highlighting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeTokenKind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeSpan {
    pub text: String,
    pub kind: CodeTokenKind,
}

/// Line-level diff classification for `diff` mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeLineKind {
    Context,
    Add,
    Del,
    Hunk,
    Header,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeLine {
    pub kind: CodeLineKind,
    pub line_number: Option<u32>,
    pub spans: Vec<CodeSpan>,
}

/// Normalizes common language aliases.
pub fn normalize_language(language: &str) -> String {
    let lower = language.trim().to_ascii_lowercase();
    match lower.as_str() {
        "rs" => "rust".to_string(),
        "js" | "jsx" | "mjs" | "cjs" => "js".to_string(),
        "ts" | "tsx" => "ts".to_string(),
        "py" => "python".to_string(),
        "sh" | "shell" | "zsh" => "bash".to_string(),
        other => other.to_string(),
    }
}

/// Extracts a language hint from a node description (`lang=rust`,
/// `language=py`, or a bare known language token).
pub fn language_from_description(description: &str) -> Option<String> {
    for token in description.split_whitespace() {
        if let Some(value) = token
            .strip_prefix("lang=")
            .or_else(|| token.strip_prefix("language="))
        {
            if !value.trim().is_empty() {
                return Some(normalize_language(value));
            }
        }
    }
    const KNOWN: &[&str] = &[
        "rust", "rs", "js", "jsx", "ts", "tsx", "python", "py", "json", "bash", "sh", "shell",
        "zsh", "go", "java", "c", "cpp",
    ];
    for token in description.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        if KNOWN.contains(&lower.as_str()) {
            return Some(normalize_language(&lower));
        }
    }
    None
}

fn is_keyword(language: &str, ident: &str) -> bool {
    const RUST: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
        "true", "type", "unsafe", "use", "where", "while", "Some", "None", "Ok", "Err",
    ];
    const JS: &[&str] = &[
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "from",
        "function",
        "get",
        "if",
        "implements",
        "import",
        "in",
        "instanceof",
        "interface",
        "let",
        "new",
        "null",
        "of",
        "private",
        "protected",
        "public",
        "readonly",
        "return",
        "set",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "type",
        "typeof",
        "undefined",
        "var",
        "void",
        "while",
        "with",
        "yield",
        "enum",
        "namespace",
        "as",
    ];
    const PYTHON: &[&str] = &[
        "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
        "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import",
        "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True",
        "try", "while", "with", "yield",
    ];
    const BASH: &[&str] = &[
        "case", "do", "done", "echo", "elif", "else", "esac", "exit", "export", "fi", "for",
        "function", "if", "in", "local", "readonly", "return", "then", "until", "while", "cd",
        "source", "unset",
    ];
    match language {
        "rust" => RUST.contains(&ident),
        "js" | "ts" => JS.contains(&ident),
        "python" => PYTHON.contains(&ident),
        "bash" => BASH.contains(&ident),
        "json" => matches!(ident, "true" | "false" | "null"),
        _ => false,
    }
}

fn comment_marker(language: &str) -> Option<&'static str> {
    match language {
        "rust" | "js" | "ts" => Some("//"),
        "python" | "bash" => Some("#"),
        _ => None,
    }
}

fn push_span(spans: &mut Vec<CodeSpan>, text: &str, kind: CodeTokenKind) {
    if text.is_empty() {
        return;
    }
    if kind == CodeTokenKind::Plain {
        if let Some(last) = spans.last_mut() {
            if last.kind == CodeTokenKind::Plain {
                last.text.push_str(text);
                return;
            }
        }
    }
    spans.push(CodeSpan {
        text: text.to_string(),
        kind,
    });
}

fn tokenize_code_line(line: &str, language: &str) -> Vec<CodeSpan> {
    let mut spans = Vec::new();
    let bytes = line.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        let rest = &line[index..];
        let ch = rest.chars().next().unwrap();
        let ch_len = ch.len_utf8();

        if let Some(marker) = comment_marker(language) {
            if rest.starts_with(marker) {
                push_span(&mut spans, rest, CodeTokenKind::Comment);
                break;
            }
        }
        if matches!(language, "rust" | "js" | "ts") && rest.starts_with("/*") {
            push_span(&mut spans, rest, CodeTokenKind::Comment);
            break;
        }
        let quote = match ch {
            '"' => true,
            '\'' => matches!(language, "js" | "ts" | "python" | "bash"),
            '`' => matches!(language, "js" | "ts" | "bash"),
            _ => false,
        };
        if quote {
            let mut end = index + ch_len;
            let mut escaped = false;
            while end < bytes.len() {
                let next = line[end..].chars().next().unwrap();
                let next_len = next.len_utf8();
                end += next_len;
                if escaped {
                    escaped = false;
                    continue;
                }
                if next == '\\' {
                    escaped = true;
                    continue;
                }
                if next == ch {
                    break;
                }
            }
            push_span(&mut spans, &line[index..end], CodeTokenKind::String);
            index = end;
            continue;
        }
        if ch.is_ascii_digit() {
            let mut end = index + ch_len;
            let mut prev = ch;
            while end < bytes.len() {
                let next = line[end..].chars().next().unwrap();
                if next.is_ascii_alphanumeric() || next == '_' || next == '.' {
                    if next == '.' && !prev.is_ascii_digit() && !prev.is_ascii_alphanumeric() {
                        break;
                    }
                    prev = next;
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            push_span(&mut spans, &line[index..end], CodeTokenKind::Number);
            index = end;
            continue;
        }
        if ch.is_alphabetic() || ch == '_' {
            let mut end = index + ch_len;
            while end < bytes.len() {
                let next = line[end..].chars().next().unwrap();
                if next.is_alphanumeric() || next == '_' {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            let ident = &line[index..end];
            let kind = if is_keyword(language, ident) {
                CodeTokenKind::Keyword
            } else {
                CodeTokenKind::Plain
            };
            push_span(&mut spans, ident, kind);
            index = end;
            continue;
        }
        push_span(
            &mut spans,
            &line[index..index + ch_len],
            CodeTokenKind::Plain,
        );
        index += ch_len;
    }
    spans
}

/// Code lines plus optional diff classification and simple token spans.
pub fn parse_code_lines(source: &str, language: &str, diff_mode: bool) -> Vec<CodeLine> {
    if source.is_empty() {
        return Vec::new();
    }
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut raw_lines: Vec<&str> = normalized.split('\n').collect();
    if normalized.ends_with('\n') {
        raw_lines.pop();
    }
    let language = normalize_language(language);
    let mut lines = Vec::with_capacity(raw_lines.len());
    if diff_mode {
        for raw in raw_lines {
            let (kind, body) = if raw.starts_with("+++")
                || raw.starts_with("---")
                || raw.starts_with("diff ")
                || raw.starts_with("index ")
            {
                (CodeLineKind::Header, raw)
            } else if raw.starts_with("@@") {
                (CodeLineKind::Hunk, raw)
            } else if let Some(rest) = raw.strip_prefix('+') {
                (CodeLineKind::Add, rest)
            } else if let Some(rest) = raw.strip_prefix('-') {
                (CodeLineKind::Del, rest)
            } else {
                let body = raw.strip_prefix(' ').unwrap_or(raw);
                (CodeLineKind::Context, body)
            };
            lines.push(CodeLine {
                kind,
                line_number: None,
                spans: tokenize_code_line(body, &language),
            });
        }
    } else {
        for (index, raw) in raw_lines.iter().enumerate() {
            lines.push(CodeLine {
                kind: CodeLineKind::Context,
                line_number: Some(index as u32 + 1),
                spans: tokenize_code_line(raw, &language),
            });
        }
    }
    lines
}

// ---------------------------------------------------------------------------
// Chart / heatmap data
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Line,
    Bar,
    Pie,
    Donut,
    Area,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartSpec {
    pub kind: ChartKind,
    pub values: Vec<f32>,
    pub labels: Vec<String>,
}

const MAX_DATA_VALUES: usize = 512;

fn parse_csv_f32(raw: &str, limit: usize) -> Vec<f32> {
    raw.split(|ch: char| ch == ',' || ch.is_whitespace() || ch == ';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .take(limit)
        .collect()
}

fn parse_kind_token(token: &str) -> Option<ChartKind> {
    let lower = token.trim().to_ascii_lowercase();
    match lower.as_str() {
        "bar" | "bars" => Some(ChartKind::Bar),
        "line" | "lines" => Some(ChartKind::Line),
        "pie" => Some(ChartKind::Pie),
        "donut" | "doughnut" => Some(ChartKind::Donut),
        "area" => Some(ChartKind::Area),
        _ => None,
    }
}

/// Parses chart kind, values and labels from a node value/description.
///
/// Values are capped at `MAX_DATA_VALUES`. Missing or invalid values produce
/// an empty series so callers render an explicit empty state instead of
/// fabricating sample data.
pub fn parse_chart_data(value: Option<&str>, description: &str) -> ChartSpec {
    let mut kind = ChartKind::Line;
    let mut labels: Vec<String> = Vec::new();
    let tokens: Vec<&str> = description.split_whitespace().collect();
    let mut index = 0usize;
    while index < tokens.len() {
        let token = tokens[index];
        if let Some(rest) = token
            .strip_prefix("labels=")
            .or_else(|| token.strip_prefix("label="))
        {
            let mut raw = rest.to_string();
            while raw.ends_with(',') && index + 1 < tokens.len() {
                index += 1;
                raw.push_str(tokens[index]);
            }
            labels = raw
                .split(',')
                .map(|part| part.trim().trim_matches('"').trim_matches('\'').to_string())
                .filter(|part| !part.is_empty())
                .take(MAX_DATA_VALUES)
                .collect();
        } else if let Some(rest) = token
            .strip_prefix("type=")
            .or_else(|| token.strip_prefix("chart="))
            .or_else(|| token.strip_prefix("kind="))
        {
            if let Some(parsed) = parse_kind_token(rest) {
                kind = parsed;
            }
        } else if let Some(parsed) = parse_kind_token(token) {
            kind = parsed;
        }
        index += 1;
    }
    let values = value
        .map(|raw| parse_csv_f32(raw, MAX_DATA_VALUES))
        .unwrap_or_default();
    ChartSpec {
        kind,
        values,
        labels,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeatmapSpec {
    pub values: Vec<f32>,
    pub cols: usize,
}

/// Parses heatmap intensity levels and column count.
///
/// Values are capped at `MAX_DATA_VALUES`.
pub fn parse_heatmap_data(value: Option<&str>, description: &str) -> HeatmapSpec {
    let mut cols = 7usize;
    for token in description.split_whitespace() {
        let raw = token
            .strip_prefix("cols=")
            .or_else(|| token.strip_prefix("columns="));
        if let Some(raw) = raw {
            if let Ok(parsed) = raw.parse::<usize>() {
                cols = parsed.clamp(1, 64);
            }
        }
    }
    let values = value
        .map(|raw| parse_csv_f32(raw, MAX_DATA_VALUES))
        .unwrap_or_default();
    HeatmapSpec { values, cols }
}

// ---------------------------------------------------------------------------
// Calendar helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonthCell {
    pub day: u32,
    pub in_month: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonthGrid {
    pub year: i32,
    pub month: u32,
    /// Six Monday-first weeks covering the month.
    pub weeks: [[MonthCell; 7]; 6],
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Weekday index with Monday = 0 .. Sunday = 6.
pub fn weekday_monday(year: i32, month: u32, day: u32) -> usize {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let year = if month < 3 { year - 1 } else { year };
    let month_idx = (month.clamp(1, 12) - 1) as usize;
    let sunday = year + year / 4 - year / 100 + year / 400 + OFFSETS[month_idx] + day as i32;
    (sunday.rem_euclid(7) as usize + 6) % 7
}

fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = (year as i64) * 12 + (month as i64 - 1) + delta as i64;
    let next_year = total.div_euclid(12) as i32;
    let next_month = total.rem_euclid(12) as u32 + 1;
    (next_year, next_month)
}

/// Builds a Monday-first 6x7 calendar grid for `year`/`month`.
pub fn month_grid(year: i32, month: u32) -> MonthGrid {
    let normalized = ((month as i64 - 1).rem_euclid(12) + 1) as u32;
    let year = year + ((month as i64 - 1).div_euclid(12)) as i32;
    let month = normalized;
    let first_weekday = weekday_monday(year, month, 1);
    let days = days_in_month(year, month);
    let (prev_year, prev_month) = shift_month(year, month, -1);
    let prev_days = days_in_month(prev_year, prev_month);
    let (next_year, next_month) = shift_month(year, month, 1);
    let next_days = days_in_month(next_year, next_month);
    let mut cells: Vec<MonthCell> = Vec::with_capacity(42);
    if first_weekday > 0 {
        let start_prev = prev_days + 1 - first_weekday as u32;
        for day in start_prev..=prev_days {
            cells.push(MonthCell {
                day,
                in_month: false,
            });
        }
    }
    for day in 1..=days {
        cells.push(MonthCell {
            day,
            in_month: true,
        });
    }
    let mut next_day = 1u32;
    while cells.len() < 42 {
        cells.push(MonthCell {
            day: next_day.min(next_days),
            in_month: false,
        });
        next_day += 1;
    }
    let mut weeks = [[MonthCell {
        day: 1,
        in_month: false,
    }; 7]; 6];
    for (week_index, week) in weeks.iter_mut().enumerate() {
        for (day_index, cell) in week.iter_mut().enumerate() {
            *cell = cells[week_index * 7 + day_index];
        }
    }
    MonthGrid { year, month, weeks }
}

pub fn parse_iso_date(raw: &str) -> Option<(i32, u32, u32)> {
    let mut parts = raw.trim().split('-');
    let year = parts.next()?.parse::<i32>().ok()?;
    let month = parts.next()?.parse::<u32>().ok()?;
    let day = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    if day == 0 || day > days_in_month(year, month) {
        return None;
    }
    Some((year, month, day))
}

pub fn parse_year_month(raw: &str) -> Option<(i32, u32)> {
    let (year, month) = raw.trim().split_once('-')?;
    let year = year.parse::<i32>().ok()?;
    let month = month.parse::<u32>().ok()?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    Some((year, month))
}

pub fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    }
}

// ---------------------------------------------------------------------------
// Color parsing
// ---------------------------------------------------------------------------

fn parse_component(token: &str, scale: f32) -> Option<f32> {
    let token = token.trim();
    if let Some(percent) = token.strip_suffix('%') {
        let value = percent.trim().parse::<f32>().ok()?;
        Some((value / 100.0).clamp(0.0, 1.0))
    } else {
        let value = token.parse::<f32>().ok()?;
        Some((value / scale).clamp(0.0, 1.0))
    }
}

/// Parses hex (`#RGB`, `#RRGGBB`, with optional alpha), `rgb()`/`rgba()` and a
/// small set of CSS named colors.
pub fn parse_color(input: &str) -> Option<Color> {
    let raw = input.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(hex) = raw.strip_prefix('#') {
        let digits: Vec<char> = hex.chars().collect();
        let channel = |pair: &[char]| -> Option<u8> {
            let s: String = pair.iter().collect();
            u8::from_str_radix(&s, 16).ok()
        };
        return match digits.len() {
            3 | 4 => {
                let expand = |ch: char| -> Option<u8> {
                    let value = ch.to_digit(16)? as u8;
                    Some(value * 17)
                };
                let r = expand(digits[0])?;
                let g = expand(digits[1])?;
                let b = expand(digits[2])?;
                let a = if digits.len() == 4 {
                    expand(digits[3])?
                } else {
                    255
                };
                Some(Color::new(
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                    f32::from(a) / 255.0,
                ))
            }
            6 | 8 => {
                let r = channel(&digits[0..2])?;
                let g = channel(&digits[2..4])?;
                let b = channel(&digits[4..6])?;
                let a = if digits.len() == 8 {
                    channel(&digits[6..8])?
                } else {
                    255
                };
                Some(Color::new(
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                    f32::from(a) / 255.0,
                ))
            }
            _ => None,
        };
    }
    let lower = raw.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let cleaned = inner.replace('/', ",");
        let parts: Vec<&str> = cleaned
            .split(|ch: char| ch == ',' || ch.is_whitespace())
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        if parts.len() != 3 && parts.len() != 4 {
            return None;
        }
        let r = parse_component(parts[0], 255.0)?;
        let g = parse_component(parts[1], 255.0)?;
        let b = parse_component(parts[2], 255.0)?;
        let a = if parts.len() == 4 {
            parse_component(parts[3], 1.0)?
        } else {
            1.0
        };
        return Some(Color::new(r, g, b, a));
    }
    match lower.as_str() {
        "transparent" => Some(Color::TRANSPARENT),
        "black" => Some(Color::BLACK),
        "white" => Some(Color::WHITE),
        "red" => Some(Color::new(1.0, 0.0, 0.0, 1.0)),
        "green" => Some(Color::new(0.0, 0.5, 0.0, 1.0)),
        "blue" => Some(Color::new(0.0, 0.0, 1.0, 1.0)),
        "yellow" => Some(Color::new(1.0, 1.0, 0.0, 1.0)),
        "orange" => Some(Color::new(1.0, 0.647, 0.0, 1.0)),
        "purple" => Some(Color::new(0.5, 0.0, 0.5, 1.0)),
        "gray" | "grey" => Some(Color::new(0.5, 0.5, 0.5, 1.0)),
        _ => None,
    }
}

/// Resolves hex/rgb colors first, then theme tokens (`--token` or semantic
/// names, including `var(--token, fallback)`), finally `fallback`.
pub fn color_or_token(theme: &WgpuTheme, raw: &str, fallback: Color) -> Color {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return fallback;
    }
    if let Some(color) = parse_color(trimmed) {
        return color;
    }
    let mut token = trimmed;
    if let Some(rest) = trimmed
        .strip_prefix("var(")
        .and_then(|r| r.strip_suffix(')'))
    {
        let mut parts = rest.splitn(2, ',');
        token = parts.next().unwrap_or("").trim();
        if let Some(fallback_raw) = parts.next().map(str::trim) {
            let parsed_fallback = parse_color(fallback_raw).unwrap_or(fallback);
            return theme.token_color_or(token, parsed_fallback);
        }
    }
    theme.token_color_or(token, fallback)
}

// ---------------------------------------------------------------------------
// Path helpers
// ---------------------------------------------------------------------------

/// Builds a polyline/polygon path from points.
pub fn path_from_points(points: &[Point], closed: bool) -> Vec<PathOp> {
    let mut ops = Vec::new();
    let mut iter = points.iter().copied();
    let Some(first) = iter.next() else {
        return ops;
    };
    ops.push(PathOp::MoveTo(first));
    for point in iter {
        ops.push(PathOp::LineTo(point));
    }
    if closed && points.len() > 1 {
        ops.push(PathOp::Close);
    }
    ops
}

/// Samples an arc (degrees, 0 = +x, clockwise in screen coordinates) into
/// points inclusive of both endpoints.
pub fn arc_points(
    center: Point,
    radius: f32,
    start_deg: f32,
    end_deg: f32,
    segments: usize,
) -> Vec<Point> {
    let segments = segments.clamp(1, 256);
    let mut points = Vec::with_capacity(segments + 1);
    if !radius.is_finite() || radius <= 0.0 {
        return points;
    }
    for index in 0..=segments {
        let t = index as f32 / segments as f32;
        let angle = (start_deg + (end_deg - start_deg) * t).to_radians();
        points.push(Point::new(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    points
}

/// Builds a pie/donut wedge path (center → arc → close).
pub fn pie_wedge(center: Point, radius: f32, start_deg: f32, end_deg: f32) -> Vec<PathOp> {
    let sweep = (end_deg - start_deg).abs();
    let segments = ((sweep / 8.0).ceil() as usize).clamp(2, 96);
    let points = arc_points(center, radius, start_deg, end_deg, segments);
    let mut ops = Vec::with_capacity(points.len() + 2);
    ops.push(PathOp::MoveTo(center));
    for point in points {
        ops.push(PathOp::LineTo(point));
    }
    ops.push(PathOp::Close);
    ops
}

/// Cubic-bezier circle approximation.
pub fn circle_path(center: Point, radius: f32) -> Vec<PathOp> {
    if !radius.is_finite() || radius <= 0.0 {
        return Vec::new();
    }
    let k = 0.552_284_8 * radius;
    let (cx, cy) = (center.x, center.y);
    vec![
        PathOp::MoveTo(Point::new(cx + radius, cy)),
        PathOp::CubicTo {
            c1: Point::new(cx + radius, cy + k),
            c2: Point::new(cx + k, cy + radius),
            to: Point::new(cx, cy + radius),
        },
        PathOp::CubicTo {
            c1: Point::new(cx - k, cy + radius),
            c2: Point::new(cx - radius, cy + k),
            to: Point::new(cx - radius, cy),
        },
        PathOp::CubicTo {
            c1: Point::new(cx - radius, cy - k),
            c2: Point::new(cx - k, cy - radius),
            to: Point::new(cx, cy - radius),
        },
        PathOp::CubicTo {
            c1: Point::new(cx + k, cy - radius),
            c2: Point::new(cx + radius, cy - k),
            to: Point::new(cx + radius, cy),
        },
        PathOp::Close,
    ]
}

/// Public helper for host/custom canvas drawing: wraps vector ops into a
/// [`crate::scene::SceneCommand::Path`].
#[allow(clippy::too_many_arguments)]
pub fn path_command(
    rect: Rect,
    ops: Vec<PathOp>,
    fill: Option<Color>,
    stroke: Option<(f32, Color)>,
    clip: Option<Rect>,
    z_index: i32,
    opacity: f32,
) -> crate::scene::SceneCommand {
    crate::scene::SceneCommand::Path(PathCommand {
        rect,
        ops,
        fill,
        stroke,
        clip,
        z_index,
        opacity,
    })
}

// ---------------------------------------------------------------------------
// Masked input formatting
// ---------------------------------------------------------------------------

fn is_mask_placeholder(ch: char) -> bool {
    matches!(ch, 'X' | 'x' | '9' | '#' | '*' | '?' | 'A' | 'a' | '_')
}

/// Extracts the mask pattern from a description (`mask=XXXX-XXXX` or a bare
/// mask-like token).
pub fn extract_mask_pattern(description: &str) -> Option<String> {
    for token in description.split_whitespace() {
        if let Some(value) = token.strip_prefix("mask=") {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    let trimmed = description.trim();
    if !trimmed.is_empty()
        && !trimmed.contains(char::is_whitespace)
        && trimmed.chars().all(|ch| {
            is_mask_placeholder(ch)
                || matches!(ch, '-' | '/' | '(' | ')' | '.' | ':' | '+' | '[' | ']')
        })
        && trimmed
            .chars()
            .filter(|ch| is_mask_placeholder(*ch))
            .count()
            >= 2
    {
        return Some(trimmed.to_string());
    }
    None
}

/// Returns the mask pattern for a description, defaulting to `XXXX-XXXX`.
pub fn mask_pattern(description: &str) -> String {
    extract_mask_pattern(description).unwrap_or_else(|| "XXXX-XXXX".to_string())
}

fn mask_kind(ch: char) -> u8 {
    match ch {
        'X' | 'x' => 1, // alphanumeric
        '9' | '0' => 2, // digit
        'A' | 'a' => 3, // alpha
        _ => 0,         // literal
    }
}

fn mask_char_matches(kind: u8, ch: char) -> bool {
    match kind {
        2 => ch.is_ascii_digit(),
        3 => ch.is_ascii_alphabetic(),
        1 => ch.is_ascii_alphanumeric(),
        _ => false,
    }
}

/// Applies the HTML `applyMask` algorithm: placeholder runs consume matching
/// source characters, literals only emit while more alphanumerics remain, and
/// alpha/alnum input is uppercased.
pub fn apply_mask(pattern: &str, raw: &str) -> String {
    let pattern: Vec<char> = pattern.chars().collect();
    let source: Vec<char> = raw.chars().collect();
    if pattern.is_empty() {
        return source.into_iter().collect();
    }
    let mut out = String::new();
    let mut p = 0usize;
    let mut s = 0usize;
    while p < pattern.len() {
        let kind = mask_kind(pattern[p]);
        if kind == 0 {
            let remaining = source[s..].iter().any(|ch| ch.is_ascii_alphanumeric());
            if !remaining {
                break;
            }
            out.push(pattern[p]);
            if s < source.len() && source[s] == pattern[p] {
                s += 1;
            }
            p += 1;
            continue;
        }
        while s < source.len() && !mask_char_matches(kind, source[s]) {
            s += 1;
        }
        if s >= source.len() {
            break;
        }
        let ch = source[s];
        if kind == 1 || kind == 3 {
            out.push(ch.to_ascii_uppercase());
        } else {
            out.push(ch);
        }
        s += 1;
        p += 1;
    }
    out
}

/// Formats `value` into the mask pattern derived from `description`. An empty
/// value returns the placeholder mask itself.
pub fn format_masked_input(value: &str, description: &str) -> String {
    let value = value.trim();
    let pattern = mask_pattern(description);
    if value.is_empty() {
        pattern
    } else {
        apply_mask(&pattern, value)
    }
}

// ---------------------------------------------------------------------------
// Safe local image loading
// ---------------------------------------------------------------------------

const MAX_IMAGE_CACHE: usize = 32;
/// Maximum decoded RGBA bytes retained by the process-wide image cache.
const CACHE_BYTE_LIMIT: usize = 64 * 1024 * 1024;
/// Maximum encoded image file size read from disk before decode.
const MAX_IMAGE_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 8192;
const MAX_IMAGE_PIXELS: u64 = 32_000_000;

/// Validates local image dimensions before any full decode/allocation.
pub(crate) fn validate_image_dimensions(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_IMAGE_DIMENSION
        && height <= MAX_IMAGE_DIMENSION
        && u64::from(width).saturating_mul(u64::from(height)) <= MAX_IMAGE_PIXELS
}

/// Validates a relative local path (rejects absolute paths, URLs, traversal
/// and backslashes) and returns a normalized relative path.
pub fn safe_relative_image_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 {
        return None;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || trimmed.starts_with('~') {
        return None;
    }
    if trimmed.contains("://")
        || trimmed.contains(':')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return None;
    }
    let mut out = PathBuf::new();
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_str()?;
                if text.is_empty() || text == "." || text == ".." {
                    return None;
                }
                if text
                    .chars()
                    .any(|ch| ch.is_control() || ch == '?' || ch == '#')
                {
                    return None;
                }
                out.push(text);
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Resolves a validated local image path under `asset_root`, ensuring
/// symlinks cannot escape the asset root.
///
/// Returns `None` when `asset_root` is `None`: local image loading always
/// requires an explicit asset root and never resolves relative paths against
/// the process working directory.
pub fn resolve_safe_image_path(raw: &str, asset_root: Option<&Path>) -> Option<PathBuf> {
    let relative = safe_relative_image_path(raw)?;
    let root = asset_root?;
    let canonical_root = root.canonicalize().ok()?;
    let joined = canonical_root.join(&relative);
    let canonical = joined.canonicalize().ok()?;
    canonical.starts_with(&canonical_root).then_some(canonical)
}

#[derive(Default)]
struct ImageCache {
    entries: HashMap<PathBuf, Arc<RgbaImage>>,
    order: VecDeque<PathBuf>,
    bytes: usize,
}

impl ImageCache {
    fn new() -> Self {
        Self::default()
    }

    fn get(&mut self, path: &Path) -> Option<Arc<RgbaImage>> {
        let image = self.entries.get(path)?.clone();
        if let Some(position) = self.order.iter().position(|entry| entry == path) {
            self.order.remove(position);
        }
        self.order.push_back(path.to_path_buf());
        Some(image)
    }

    fn insert(&mut self, path: PathBuf, image: Arc<RgbaImage>) {
        self.insert_with_limits(path, image, MAX_IMAGE_CACHE, CACHE_BYTE_LIMIT);
    }

    fn insert_with_limits(
        &mut self,
        path: PathBuf,
        image: Arc<RgbaImage>,
        max_entries: usize,
        max_bytes: usize,
    ) {
        let image_bytes = image.pixels.len();
        if max_entries == 0 || image_bytes > max_bytes {
            return;
        }
        if let Some(old) = self.entries.remove(&path) {
            self.bytes = self.bytes.saturating_sub(old.pixels.len());
            if let Some(position) = self.order.iter().position(|entry| entry == &path) {
                self.order.remove(position);
            }
        }
        while !self.order.is_empty()
            && (self.entries.len() >= max_entries
                || self.bytes.saturating_add(image_bytes) > max_bytes)
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(old) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(old.pixels.len());
            }
        }
        self.entries.insert(path.clone(), image);
        self.order.push_back(path);
        self.bytes = self.bytes.saturating_add(image_bytes);
    }
}

fn image_cache() -> &'static Mutex<ImageCache> {
    static CACHE: OnceLock<Mutex<ImageCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ImageCache::new()))
}

/// Decodes a local PNG/JPEG/GIF/WebP into straight-alpha RGBA, with a bounded
/// 32-entry / 64 MiB LRU cache. Disallowed or unsafe paths return `None`; a
/// non-`None` `asset_root` is required for every local path.
///
/// The file size, header dimensions and decoded pixel count are validated
/// before full decoding so oversized inputs are rejected up front.
pub fn load_image_rgba(
    raw: &str,
    allow: bool,
    asset_root: Option<&Path>,
) -> Option<Arc<RgbaImage>> {
    if !allow {
        return None;
    }
    let path = resolve_safe_image_path(raw, asset_root)?;
    {
        let mut guard = image_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(image) = guard.get(&path) {
            return Some(image);
        }
    }
    let metadata = std::fs::metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_IMAGE_FILE_BYTES {
        return None;
    }
    let reader = image::ImageReader::open(&path).ok()?;
    let reader = reader.with_guessed_format().ok()?;
    let (header_width, header_height) = reader.into_dimensions().ok()?;
    if !validate_image_dimensions(header_width, header_height) {
        return None;
    }
    let reader = image::ImageReader::open(&path).ok()?;
    let reader = reader.with_guessed_format().ok()?;
    let decoded = reader.decode().ok()?.to_rgba8();
    let (width, height) = decoded.dimensions();
    if !validate_image_dimensions(width, height) || width != header_width || height != header_height
    {
        return None;
    }
    let image = Arc::new(RgbaImage::new(width, height, decoded.into_raw()));
    {
        let mut guard = image_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.insert(path, Arc::clone(&image));
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_subset_blocks() {
        let source = "# Title\n\nIntro paragraph\ncontinued line.\n\n- one\n- two\n\n1. first\n2) second\n\n> quoted\n> more\n\n---\n\n```rust\nfn main() {}\n```\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n";
        let blocks = parse_markdown_blocks(source);
        assert!(blocks.contains(&MarkdownBlock::Heading {
            level: 1,
            text: "Title".to_string()
        }));
        assert!(blocks.contains(&MarkdownBlock::Paragraph(
            "Intro paragraph continued line.".to_string()
        )));
        assert!(blocks.contains(&MarkdownBlock::Bullet("one".to_string())));
        assert!(blocks.contains(&MarkdownBlock::Bullet("two".to_string())));
        assert!(blocks.contains(&MarkdownBlock::Numbered {
            index: 1,
            text: "first".to_string()
        }));
        assert!(blocks.contains(&MarkdownBlock::Numbered {
            index: 2,
            text: "second".to_string()
        }));
        assert!(blocks.contains(&MarkdownBlock::Quote("quoted more".to_string())));
        assert!(blocks.contains(&MarkdownBlock::Rule));
        assert!(blocks.contains(&MarkdownBlock::CodeBlock {
            lang: "rust".to_string(),
            text: "fn main() {}".to_string()
        }));
        match blocks
            .iter()
            .find(|block| matches!(block, MarkdownBlock::Table { .. }))
            .expect("table")
        {
            MarkdownBlock::Table { headers, rows } => {
                assert_eq!(headers, &vec!["A".to_string(), "B".to_string()]);
                assert_eq!(rows, &vec![vec!["1".to_string(), "2".to_string()]]);
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn code_tokenizer_classifies_spans() {
        let lines = parse_code_lines(
            "let x = \"hi\"; // note\nfn value() -> u32 { 42 }",
            "rust",
            false,
        );
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].line_number, Some(1));
        let kinds: Vec<CodeTokenKind> = lines[0].spans.iter().map(|span| span.kind).collect();
        assert!(kinds.contains(&CodeTokenKind::Keyword));
        assert!(kinds.contains(&CodeTokenKind::String));
        assert!(kinds.contains(&CodeTokenKind::Comment));
        assert!(lines[1]
            .spans
            .iter()
            .any(|span| span.kind == CodeTokenKind::Number && span.text == "42"));

        let py = parse_code_lines("def f():\n    return 1 # ok", "python", false);
        assert!(py[0].spans.iter().any(|s| s.kind == CodeTokenKind::Keyword));
        assert!(py[1].spans.iter().any(|s| s.kind == CodeTokenKind::Comment));

        let json = parse_code_lines("{\"a\": true, \"b\": 3}", "json", false);
        assert!(json[0]
            .spans
            .iter()
            .any(|s| s.kind == CodeTokenKind::Keyword));
        assert!(json[0]
            .spans
            .iter()
            .any(|s| s.kind == CodeTokenKind::String));
    }

    #[test]
    fn diff_lines_are_classified() {
        let lines = parse_code_lines(
            "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n context",
            "rust",
            true,
        );
        let kinds: Vec<CodeLineKind> = lines.iter().map(|line| line.kind).collect();
        assert_eq!(
            kinds,
            vec![
                CodeLineKind::Header,
                CodeLineKind::Header,
                CodeLineKind::Hunk,
                CodeLineKind::Del,
                CodeLineKind::Add,
                CodeLineKind::Context,
            ]
        );
        assert_eq!(lines[4].spans.first().map(|s| s.text.as_str()), Some("new"));
    }

    #[test]
    fn markdown_heading_closing_hashes_and_table_separator_rules() {
        assert_eq!(
            parse_markdown_blocks("# C#"),
            vec![MarkdownBlock::Heading {
                level: 1,
                text: "C#".to_string(),
            }]
        );
        assert_eq!(
            parse_markdown_blocks("## Title ##"),
            vec![MarkdownBlock::Heading {
                level: 2,
                text: "Title".to_string(),
            }]
        );
        assert_eq!(
            parse_markdown_blocks("foo | bar\n---\n"),
            vec![
                MarkdownBlock::Paragraph("foo | bar".to_string()),
                MarkdownBlock::Rule,
            ]
        );
        assert_eq!(
            parse_markdown_blocks("| A | B |\n| --- | --- |\n| 1 | 2 |\n"),
            vec![MarkdownBlock::Table {
                headers: vec!["A".to_string(), "B".to_string()],
                rows: vec![vec!["1".to_string(), "2".to_string()]],
            }]
        );
    }

    #[test]
    fn chart_data_parsing_and_empty_fallback() {
        let spec = parse_chart_data(Some("1, 2.5, 3"), "bar labels=A,B,C");
        assert_eq!(spec.kind, ChartKind::Bar);
        assert_eq!(spec.values, vec![1.0, 2.5, 3.0]);
        assert_eq!(spec.labels, vec!["A", "B", "C"]);
        let donut = parse_chart_data(None, "donut type=donut");
        assert_eq!(donut.kind, ChartKind::Donut);
        assert!(donut.values.is_empty());
        let default = parse_chart_data(Some("nope"), "");
        assert_eq!(default.kind, ChartKind::Line);
        assert!(default.values.is_empty());
    }

    #[test]
    fn chart_and_heatmap_values_are_capped() {
        let huge: String = (0..(MAX_DATA_VALUES * 4))
            .map(|index| index.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let chart = parse_chart_data(Some(&huge), "line");
        assert_eq!(chart.values.len(), MAX_DATA_VALUES);
        let heatmap = parse_heatmap_data(Some(&huge), "cols=8");
        assert_eq!(heatmap.values.len(), MAX_DATA_VALUES);
    }

    #[test]
    fn heatmap_parsing() {
        let spec = parse_heatmap_data(Some("0, 1, 2, 3, 4, 5"), "cols=3");
        assert_eq!(spec.cols, 3);
        assert_eq!(spec.values.len(), 6);
        let default = parse_heatmap_data(None, "");
        assert_eq!(default.cols, 7);
        assert!(default.values.is_empty());
    }

    #[test]
    fn calendar_month_grid_realigns_weekdays() {
        let grid = month_grid(2027, 1);
        assert_eq!(grid.year, 2027);
        assert_eq!(grid.month, 1);
        // Jan 1 2027 is a Friday (Monday-first index 4).
        assert!(!grid.weeks[0][0].in_month);
        assert_eq!(grid.weeks[0][0].day, 28);
        assert_eq!(grid.weeks[0][4].day, 1);
        assert!(grid.weeks[0][4].in_month);
        assert_eq!(grid.weeks[4][6].day, 31);
        assert!(grid.weeks[4][6].in_month);
        assert_eq!(grid.weeks[5][0].day, 1);
        assert!(!grid.weeks[5][0].in_month);

        // Leap year February.
        let feb = month_grid(2024, 2);
        assert!(feb
            .weeks
            .iter()
            .flatten()
            .any(|cell| cell.day == 29 && cell.in_month));
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2025));
        assert_eq!(parse_iso_date("2027-01-15"), Some((2027, 1, 15)));
        assert_eq!(parse_year_month("2027-01"), Some((2027, 1)));
        assert_eq!(parse_iso_date("2027-02-30"), None);
        assert_eq!(month_name(1), "January");
    }

    #[test]
    fn color_parsing_and_token_fallback() {
        assert_eq!(parse_color("#ff0000").unwrap().to_rgba8(), [255, 0, 0, 255]);
        assert_eq!(parse_color("#f00").unwrap().to_rgba8(), [255, 0, 0, 255]);
        assert_eq!(
            parse_color("#ff000080").unwrap().to_rgba8(),
            [255, 0, 0, 128]
        );
        assert_eq!(
            parse_color("rgb(0, 255, 128)").unwrap().to_rgba8(),
            [0, 255, 128, 255]
        );
        assert_eq!(
            parse_color("rgba(255, 0, 0, 0.5)").unwrap().to_rgba8(),
            [255, 0, 0, 128]
        );
        assert_eq!(
            parse_color("rgb(100% 0% 50% / 50%)").unwrap().to_rgba8(),
            [255, 0, 128, 128]
        );
        assert!(parse_color("not-a-color").is_none());
        let theme = WgpuTheme::light();
        let fallback = Color::new(0.1, 0.2, 0.3, 1.0);
        assert_eq!(
            color_or_token(&theme, "#112233", fallback).to_rgba8(),
            [17, 34, 51, 255]
        );
        let token = color_or_token(&theme, "--accent-default", fallback);
        assert_ne!(token.to_rgba8(), fallback.to_rgba8());
        assert_eq!(
            color_or_token(&theme, "unknown-token", fallback).to_rgba8(),
            fallback.to_rgba8()
        );
    }

    #[test]
    fn path_helpers_build_ops() {
        let ops = path_from_points(&[Point::new(0.0, 0.0), Point::new(10.0, 5.0)], false);
        assert_eq!(ops.len(), 2);
        assert!(matches!(ops[0], PathOp::MoveTo(_)));
        let wedge = pie_wedge(Point::new(50.0, 50.0), 20.0, -90.0, 90.0);
        assert!(matches!(wedge.first(), Some(PathOp::MoveTo(_))));
        assert!(matches!(wedge.last(), Some(PathOp::Close)));
        assert!(wedge.len() > 4);
        let circle = circle_path(Point::new(20.0, 20.0), 10.0);
        assert!(matches!(circle.last(), Some(PathOp::Close)));
        let command = path_command(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            ops,
            Some(Color::BLACK),
            None,
            None,
            2,
            1.0,
        );
        assert_eq!(command.z_index(), 2);
        assert!(matches!(command, crate::scene::SceneCommand::Path(_)));
    }

    #[test]
    fn masked_input_formats_values() {
        assert_eq!(format_masked_input("1234", "mask=XXXX-XXXX"), "1234");
        assert_eq!(format_masked_input("12345678", "XXXX-XXXX"), "1234-5678");
        assert_eq!(format_masked_input("", "mask=XXX-XXX"), "XXX-XXX");
        assert_eq!(format_masked_input("abc", "mask=AAA-999"), "ABC");
    }

    #[test]
    fn image_paths_reject_unsafe_inputs() {
        assert!(safe_relative_image_path("images/logo.png").is_some());
        assert_eq!(
            safe_relative_image_path("./assets/a.webp"),
            Some(PathBuf::from("assets/a.webp"))
        );
        for unsafe_path in [
            "/etc/passwd",
            "../secret.png",
            "images/../../secret.png",
            "http://example.com/a.png",
            "https://example.com/a.png",
            "data:image/png;base64,AAAA",
            "file:///etc/passwd",
            "C:\\windows\\a.png",
            "//server/share/a.png",
            "~/a.png",
            "images\\a.png",
            "",
        ] {
            assert!(
                safe_relative_image_path(unsafe_path).is_none(),
                "should reject {unsafe_path}"
            );
        }
        assert!(load_image_rgba("images/logo.png", false, None).is_none());
        assert!(load_image_rgba("images/logo.png", true, None).is_none());
        assert!(resolve_safe_image_path("logo.png", None).is_none());
    }

    #[test]
    fn image_cache_enforces_entry_and_byte_limits() {
        let make = |fill: u8| Arc::new(RgbaImage::new(1, 1, vec![fill; 4]));
        let mut cache = ImageCache::new();
        for id in 0..3u8 {
            cache.insert_with_limits(PathBuf::from(format!("{id}.png")), make(id), 2, 1024);
        }
        assert_eq!(cache.entries.len(), 2);
        assert!(!cache.entries.contains_key(Path::new("0.png")));
        assert_eq!(cache.bytes, 8);

        cache.insert_with_limits(PathBuf::from("3.png"), make(3), 10, 8);
        assert_eq!(cache.entries.len(), 2);
        assert!(!cache.entries.contains_key(Path::new("1.png")));
        assert_eq!(cache.bytes, 8);

        cache.insert_with_limits(
            PathBuf::from("big.png"),
            Arc::new(RgbaImage::new(1, 1, vec![0; 9])),
            10,
            8,
        );
        assert!(!cache.entries.contains_key(Path::new("big.png")));
        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.bytes, 8);
    }

    #[test]
    fn image_validation_rejects_oversized_dimensions_and_files() {
        assert!(validate_image_dimensions(1, 1));
        assert!(validate_image_dimensions(4000, 4000));
        assert!(!validate_image_dimensions(0, 1));
        assert!(!validate_image_dimensions(8193, 1));
        assert!(!validate_image_dimensions(8192, 8192));
        assert!(!validate_image_dimensions(8192, 4000));

        let dir = std::env::temp_dir().join(format!(
            "trel-wgpu-content-size-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let assets = dir.join("assets");
        std::fs::create_dir_all(&assets).expect("create temp dir");
        let file = std::fs::File::create(assets.join("huge.png")).expect("create file");
        file.set_len(MAX_IMAGE_FILE_BYTES + 1).expect("set len");
        assert!(load_image_rgba("huge.png", true, Some(&assets)).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_loader_reads_safe_local_png_and_blocks_traversal() {
        let dir = std::env::temp_dir().join(format!(
            "trel-wgpu-content-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let nested = dir.join("assets");
        std::fs::create_dir_all(&nested).expect("create temp dir");
        let png = RgbaImage::new(2, 2, [255, 0, 0, 255].repeat(4));
        let bytes = png.encode_png().expect("encode png");
        std::fs::write(nested.join("dot.png"), &bytes).expect("write png");
        // A file outside the asset root must not be reachable through `..`.
        std::fs::write(dir.join("secret.png"), &bytes).expect("write secret");

        let loaded = load_image_rgba("dot.png", true, Some(&nested)).expect("load png");
        assert_eq!(loaded.width, 2);
        assert_eq!(loaded.height, 2);
        assert_eq!(&loaded.pixels[0..4], &[255, 0, 0, 255]);
        assert!(load_image_rgba("../secret.png", true, Some(&nested)).is_none());
        assert!(load_image_rgba("missing.png", true, Some(&nested)).is_none());
        assert!(load_image_rgba("dot.png", true, None).is_none());
        assert!(load_image_rgba("/etc/passwd", true, Some(&nested)).is_none());

        #[cfg(unix)]
        {
            let escape = nested.join("escape.png");
            std::os::unix::fs::symlink(dir.join("secret.png"), &escape).expect("symlink");
            assert!(load_image_rgba("escape.png", true, Some(&nested)).is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
