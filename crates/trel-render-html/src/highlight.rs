//! Lightweight, escaping-first syntax highlighting for Markdown fenced code blocks.
//!
//! This is intentionally an approximate lexer rather than a full parser per language: it
//! recognizes comments, strings, numbers, keywords, common identifiers and markup/CSS/diff
//! shapes without any external dependencies. Unsupported or missing languages fall back to
//! a single plain token, which renders exactly as escaped source text.
//!
//! Security model: the tokenizer only slices the source text and every emitted slice is
//! escaped with [`crate::escape_html`] at render time. Source text can never become markup.

use crate::escape_html;
use std::fmt::Write as _;

/// Token category produced by [`highlight_code`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeTokenKind {
    Plain,
    Keyword,
    Type,
    String,
    Number,
    Comment,
    Operator,
    Punctuation,
    Function,
    Property,
    Tag,
    Attribute,
    Meta,
    Variable,
    DiffAdd,
    DiffDel,
    DiffHunk,
}

impl CodeTokenKind {
    /// Stable token name (also used as the `trel-tok-<name>` CSS class suffix).
    pub fn as_str(self) -> &'static str {
        match self {
            CodeTokenKind::Plain => "plain",
            CodeTokenKind::Keyword => "keyword",
            CodeTokenKind::Type => "type",
            CodeTokenKind::String => "string",
            CodeTokenKind::Number => "number",
            CodeTokenKind::Comment => "comment",
            CodeTokenKind::Operator => "operator",
            CodeTokenKind::Punctuation => "punct",
            CodeTokenKind::Function => "function",
            CodeTokenKind::Property => "property",
            CodeTokenKind::Tag => "tag",
            CodeTokenKind::Attribute => "attr",
            CodeTokenKind::Meta => "meta",
            CodeTokenKind::Variable => "variable",
            CodeTokenKind::DiffAdd => "add",
            CodeTokenKind::DiffDel => "del",
            CodeTokenKind::DiffHunk => "hunk",
        }
    }

    /// CSS class name for non-plain tokens.
    pub fn css_class(self) -> Option<&'static str> {
        match self {
            CodeTokenKind::Plain => None,
            CodeTokenKind::Keyword => Some("trel-tok-keyword"),
            CodeTokenKind::Type => Some("trel-tok-type"),
            CodeTokenKind::String => Some("trel-tok-string"),
            CodeTokenKind::Number => Some("trel-tok-number"),
            CodeTokenKind::Comment => Some("trel-tok-comment"),
            CodeTokenKind::Operator => Some("trel-tok-operator"),
            CodeTokenKind::Punctuation => Some("trel-tok-punct"),
            CodeTokenKind::Function => Some("trel-tok-function"),
            CodeTokenKind::Property => Some("trel-tok-property"),
            CodeTokenKind::Tag => Some("trel-tok-tag"),
            CodeTokenKind::Attribute => Some("trel-tok-attr"),
            CodeTokenKind::Meta => Some("trel-tok-meta"),
            CodeTokenKind::Variable => Some("trel-tok-variable"),
            CodeTokenKind::DiffAdd => Some("trel-tok-add"),
            CodeTokenKind::DiffDel => Some("trel-tok-del"),
            CodeTokenKind::DiffHunk => Some("trel-tok-hunk"),
        }
    }
}

/// One borrowed slice of source text and its token category.
///
/// Concatenating `token.text` across all tokens always reproduces the exact input code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeToken<'a> {
    pub kind: CodeTokenKind,
    pub text: &'a str,
}

/// Supported language families. Anything else is rendered as plain escaped code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    Rust,
    Json,
    JavaScript,
    Python,
    Shell,
    Toml,
    Markup,
    Css,
    Diff,
}

fn normalize_language(raw: &str) -> Option<Language> {
    let token = raw.trim().to_ascii_lowercase();
    match token.as_str() {
        "rust" | "rs" => Some(Language::Rust),
        "json" | "jsonc" => Some(Language::Json),
        "js" | "javascript" | "jsx" | "ts" | "typescript" | "tsx" | "mjs" | "cjs" => {
            Some(Language::JavaScript)
        }
        "py" | "python" | "python3" => Some(Language::Python),
        "bash" | "sh" | "shell" | "zsh" => Some(Language::Shell),
        "toml" => Some(Language::Toml),
        "html" | "htm" | "xml" | "xhtml" | "svg" => Some(Language::Markup),
        "css" | "scss" | "less" => Some(Language::Css),
        "diff" | "udiff" => Some(Language::Diff),
        _ => None,
    }
}

/// Tokenizes `code` using the approximate lexer for `language`.
///
/// `language` accepts the same first-word info tokens as Markdown fences (for example
/// `rust`, `json`, `js`, `ts`, `python`, `bash`, `toml`, `html`, `xml`, `css`, `diff`).
/// Unknown languages return one [`CodeTokenKind::Plain`] token covering the input.
pub fn highlight_code<'a>(language: Option<&str>, code: &'a str) -> Vec<CodeToken<'a>> {
    if code.is_empty() {
        return Vec::new();
    }
    let Some(language) = language.and_then(normalize_language) else {
        return vec![CodeToken {
            kind: CodeTokenKind::Plain,
            text: code,
        }];
    };
    match language {
        Language::Rust => highlight_rust(code),
        Language::Json => highlight_json(code),
        Language::JavaScript => highlight_javascript(code),
        Language::Python => highlight_python(code),
        Language::Shell => highlight_shell(code),
        Language::Toml => highlight_toml(code),
        Language::Markup => highlight_markup(code),
        Language::Css => highlight_css(code),
        Language::Diff => highlight_diff(code),
    }
}

