//! Small, escaping-first Markdown renderer for RichText.

use crate::escape_html;
use crate::util::*;
use trel_core::*;
pub(crate) fn render_inline_markdown(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|c| *c == '`') {
                let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                out.push_str("<code>");
                out.push_str(&escape_html(&inner));
                out.push_str("</code>");
                i += end + 2;
                continue;
            }
        }
        if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            if let Some(end) = chars[i + 2..]
                .windows(2)
                .position(|w| w[0] == '*' && w[1] == '*')
            {
                let inner: String = chars[i + 2..i + 2 + end].iter().collect();
                out.push_str("<strong>");
                out.push_str(&escape_html(&inner));
                out.push_str("</strong>");
                i += end + 4;
                continue;
            }
        }
        if chars[i] == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|c| *c == ']') {
                let close = i + 1 + close;
                if close + 1 < chars.len() && chars[close + 1] == '(' {
                    if let Some(paren) = chars[close + 2..].iter().position(|c| *c == ')') {
                        let label: String = chars[i + 1..close].iter().collect();
                        let href: String = chars[close + 2..close + 2 + paren].iter().collect();
                        if let Some(safe) = safe_link_href(&href) {
                            out.push_str(&format!(
                                r#"<a href="{}" rel="noopener noreferrer">{}</a>"#,
                                escape_html(safe),
                                escape_html(&label)
                            ));
                            i = close + 2 + paren + 1;
                            continue;
                        }
                    }
                }
            }
        }
        out.push_str(&escape_html(&chars[i].to_string()));
        i += 1;
    }
    out
}

pub(crate) fn render_markdown_block(node: &Node) -> String {
    let source = node.value.clone().unwrap_or_else(|| node.label.clone());
    let mut html = String::new();
    let mut in_list = false;
    for raw_line in source.lines() {
        let line = raw_line.trim_end();
        let trimmed = line.trim_start();
        if let Some(item) = trimmed.strip_prefix("- ") {
            if !in_list {
                html.push_str("<ul>");
                in_list = true;
            }
            html.push_str("<li>");
            html.push_str(&render_inline_markdown(item));
            html.push_str("</li>");
            continue;
        }
        if in_list {
            html.push_str("</ul>");
            in_list = false;
        }
        if trimmed.is_empty() {
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("### ") {
            html.push_str("<h4>");
            html.push_str(&render_inline_markdown(heading));
            html.push_str("</h4>");
        } else if let Some(heading) = trimmed.strip_prefix("## ") {
            html.push_str("<h3>");
            html.push_str(&render_inline_markdown(heading));
            html.push_str("</h3>");
        } else if let Some(heading) = trimmed.strip_prefix("# ") {
            html.push_str("<h2>");
            html.push_str(&render_inline_markdown(heading));
            html.push_str("</h2>");
        } else if let Some(code) = trimmed.strip_prefix("> ") {
            html.push_str("<blockquote>");
            html.push_str(&render_inline_markdown(code));
            html.push_str("</blockquote>");
        } else {
            html.push_str("<p>");
            html.push_str(&render_inline_markdown(trimmed));
            html.push_str("</p>");
        }
    }
    if in_list {
        html.push_str("</ul>");
    }
    html
}
