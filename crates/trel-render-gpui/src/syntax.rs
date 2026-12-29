//! Lightweight syntax highlighting tokens for native `CodeViewer`.
//!
//! This is intentionally a small, deterministic lexer rather than a full
//! parser: comments, strings, numbers, keywords and diff markers are enough to
//! improve readability of code and chat code blocks without shipping grammar
//! files or an extra dependency.

/// Semantic token class used to pick a theme color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
}

/// One highlighted text span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeToken {
    pub text: String,
    pub kind: TokenKind,
}

impl CodeToken {
    fn push(tokens: &mut Vec<CodeToken>, text: &str, kind: TokenKind) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = tokens.last_mut() {
            if last.kind == kind {
                last.text.push_str(text);
                return;
            }
        }
        tokens.push(CodeToken {
            text: text.to_string(),
            kind,
        });
    }
}

fn keywords_for_language(language: &str) -> &'static [&'static str] {
    let lang = language.trim().to_ascii_lowercase();
    match lang.as_str() {
        "rs" | "rust" => &[
            "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
            "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
            "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
            "trait", "true", "type", "unsafe", "use", "where", "while",
        ],
        "ts" | "typescript" | "js" | "javascript" | "tsx" | "jsx" => &[
            "as",
            "async",
            "await",
            "break",
            "case",
            "catch",
            "class",
            "const",
            "continue",
            "default",
            "else",
            "enum",
            "export",
            "extends",
            "false",
            "finally",
            "for",
            "from",
            "function",
            "if",
            "implements",
            "import",
            "in",
            "instanceof",
            "interface",
            "let",
            "new",
            "null",
            "return",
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
            "yield",
        ],
        "py" | "python" => &[
            "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
            "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import",
            "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return",
            "True", "try", "while", "with", "yield",
        ],
        "go" | "golang" => &[
            "break",
            "case",
            "chan",
            "const",
            "continue",
            "default",
            "defer",
            "else",
            "fallthrough",
            "for",
            "func",
            "go",
            "goto",
            "if",
            "import",
            "interface",
            "map",
            "package",
            "range",
            "return",
            "select",
            "struct",
            "switch",
            "type",
            "var",
        ],
        "json" => &["true", "false", "null"],
        _ => &[
            "true", "false", "null", "return", "if", "else", "for", "while", "function", "class",
            "struct", "fn", "let", "const", "var", "import", "from", "pub",
        ],
    }
}

/// Tokenizes one line of code for the given language hint.
///
/// Handles line comments (`//`, `#`, `--` depending on language), quoted
/// strings with escapes, numeric literals and language keywords.
pub fn highlight_line(line: &str, language: &str) -> Vec<CodeToken> {
    let lang = language.trim().to_ascii_lowercase();
    let keywords = keywords_for_language(&lang);
    let hash_comments = matches!(
        lang.as_str(),
        "py" | "python" | "sh" | "bash" | "toml" | "yaml"
    ) || lang.is_empty();
    let slash_comments = !matches!(lang.as_str(), "py" | "python" | "toml" | "yaml");
    let mut tokens = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            let start = i;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            CodeToken::push(&mut tokens, &text, TokenKind::Plain);
            continue;
        }
        let rest_is_slash_comment =
            slash_comments && ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/';
        let rest_is_hash_comment = hash_comments && ch == '#';
        if rest_is_slash_comment || rest_is_hash_comment {
            let text: String = chars[i..].iter().collect();
            CodeToken::push(&mut tokens, &text, TokenKind::Comment);
            break;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            let quote = ch;
            let start = i;
            i += 1;
            while i < chars.len() {
                let current = chars[i];
                i += 1;
                if current == '\\' && i < chars.len() {
                    i += 1;
                } else if current == quote {
                    break;
                }
            }
            let text: String = chars[start..i].iter().collect();
            CodeToken::push(&mut tokens, &text, TokenKind::String);
            continue;
        }
        if ch.is_ascii_digit()
            && (i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_'))
        {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '.' | '_'))
            {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            CodeToken::push(&mut tokens, &text, TokenKind::Number);
            continue;
        }
        if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            let kind = if keywords.contains(&text.as_str()) {
                TokenKind::Keyword
            } else {
                TokenKind::Plain
            };
            CodeToken::push(&mut tokens, &text, kind);
            continue;
        }
        CodeToken::push(&mut tokens, &ch.to_string(), TokenKind::Plain);
        i += 1;
    }
    tokens
}