/// Renders highlighted code as escaped HTML spans using the `trel-tok-*` classes.
pub fn render_highlighted_html(language: Option<&str>, code: &str) -> String {
    let tokens = highlight_code(language, code);
    let mut out = String::with_capacity(code.len() + tokens.len() * 16);
    for token in tokens {
        match token.kind.css_class() {
            Some(class) => {
                let _ = write!(
                    out,
                    r#"<span class="{class}">{}</span>"#,
                    escape_html(token.text)
                );
            }
            None => out.push_str(&escape_html(token.text)),
        }
    }
    out
}

struct Scanner<'a> {
    src: &'a str,
    pos: usize,
    out: Vec<CodeToken<'a>>,
}

impl<'a> Scanner<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            out: Vec::new(),
        }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn peek_nth(&self, n: usize) -> Option<char> {
        self.rest().chars().nth(n)
    }

    fn starts_with(&self, prefix: &str) -> bool {
        self.rest().starts_with(prefix)
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn advance_bytes(&mut self, len: usize) {
        self.pos += len;
        debug_assert!(self.src.is_char_boundary(self.pos));
    }

    fn take_while<F>(&mut self, mut predicate: F) -> &'a str
    where
        F: FnMut(char) -> bool,
    {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if predicate(ch) {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        &self.src[start..self.pos]
    }

    fn take_line(&mut self) -> &'a str {
        self.take_while(|ch| ch != '\n')
    }

    fn emit(&mut self, kind: CodeTokenKind, text: &'a str) {
        if !text.is_empty() {
            self.out.push(CodeToken { kind, text });
        }
    }

    fn scan_quoted(&mut self, quote: char, allow_newline: bool) -> &'a str {
        let start = self.pos;
        self.bump();
        while let Some(ch) = self.peek() {
            if ch == '\\' {
                self.bump();
                if self.peek().is_some() {
                    self.bump();
                }
                continue;
            }
            if ch == quote {
                self.bump();
                break;
            }
            if !allow_newline && ch == '\n' {
                break;
            }
            self.bump();
        }
        &self.src[start..self.pos]
    }

    fn scan_triple_quoted(&mut self, quote: char) -> &'a str {
        let start = self.pos;
        let triple = if quote == '"' { "\"\"\"" } else { "'''" };
        self.advance_bytes(triple.len());
        while !self.rest().is_empty() {
            if self.starts_with(triple) {
                self.advance_bytes(triple.len());
                break;
            }
            if self.peek() == Some('\\') {
                self.bump();
                if self.peek().is_some() {
                    self.bump();
                }
                continue;
            }
            self.bump();
        }
        &self.src[start..self.pos]
    }

    fn scan_block_comment(&mut self, nested: bool) -> &'a str {
        let start = self.pos;
        self.advance_bytes(2);
        let mut depth = 1usize;
        while !self.rest().is_empty() {
            if self.starts_with("*/") {
                self.advance_bytes(2);
                depth -= 1;
                if depth == 0 {
                    break;
                }
            } else if nested && self.starts_with("/*") {
                self.advance_bytes(2);
                depth += 1;
            } else {
                self.bump();
            }
        }
        &self.src[start..self.pos]
    }

    fn scan_number(&mut self) -> &'a str {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            let exponent_sign =
                (ch == '+' || ch == '-') && self.src[..self.pos].ends_with(['e', 'E']);
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || exponent_sign {
                self.bump();
            } else {
                break;
            }
        }
        &self.src[start..self.pos]
    }

    fn lookahead_non_space(&self) -> Option<char> {
        self.rest().chars().find(|ch| !ch.is_whitespace())
    }

    fn previous_non_space(&self) -> Option<char> {
        self.src[..self.pos]
            .chars()
            .rev()
            .find(|ch| !ch.is_whitespace())
    }

    fn finish(self) -> Vec<CodeToken<'a>> {
        self.out
    }
}

fn is_ident_start(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_js_ident_continue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

fn is_number_start(scanner: &Scanner<'_>) -> bool {
    match scanner.peek() {
        Some(ch) if ch.is_ascii_digit() => true,
        Some('.') => matches!(scanner.peek_nth(1), Some(next) if next.is_ascii_digit()),
        _ => false,
    }
}

fn is_operator_char(ch: char) -> bool {
    matches!(
        ch,
        '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' | '&' | '|' | '^' | '~' | '?'
    )
}

fn is_punctuation_char(ch: char) -> bool {
    matches!(
        ch,
        '(' | ')' | '[' | ']' | '{' | '}' | ',' | '.' | ';' | ':'
    )
}

const RUST_KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "const",
    "continue",
    "crate",
    "dyn",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "pub",
    "ref",
    "return",
    "self",
    "Self",
    "static",
    "struct",
    "super",
    "trait",
    "true",
    "type",
    "unsafe",
    "use",
    "where",
    "while",
    "try",
    "union",
    "macro_rules",
];

const RUST_PRIMITIVES: &[&str] = &[
    "bool", "char", "str", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64",
    "u128", "usize", "f32", "f64",
];

fn rust_prefixed_string<'a>(scanner: &mut Scanner<'a>) -> Option<&'a str> {
    let rest = scanner.rest();
    let bytes = rest.as_bytes();
    let start = scanner.pos;
    let mut index = 0usize;
    if bytes.get(index) == Some(&b'b') {
        index += 1;
    }
    if bytes.get(index) == Some(&b'r') {
        index += 1;
        let hash_start = index;
        while bytes.get(index) == Some(&b'#') {
            index += 1;
        }
        if bytes.get(index) != Some(&b'"') {
            return None;
        }
        let hashes = index - hash_start;
        scanner.pos += index + 1;
        let closing = format!("\"{}", "#".repeat(hashes));
        if let Some(found) = scanner.rest().find(&closing) {
            scanner.pos += found + closing.len();
        } else {
            scanner.pos = scanner.src.len();
        }
        return Some(&scanner.src[start..scanner.pos]);
    }
    if index == 1 && bytes.get(1) == Some(&b'"') {
        scanner.pos += 1;
        let _ = scanner.scan_quoted('"', true);
        return Some(&scanner.src[start..scanner.pos]);
    }
    if index == 0 && bytes.first() == Some(&b'"') {
        let _ = scanner.scan_quoted('"', true);
        return Some(&scanner.src[start..scanner.pos]);
    }
    None
}

fn rust_char_or_lifetime<'a>(scanner: &mut Scanner<'a>) -> (CodeTokenKind, &'a str) {
    let start = scanner.pos;
    scanner.bump(); // opening quote
    if scanner.peek() == Some('\\') {
        scanner.bump();
        match scanner.bump() {
            Some('u') if scanner.peek() == Some('{') => {
                scanner.bump();
                while let Some(ch) = scanner.bump() {
                    if ch == '}' {
                        break;
                    }
                }
            }
            Some(_) => {}
            None => {}
        }
        if scanner.peek() == Some('\'') {
            scanner.bump();
        }
        return (CodeTokenKind::String, &scanner.src[start..scanner.pos]);
    }
    if let Some(ch) = scanner.peek() {
        if ch != '\'' && ch != '\n' {
            let after = ch.len_utf8();
            if scanner.rest()[after..].starts_with('\'') {
                scanner.pos += after + 1;
                return (CodeTokenKind::String, &scanner.src[start..scanner.pos]);
            }
        }
    }
    while let Some(ch) = scanner.peek() {
        if ch.is_alphanumeric() || ch == '_' {
            scanner.bump();
        } else {
            break;
        }
    }
    (CodeTokenKind::Type, &scanner.src[start..scanner.pos])
}