/// Splits code into lines with their highlighting tokens.
pub fn highlight_code(code: &str, language: &str) -> Vec<Vec<CodeToken>> {
    if code.is_empty() {
        return Vec::new();
    }
    code.lines()
        .map(|line| highlight_line(line, language))
        .collect()
}

/// Splits the shared `trel-render-html::highlight` token stream into lines,
/// preserving the canonical HTML token categories (used by RichText fenced
/// code blocks and chat patches).
pub fn shared_highlight_lines(
    language: Option<&str>,
    code: &str,
) -> Vec<Vec<(trel_render_html::highlight::CodeTokenKind, String)>> {
    use trel_render_html::highlight::{highlight_code, CodeTokenKind};
    if code.is_empty() {
        return Vec::new();
    }
    let tokens = highlight_code(language, code);
    let mut lines: Vec<Vec<(CodeTokenKind, String)>> = vec![Vec::new()];
    for token in tokens {
        let mut rest = token.text;
        loop {
            match rest.split_once('\n') {
                Some((before, after)) => {
                    if !before.is_empty() {
                        if let Some(last) = lines.last_mut() {
                            last.push((token.kind, before.to_string()));
                        }
                    }
                    lines.push(Vec::new());
                    rest = after;
                    if rest.is_empty() {
                        break;
                    }
                }
                None => {
                    if !rest.is_empty() {
                        if let Some(last) = lines.last_mut() {
                            last.push((token.kind, rest.to_string()));
                        }
                    }
                    break;
                }
            }
        }
    }
    lines
}

/// Renders shared `trel-render-html::highlight` tokens as GPUI lines.
pub fn render_shared_code_lines(
    language: Option<&str>,
    code: &str,
    theme: &crate::theme::ResolvedTheme,
) -> Vec<gpui::AnyElement> {
    use gpui::prelude::*;
    use gpui::{div, px, SharedString};
    use trel_render_html::highlight::CodeTokenKind;

    use crate::components::render::styled_text;
    use crate::text::TypeScale;
    use crate::theme::Color;

    let lines = shared_highlight_lines(language, code);
    if lines.is_empty() {
        return vec![div().h(px(17.0)).into_any_element()];
    }
    lines
        .into_iter()
        .map(|line| {
            if line.is_empty() {
                return div().h(px(17.0)).into_any_element();
            }
            let mut row = div().flex().flex_row().items_start().min_h(px(17.0));
            for (kind, text) in line {
                let color = match kind {
                    CodeTokenKind::Keyword
                    | CodeTokenKind::Type
                    | CodeTokenKind::Tag
                    | CodeTokenKind::Function
                    | CodeTokenKind::DiffAdd
                    | CodeTokenKind::DiffHunk => theme.colors.accent_dot,
                    CodeTokenKind::String => theme.colors.ink,
                    CodeTokenKind::Number
                    | CodeTokenKind::Attribute
                    | CodeTokenKind::Property
                    | CodeTokenKind::Operator
                    | CodeTokenKind::Punctuation => theme.colors.ink_secondary,
                    CodeTokenKind::Comment | CodeTokenKind::Meta | CodeTokenKind::DiffDel => {
                        theme.colors.ink_muted
                    }
                    CodeTokenKind::Variable => Color::new(
                        theme.colors.ink.r,
                        theme.colors.ink.g,
                        theme.colors.ink.b,
                        theme.colors.ink.a,
                    ),
                    CodeTokenKind::Plain => Color::new(
                        theme.colors.ink.r,
                        theme.colors.ink.g,
                        theme.colors.ink.b,
                        theme.colors.ink.a,
                    ),
                };
                let mut element = div().child(SharedString::from(text));
                if kind == CodeTokenKind::Comment {
                    element = element.italic();
                }
                if kind == CodeTokenKind::DiffDel {
                    element = element.line_through();
                }
                row = row.child(styled_text(element, theme, TypeScale::Mono, color));
            }
            row.into_any_element()
        })
        .collect()
}