fn highlight_rust(code: &str) -> Vec<CodeToken<'_>> {
    let mut scanner = Scanner::new(code);
    while let Some(ch) = scanner.peek() {
        if ch.is_whitespace() {
            let text = scanner.take_while(char::is_whitespace);
            scanner.emit(CodeTokenKind::Plain, text);
            continue;
        }
        if scanner.starts_with("//") {
            let text = scanner.take_line();
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if scanner.starts_with("/*") {
            let text = scanner.scan_block_comment(true);
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if let Some(text) = rust_prefixed_string(&mut scanner) {
            scanner.emit(CodeTokenKind::String, text);
            continue;
        }
        if ch == '\'' {
            let (kind, text) = rust_char_or_lifetime(&mut scanner);
            scanner.emit(kind, text);
            continue;
        }
        if is_number_start(&scanner) {
            let text = scanner.scan_number();
            scanner.emit(CodeTokenKind::Number, text);
            continue;
        }
        if is_ident_start(ch) {
            let text = scanner.take_while(is_ident_continue);
            let next = scanner.lookahead_non_space();
            let kind = if RUST_KEYWORDS.contains(&text) {
                CodeTokenKind::Keyword
            } else if RUST_PRIMITIVES.contains(&text) {
                CodeTokenKind::Type
            } else if next == Some('(') || next == Some('!') {
                CodeTokenKind::Function
            } else if text.chars().next().is_some_and(char::is_uppercase) {
                CodeTokenKind::Type
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_operator_char(ch) {
            let text = scanner.take_while(is_operator_char);
            scanner.emit(CodeTokenKind::Operator, text);
            continue;
        }
        if is_punctuation_char(ch) {
            scanner.bump();
            let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
            scanner.emit(CodeTokenKind::Punctuation, text);
            continue;
        }
        scanner.bump();
        let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
        scanner.emit(CodeTokenKind::Plain, text);
    }
    scanner.finish()
}

const JSON_KEYWORDS: &[&str] = &["true", "false", "null"];

fn highlight_json(code: &str) -> Vec<CodeToken<'_>> {
    let mut scanner = Scanner::new(code);
    while let Some(ch) = scanner.peek() {
        if ch.is_whitespace() {
            let text = scanner.take_while(char::is_whitespace);
            scanner.emit(CodeTokenKind::Plain, text);
            continue;
        }
        if ch == '"' || ch == '\'' {
            let text = scanner.scan_quoted(ch, false);
            let kind = if scanner.lookahead_non_space() == Some(':') {
                CodeTokenKind::Property
            } else {
                CodeTokenKind::String
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_number_start(&scanner) {
            let text = scanner.scan_number();
            scanner.emit(CodeTokenKind::Number, text);
            continue;
        }
        if is_ident_start(ch) {
            let text = scanner.take_while(is_ident_continue);
            let kind = if JSON_KEYWORDS.contains(&text) {
                CodeTokenKind::Keyword
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_operator_char(ch) {
            scanner.bump();
            let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
            scanner.emit(CodeTokenKind::Operator, text);
            continue;
        }
        scanner.bump();
        let kind = if is_punctuation_char(ch) {
            CodeTokenKind::Punctuation
        } else {
            CodeTokenKind::Plain
        };
        let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
        scanner.emit(kind, text);
    }
    scanner.finish()
}

const JS_KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "declare",
    "default",
    "delete",
    "do",
    "else",
    "enum",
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
    "keyof",
    "let",
    "namespace",
    "new",
    "null",
    "of",
    "private",
    "protected",
    "public",
    "readonly",
    "return",
    "satisfies",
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
];

const JS_TYPE_WORDS: &[&str] = &[
    "any", "boolean", "never", "number", "object", "string", "symbol", "unknown", "bigint",
];

fn highlight_javascript(code: &str) -> Vec<CodeToken<'_>> {
    let mut scanner = Scanner::new(code);
    while let Some(ch) = scanner.peek() {
        if ch.is_whitespace() {
            let text = scanner.take_while(char::is_whitespace);
            scanner.emit(CodeTokenKind::Plain, text);
            continue;
        }
        if scanner.starts_with("//") {
            let text = scanner.take_line();
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if scanner.starts_with("/*") {
            let text = scanner.scan_block_comment(false);
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if ch == '"' || ch == '\'' {
            let text = scanner.scan_quoted(ch, false);
            scanner.emit(CodeTokenKind::String, text);
            continue;
        }
        if ch == '`' {
            let text = scanner.scan_quoted('`', true);
            scanner.emit(CodeTokenKind::String, text);
            continue;
        }
        if is_number_start(&scanner) {
            let text = scanner.scan_number();
            scanner.emit(CodeTokenKind::Number, text);
            continue;
        }
        if is_ident_start(ch) || (ch == '$' && scanner.peek_nth(1).is_some()) {
            let text = scanner.take_while(is_js_ident_continue);
            let preceded_by_dot = scanner.previous_non_space() == Some('.');
            let next = scanner.lookahead_non_space();
            let kind = if JS_KEYWORDS.contains(&text) {
                CodeTokenKind::Keyword
            } else if JS_TYPE_WORDS.contains(&text) {
                CodeTokenKind::Type
            } else if preceded_by_dot {
                CodeTokenKind::Property
            } else if next == Some('(') {
                CodeTokenKind::Function
            } else if text.chars().next().is_some_and(char::is_uppercase) {
                CodeTokenKind::Type
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_operator_char(ch) {
            let text = scanner.take_while(is_operator_char);
            scanner.emit(CodeTokenKind::Operator, text);
            continue;
        }
        if is_punctuation_char(ch) {
            scanner.bump();
            let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
            scanner.emit(CodeTokenKind::Punctuation, text);
            continue;
        }
        scanner.bump();
        let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
        scanner.emit(CodeTokenKind::Plain, text);
    }
    scanner.finish()
}

const PYTHON_KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "case", "class",
    "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if",
    "import", "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return",
    "self", "cls", "try", "while", "with", "yield",
];

fn python_string_prefix(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut index = 0usize;
    while index < 2 && index < bytes.len() {
        if matches!(
            bytes[index],
            b'r' | b'R' | b'b' | b'B' | b'u' | b'U' | b'f' | b'F'
        ) {
            index += 1;
        } else {
            break;
        }
    }
    if index > 0 && matches!(bytes.get(index), Some(b'\'') | Some(b'"')) {
        Some(index)
    } else {
        None
    }
}

fn python_looks_like_string(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    if matches!(bytes.first(), Some(b'\'') | Some(b'"')) {
        return true;
    }
    python_string_prefix(rest).is_some()
}

fn scan_python_string<'a>(scanner: &mut Scanner<'a>) -> &'a str {
    let start = scanner.pos;
    if let Some(prefix) = python_string_prefix(scanner.rest()) {
        scanner.advance_bytes(prefix);
    }
    if scanner.starts_with("\"\"\"") || scanner.starts_with("'''") {
        let quote = scanner.peek().unwrap_or('"');
        scanner.advance_bytes(3);
        let triple = if quote == '"' { "\"\"\"" } else { "'''" };
        while !scanner.rest().is_empty() {
            if scanner.starts_with(triple) {
                scanner.advance_bytes(3);
                break;
            }
            if scanner.peek() == Some('\\') {
                scanner.bump();
                if scanner.peek().is_some() {
                    scanner.bump();
                }
                continue;
            }
            scanner.bump();
        }
    } else if let Some(quote) = scanner.peek() {
        let _ = scanner.scan_quoted(quote, false);
    }
    &scanner.src[start..scanner.pos]
}

fn highlight_python(code: &str) -> Vec<CodeToken<'_>> {
    let mut scanner = Scanner::new(code);
    while let Some(ch) = scanner.peek() {
        if ch.is_whitespace() {
            let text = scanner.take_while(char::is_whitespace);
            scanner.emit(CodeTokenKind::Plain, text);
            continue;
        }
        if ch == '#' {
            let text = scanner.take_line();
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if ch == '@' {
            let start = scanner.pos;
            scanner.bump();
            while let Some(next) = scanner.peek() {
                if is_ident_continue(next) || next == '.' {
                    scanner.bump();
                } else {
                    break;
                }
            }
            let text = &code[start..scanner.pos];
            scanner.emit(CodeTokenKind::Meta, text);
            continue;
        }
        if python_looks_like_string(scanner.rest()) {
            let text = scan_python_string(&mut scanner);
            scanner.emit(CodeTokenKind::String, text);
            continue;
        }
        if is_number_start(&scanner) {
            let text = scanner.scan_number();
            scanner.emit(CodeTokenKind::Number, text);
            continue;
        }
        if is_ident_start(ch) {
            let text = scanner.take_while(is_ident_continue);
            let next = scanner.lookahead_non_space();
            let kind = if PYTHON_KEYWORDS.contains(&text) {
                CodeTokenKind::Keyword
            } else if next == Some('(') {
                CodeTokenKind::Function
            } else if text.chars().next().is_some_and(char::is_uppercase) {
                CodeTokenKind::Type
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_operator_char(ch) {
            let text = scanner.take_while(is_operator_char);
            scanner.emit(CodeTokenKind::Operator, text);
            continue;
        }
        if is_punctuation_char(ch) {
            scanner.bump();
            let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
            scanner.emit(CodeTokenKind::Punctuation, text);
            continue;
        }
        scanner.bump();
        let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
        scanner.emit(CodeTokenKind::Plain, text);
    }
    scanner.finish()
}

const SHELL_KEYWORDS: &[&str] = &[
    "alias", "break", "builtin", "case", "command", "continue", "coproc", "declare", "do", "done",
    "elif", "else", "esac", "eval", "exec", "exit", "export", "false", "fi", "for", "function",
    "if", "in", "local", "readonly", "return", "select", "set", "shift", "source", "then", "time",
    "trap", "true", "typeset", "unalias", "unset", "until", "while",
];

fn shell_comment_start(src: &str, pos: usize) -> bool {
    match src[..pos].chars().next_back() {
        None => true,
        Some('\n') => true,
        Some(ch) if ch.is_whitespace() || matches!(ch, ';' | '|' | '&' | '(') => true,
        Some(_) => false,
    }
}

fn highlight_shell(code: &str) -> Vec<CodeToken<'_>> {
    let mut scanner = Scanner::new(code);
    while let Some(ch) = scanner.peek() {
        if ch.is_whitespace() {
            let text = scanner.take_while(char::is_whitespace);
            scanner.emit(CodeTokenKind::Plain, text);
            continue;
        }
        if ch == '#' && shell_comment_start(code, scanner.pos) {
            let text = scanner.take_line();
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if ch == '\'' || ch == '"' {
            let text = scanner.scan_quoted(ch, true);
            scanner.emit(CodeTokenKind::String, text);
            continue;
        }
        if ch == '$' {
            let start = scanner.pos;
            scanner.bump();
            match scanner.peek() {
                Some('{') => {
                    scanner.bump();
                    while let Some(next) = scanner.bump() {
                        if next == '}' {
                            break;
                        }
                    }
                }
                Some('(') => {
                    // Command substitution: keep `$` as an operator and let the inner text lex.
                    let text = &code[start..scanner.pos];
                    scanner.emit(CodeTokenKind::Operator, text);
                    continue;
                }
                Some(next)
                    if is_ident_continue(next)
                        || matches!(next, '@' | '*' | '#' | '?' | '$' | '!') =>
                {
                    while let Some(next) = scanner.peek() {
                        if is_ident_continue(next) {
                            scanner.bump();
                        } else {
                            break;
                        }
                    }
                }
                _ => {}
            }
            let text = &code[start..scanner.pos];
            let kind = if text.len() > 1 {
                CodeTokenKind::Variable
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_number_start(&scanner) {
            let text = scanner.scan_number();
            scanner.emit(CodeTokenKind::Number, text);
            continue;
        }
        if ch == '-' {
            let next = scanner.peek_nth(1);
            if matches!(next, Some(next) if next.is_ascii_alphanumeric() || next == '-') {
                let text = scanner.take_while(|next| !next.is_whitespace());
                scanner.emit(CodeTokenKind::Meta, text);
                continue;
            }
        }
        if is_ident_start(ch) {
            let text = scanner.take_while(is_ident_continue);
            let next = scanner.lookahead_non_space();
            let kind = if SHELL_KEYWORDS.contains(&text) {
                CodeTokenKind::Keyword
            } else if next == Some('(') {
                CodeTokenKind::Function
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_operator_char(ch) {
            let text = scanner.take_while(is_operator_char);
            scanner.emit(CodeTokenKind::Operator, text);
            continue;
        }
        if is_punctuation_char(ch) {
            scanner.bump();
            let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
            scanner.emit(CodeTokenKind::Punctuation, text);
            continue;
        }
        scanner.bump();
        let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
        scanner.emit(CodeTokenKind::Plain, text);
    }
    scanner.finish()
}

fn line_prefix_is_whitespace(src: &str, pos: usize) -> bool {
    src[..pos]
        .rsplit_once('\n')
        .map(|(_, prefix)| prefix.trim().is_empty())
        .unwrap_or_else(|| src[..pos].trim().is_empty())
}

fn scan_toml_string<'a>(scanner: &mut Scanner<'a>) -> &'a str {
    let start = scanner.pos;
    if scanner.starts_with("\"\"\"") || scanner.starts_with("'''") {
        let quote = scanner.peek().unwrap_or('"');
        let text = scanner.scan_triple_quoted(quote);
        return text;
    }
    let quote = scanner.peek().unwrap_or('"');
    let _ = scanner.scan_quoted(quote, false);
    &scanner.src[start..scanner.pos]
}

fn highlight_toml(code: &str) -> Vec<CodeToken<'_>> {
    let mut scanner = Scanner::new(code);
    while let Some(ch) = scanner.peek() {
        if ch.is_whitespace() {
            let text = scanner.take_while(char::is_whitespace);
            scanner.emit(CodeTokenKind::Plain, text);
            continue;
        }
        if ch == '#' {
            let text = scanner.take_line();
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if ch == '[' && line_prefix_is_whitespace(code, scanner.pos) {
            let start = scanner.pos;
            scanner.take_while(|next| next != '\n');
            let text = &code[start..scanner.pos];
            scanner.emit(CodeTokenKind::Meta, text);
            continue;
        }
        if ch == '"' || ch == '\'' {
            let text = scan_toml_string(&mut scanner);
            let kind = if scanner.lookahead_non_space() == Some('=') {
                CodeTokenKind::Property
            } else {
                CodeTokenKind::String
            };
            scanner.emit(kind, text);
            continue;
        }
        if ch.is_ascii_digit() {
            let text = scanner.take_while(|next| {
                next.is_ascii_alphanumeric()
                    || matches!(next, '_' | '.' | '-' | ':' | '+' | 'T' | 'Z')
            });
            scanner.emit(CodeTokenKind::Number, text);
            continue;
        }
        if is_ident_start(ch) {
            let text = scanner
                .take_while(|next| next.is_ascii_alphanumeric() || matches!(next, '_' | '-' | '.'));
            let next = scanner.lookahead_non_space();
            let kind = if next == Some('=') {
                CodeTokenKind::Property
            } else if matches!(text, "true" | "false" | "inf" | "nan") {
                CodeTokenKind::Keyword
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if ch == '=' {
            scanner.bump();
            scanner.emit(CodeTokenKind::Operator, "=");
            continue;
        }
        if is_punctuation_char(ch) {
            scanner.bump();
            let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
            scanner.emit(CodeTokenKind::Punctuation, text);
            continue;
        }
        scanner.bump();
        let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
        scanner.emit(CodeTokenKind::Plain, text);
    }
    scanner.finish()
}

fn is_markup_name_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | ':' | '-' | '.')
}

fn scan_until_or_eof<'a>(scanner: &mut Scanner<'a>, closing: &str) -> &'a str {
    let start = scanner.pos;
    if let Some(found) = scanner.rest().find(closing) {
        scanner.advance_bytes(found + closing.len());
    } else {
        scanner.pos = scanner.src.len();
    }
    &scanner.src[start..scanner.pos]
}

fn highlight_markup(code: &str) -> Vec<CodeToken<'_>> {
    let mut scanner = Scanner::new(code);
    while let Some(ch) = scanner.peek() {
        if ch != '<' {
            let text = scanner.take_while(|next| next != '<');
            scanner.emit(CodeTokenKind::Plain, text);
            continue;
        }
        if scanner.starts_with("<!--") {
            let text = scan_until_or_eof(&mut scanner, "-->");
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if scanner.starts_with("<![CDATA[") {
            let text = scan_until_or_eof(&mut scanner, "]]>");
            scanner.emit(CodeTokenKind::Meta, text);
            continue;
        }
        if scanner.starts_with("<!") || scanner.starts_with("<?") {
            let text = scan_until_or_eof(&mut scanner, ">");
            scanner.emit(CodeTokenKind::Meta, text);
            continue;
        }
        let next = scanner.peek_nth(1);
        let is_tag = next.is_some_and(|next| {
            next.is_ascii_alphabetic() || matches!(next, '_' | ':' | '/' | '!')
        });
        if !is_tag {
            scanner.bump();
            scanner.emit(CodeTokenKind::Plain, "<");
            continue;
        }
        scanner.bump();
        scanner.emit(CodeTokenKind::Punctuation, "<");
        if scanner.peek() == Some('/') {
            scanner.bump();
            scanner.emit(CodeTokenKind::Punctuation, "/");
        }
        if let Some(first) = scanner.peek() {
            if first.is_ascii_alphabetic() || matches!(first, '_' | ':') {
                let start = scanner.pos;
                scanner.take_while(is_markup_name_char);
                let text = &code[start..scanner.pos];
                scanner.emit(CodeTokenKind::Tag, text);
            }
        }
        while let Some(inner) = scanner.peek() {
            if inner == '>' {
                scanner.bump();
                scanner.emit(CodeTokenKind::Punctuation, ">");
                break;
            }
            if inner == '/' && scanner.peek_nth(1) == Some('>') {
                scanner.advance_bytes(2);
                scanner.emit(CodeTokenKind::Punctuation, "/>");
                break;
            }
            if inner.is_whitespace() {
                let text = scanner.take_while(char::is_whitespace);
                scanner.emit(CodeTokenKind::Plain, text);
                continue;
            }
            if inner == '=' {
                scanner.bump();
                scanner.emit(CodeTokenKind::Operator, "=");
                continue;
            }
            if inner == '"' || inner == '\'' {
                let text = scanner.scan_quoted(inner, true);
                scanner.emit(CodeTokenKind::String, text);
                continue;
            }
            if inner == '<' {
                break;
            }
            let start = scanner.pos;
            scanner.take_while(|next| {
                !next.is_whitespace() && !matches!(next, '=' | '>' | '/' | '"' | '\'' | '<')
            });
            let text = &code[start..scanner.pos];
            if text.is_empty() {
                scanner.bump();
                let ch = &code[start..scanner.pos];
                scanner.emit(CodeTokenKind::Plain, ch);
            } else {
                scanner.emit(CodeTokenKind::Attribute, text);
            }
        }
    }
    scanner.finish()
}

fn highlight_css(code: &str) -> Vec<CodeToken<'_>> {
    let mut scanner = Scanner::new(code);
    let mut brace_depth = 0usize;
    while let Some(ch) = scanner.peek() {
        if ch.is_whitespace() {
            let text = scanner.take_while(char::is_whitespace);
            scanner.emit(CodeTokenKind::Plain, text);
            continue;
        }
        if scanner.starts_with("/*") {
            let text = scanner.scan_block_comment(false);
            scanner.emit(CodeTokenKind::Comment, text);
            continue;
        }
        if ch == '"' || ch == '\'' {
            let text = scanner.scan_quoted(ch, false);
            scanner.emit(CodeTokenKind::String, text);
            continue;
        }
        if ch == '@' {
            let start = scanner.pos;
            scanner.bump();
            while let Some(next) = scanner.peek() {
                if is_ident_continue(next) || next == '-' {
                    scanner.bump();
                } else {
                    break;
                }
            }
            let text = &code[start..scanner.pos];
            scanner.emit(CodeTokenKind::Keyword, text);
            continue;
        }
        if ch == '#'
            && scanner
                .peek_nth(1)
                .is_some_and(|next| next.is_ascii_hexdigit())
        {
            let start = scanner.pos;
            scanner.bump();
            while let Some(next) = scanner.peek() {
                if next.is_ascii_hexdigit() {
                    scanner.bump();
                } else {
                    break;
                }
            }
            let text = &code[start..scanner.pos];
            scanner.emit(CodeTokenKind::Number, text);
            continue;
        }
        if is_number_start(&scanner) {
            let text = scanner
                .take_while(|next| next.is_ascii_alphanumeric() || matches!(next, '.' | '%' | '_'));
            scanner.emit(CodeTokenKind::Number, text);
            continue;
        }
        if ch == '{' || ch == '}' {
            if ch == '{' {
                brace_depth += 1;
            } else {
                brace_depth = brace_depth.saturating_sub(1);
            }
            scanner.bump();
            let text = &code[scanner.pos - 1..scanner.pos];
            scanner.emit(CodeTokenKind::Punctuation, text);
            continue;
        }
        if ch == '-' && scanner.peek_nth(1) == Some('-') {
            let start = scanner.pos;
            scanner.take_while(|next| next.is_ascii_alphanumeric() || matches!(next, '_' | '-'));
            let text = &code[start..scanner.pos];
            let kind = if scanner.lookahead_non_space() == Some(':') {
                CodeTokenKind::Property
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_ident_start(ch) {
            let text = scanner
                .take_while(|next| next.is_ascii_alphanumeric() || matches!(next, '_' | '-'));
            let previous = scanner.previous_non_space();
            let next = scanner.lookahead_non_space();
            let kind = if next == Some(':') && (brace_depth > 0 || previous == Some(';')) {
                CodeTokenKind::Property
            } else if next == Some('(') {
                CodeTokenKind::Function
            } else if brace_depth == 0 || matches!(previous, Some('.') | Some('#') | Some(':')) {
                CodeTokenKind::Type
            } else if matches!(text, "important" | "inherit" | "initial" | "unset" | "auto") {
                CodeTokenKind::Keyword
            } else {
                CodeTokenKind::Plain
            };
            scanner.emit(kind, text);
            continue;
        }
        if is_operator_char(ch) {
            let text = scanner.take_while(is_operator_char);
            scanner.emit(CodeTokenKind::Operator, text);
            continue;
        }
        if is_punctuation_char(ch) {
            scanner.bump();
            let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
            scanner.emit(CodeTokenKind::Punctuation, text);
            continue;
        }
        scanner.bump();
        let text = &code[scanner.pos - ch.len_utf8()..scanner.pos];
        scanner.emit(CodeTokenKind::Plain, text);
    }
    scanner.finish()
}

fn diff_line_kind(line: &str) -> CodeTokenKind {
    let content = line.trim_end_matches(['\n', '\r']);
    if content.starts_with("+++")
        || content.starts_with("---")
        || content.starts_with("diff ")
        || content.starts_with("index ")
        || content.starts_with("new file")
        || content.starts_with("deleted file")
        || content.starts_with("rename ")
        || content.starts_with("similarity index")
        || content.starts_with("\\ No newline")
    {
        CodeTokenKind::Meta
    } else if content.starts_with("@@") {
        CodeTokenKind::DiffHunk
    } else if content.starts_with('+') {
        CodeTokenKind::DiffAdd
    } else if content.starts_with('-') {
        CodeTokenKind::DiffDel
    } else {
        CodeTokenKind::Plain
    }
}

fn highlight_diff(code: &str) -> Vec<CodeToken<'_>> {
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < code.len() {
        let rest = &code[start..];
        let line_end = rest.find('\n').map(|index| index + 1).unwrap_or(rest.len());
        let line = &rest[..line_end];
        out.push(CodeToken {
            kind: diff_line_kind(line),
            text: line,
        });
        start += line_end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn concat_text<'a>(tokens: &[CodeToken<'a>]) -> String {
        tokens.iter().map(|token| token.text).collect()
    }

    #[test]
    fn tokens_always_reproduce_source_exactly() {
        let samples: &[(&str, &str)] = &[
            (
                "rust",
                "fn main() {\n    // hi\n    let s = r#\"a < b\"#;\n    let c = 'x';\n}",
            ),
            (
                "json",
                "{\n  \"name\": \"<script>\",\n  \"n\": 12.5,\n  \"ok\": true\n}",
            ),
            (
                "js",
                "const x = `a${b}`; // comment\nfunction f() { return 1; }",
            ),
            ("ts", "interface User { id: number; name: string }"),
            (
                "python",
                "@decorator\ndef run(x):\n    \"\"\"doc\"\"\"\n    return x # c",
            ),
            (
                "bash",
                "#!/bin/sh\nname=\"$USER\"\necho --flag \"hi\" | grep -v x",
            ),
            (
                "toml",
                "[package]\nname = \"trel\"\ncount = 12 # note\nwhen = 2026-12-29",
            ),
            (
                "html",
                "<!-- note --><div class=\"x\">text & <b>hi</b></div>",
            ),
            (
                "css",
                ".btn { color: #fff; padding: 10px 2rem; } @media (x) { }",
            ),
            (
                "diff",
                "--- a/file\n+++ b/file\n@@ -1 +1 @@\n-old\n+new\n context",
            ),
            ("unknown", "<script>alert(1)</script>\n中文 🚀"),
        ];
        for (language, source) in samples {
            let tokens = highlight_code(Some(language), source);
            assert_eq!(concat_text(&tokens), *source, "language {language}");
            for token in &tokens {
                assert!(!token.text.is_empty());
            }
        }
        assert_eq!(highlight_code(Some("rust"), ""), Vec::new());
    }

    #[test]
    fn language_aliases_and_plain_fallback() {
        assert_eq!(
            highlight_code(Some("rs"), "fn x() {}")
                .first()
                .map(|token| token.kind),
            Some(CodeTokenKind::Keyword)
        );
        assert_eq!(
            highlight_code(Some("jsx"), "const x = 1;"),
            highlight_code(Some("typescript"), "const x = 1;")
        );
        let fallback = highlight_code(Some("brainfuck"), "<<< >>>");
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].kind, CodeTokenKind::Plain);
        assert_eq!(fallback[0].text, "<<< >>>");
    }

    #[test]
    fn rendering_escapes_every_token() {
        let html = render_highlighted_html(
            Some("rust"),
            "let s = \"<script>alert(1)</script>\"; // <img src=x onerror=1>",
        );
        assert!(!html.contains("<script"));
        assert!(!html.contains("<img"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("&lt;img src=x onerror=1&gt;"));
        assert!(html.contains("trel-tok-keyword"));
        let plain = render_highlighted_html(Some("unknown"), "<b>&");
        assert_eq!(plain, "&lt;b&gt;&amp;");
    }
}