/// Renders one highlighted code line as a GPUI text row.
pub fn render_code_line(
    line: &[CodeToken],
    theme: &crate::theme::ResolvedTheme,
) -> gpui::AnyElement {
    use crate::components::render::styled_text;
    use crate::text::TypeScale;
    use crate::theme::Color;
    use gpui::prelude::*;
    use gpui::{div, px, SharedString};

    if line.is_empty() {
        return div().h(px(17.0)).into_any_element();
    }
    let mut row = div().flex().flex_row().items_start().min_h(px(17.0));
    for token in line {
        let color = match token.kind {
            TokenKind::Keyword => theme.colors.accent_dot,
            TokenKind::String => theme.colors.ink,
            TokenKind::Comment => theme.colors.ink_muted,
            TokenKind::Number => theme.colors.ink_secondary,
            TokenKind::Plain => Color::new(
                theme.colors.ink.r,
                theme.colors.ink.g,
                theme.colors.ink.b,
                1.0,
            ),
        };
        let mut element = div().child(SharedString::from(token.text.clone()));
        if token.kind == TokenKind::Comment {
            element = element.italic();
        }
        row = row.child(styled_text(element, theme, TypeScale::Mono, color));
    }
    row.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_rust_keywords_strings_comments_and_numbers() {
        let tokens = highlight_line(r#"let count = 42; // note "#, "rust");
        assert!(tokens
            .iter()
            .any(|token| token.kind == TokenKind::Keyword && token.text == "let"));
        assert!(tokens
            .iter()
            .any(|token| token.kind == TokenKind::Number && token.text == "42"));
        assert!(tokens
            .iter()
            .any(|token| token.kind == TokenKind::Comment && token.text == "// note "));
        let string = highlight_line(r#"let x = "hello \"world\"";"#, "rs");
        assert!(
            string.iter().any(
                |token| token.kind == TokenKind::String && token.text == r#""hello \"world\"""#
            ),
            "string with escaped quote should stay one token: {string:?}"
        );
        assert!(!string.iter().any(|token| token.kind == TokenKind::Comment));
    }

    #[test]
    fn python_and_json_languages_use_appropriate_comment_markers() {
        let py = highlight_line("def f(): # comment", "python");
        assert!(py
            .iter()
            .any(|token| token.kind == TokenKind::Keyword && token.text == "def"));
        assert!(py
            .iter()
            .any(|token| token.kind == TokenKind::Comment && token.text == "# comment"));
        let json = highlight_line(r#"{"ok": true}"#, "json");
        assert!(json
            .iter()
            .any(|token| token.kind == TokenKind::Keyword && token.text == "true"));
        let lines = highlight_code("let x = 1;\nlet y = 2;", "rust");
        assert_eq!(lines.len(), 2);
        assert!(highlight_code("", "rust").is_empty());
    }

    #[test]
    fn shared_highlight_reuses_html_tokenizer_and_splits_lines() {
        let lines = shared_highlight_lines(Some("rust"), "fn main() {\n    let x = 1;\n}");
        assert_eq!(lines.len(), 3);
        assert!(lines[0].iter().any(|(kind, text)| {
            *kind == trel_render_html::highlight::CodeTokenKind::Keyword && text == "fn"
        }));
        assert!(lines[1].iter().any(|(kind, text)| *kind
            == trel_render_html::highlight::CodeTokenKind::Number
            && text == "1"));
        // Unknown language falls back to plain tokens without losing text.
        let plain = shared_highlight_lines(Some("made-up"), "hello world");
        let joined: String = plain[0].iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(joined, "hello world");
        assert!(shared_highlight_lines(None, "").is_empty());
    }

    #[test]
    fn multiline_code_keeps_plain_text_intact() {
        let tokens = highlight_line("hello_world + 3.14", "unknown");
        let joined: String = tokens.iter().map(|token| token.text.as_str()).collect();
        assert_eq!(joined, "hello_world + 3.14");
        assert!(tokens
            .iter()
            .any(|token| token.kind == TokenKind::Number && token.text == "3.14"));
    }
}
