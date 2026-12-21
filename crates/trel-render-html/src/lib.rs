//! `trel-render-html`: a self-contained HTML/CSS preview renderer for the semantic tree,
//! styled with the built-in Geist Light design tokens from `trel-theme`.
//!
//! This is the visual preview layer of the MVP: the same semantic tree that agents observe
//! and tests assert on is rendered into a static, interactive (hover/focus/active) page.
//! It is not the GPU renderer — there is no font shaping or layout solver here — but every
//! control, state and disabled/selected/checked flag comes straight from the semantic nodes.

use std::fmt::Write as _;
use trel_core::{Action, Date, Node, Role, SemanticTree};

const CHECK_SVG: &str = r#"<svg width="11" height="9" viewBox="0 0 11 9" fill="none" aria-hidden="true"><path d="M1.5 4.5 4.2 7.2 9.5 1.8" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const CHEVRON_SVG: &str = r#"<svg width="10" height="6" viewBox="0 0 10 6" fill="none" aria-hidden="true"><path d="M1 1l4 4 4-4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

/// Page-level copy for the preview shell. Defaults are generic; callers may override.
#[derive(Clone, Debug)]
pub struct RenderOptions {
    pub status: String,
    pub subtitle: String,
    pub footer_left: String,
    pub footer_right: String,
    /// When true, embeds a small client script that sends clicks/typing to the preview
    /// server (`trel preview --serve`) and morphs the page from the returned HTML.
    pub interactive: bool,
    /// Optional per-process token embedded as `<meta name="trel-preview-token">`; the
    /// interactive script sends it as `X-Trel-Preview-Token` on `POST /action`.
    pub preview_token: Option<String>,
    /// Theme name: `Some("dark")` switches to the dark token set; `None`/`"light"` is default.
    pub theme: Option<String>,
    /// Text direction: `Some("rtl")` sets `dir="rtl"` on the document root.
    pub direction: Option<String>,
    /// Document language (`<html lang="...">`); defaults to `en`.
    pub lang: Option<String>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            status: "Live preview".into(),
            subtitle: "Every control on this page is rendered from the same semantic tree that agents observe and tests assert on. Hover, focus and click through the states below.".into(),
            footer_left: "Trel · semantic tree → HTML preview".into(),
            footer_right: "Geist Light · 1px grid · deterministic snapshot".into(),
            interactive: false,
            preview_token: None,
            theme: None,
            direction: None,
            lang: None,
        }
    }
}

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn desc_tokens(node: &Node) -> Vec<&str> {
    node.description
        .as_deref()
        .unwrap_or("")
        .split_whitespace()
        .collect()
}

fn token_raw<'a>(tokens: &[&'a str], key: &str) -> Option<&'a str> {
    tokens.iter().find_map(|token| {
        let (name, value) = token.split_once('=')?;
        if name == key {
            Some(value)
        } else {
            None
        }
    })
}

fn token_num(tokens: &[&str], key: &str) -> Option<u32> {
    token_raw(tokens, key).and_then(|value| value.parse::<u32>().ok())
}

fn token_f64(tokens: &[&str], key: &str) -> Option<f64> {
    token_raw(tokens, key)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
}

fn fmt_num(value: f64) -> String {
    if (value.fract()).abs() < f64::EPSILON {
        format!("{}", value as i64)
    } else {
        let mut text = format!("{value:.4}");
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    }
}

fn field_error_html(node: &Node) -> String {
    node.state
        .invalid
        .as_ref()
        .map(|message| {
            format!(
                r#"<div class="field-error" role="alert"><span class="err-mark" aria-hidden="true"></span><span>{}</span></div>"#,
                escape_html(message)
            )
        })
        .unwrap_or_default()
}

#[derive(Default)]
struct TextFieldOptions {
    hint: String,
    password: bool,
    clear: bool,
    mono: bool,
    counter: bool,
    max_length: Option<u32>,
    prefix: Option<String>,
    suffix: Option<String>,
}

fn parse_text_field_options(description: Option<&str>) -> TextFieldOptions {
    let mut options = TextFieldOptions::default();
    let mut hint_words: Vec<&str> = Vec::new();
    for token in description.unwrap_or("").split_whitespace() {
        match token {
            "password" => options.password = true,
            "clear" => options.clear = true,
            "mono" => options.mono = true,
            "counter" => options.counter = true,
            _ => {
                if let Some(value) = token.strip_prefix("prefix=") {
                    if !value.is_empty() {
                        options.prefix = Some(value.to_string());
                    }
                } else if let Some(value) = token.strip_prefix("suffix=") {
                    if !value.is_empty() {
                        options.suffix = Some(value.to_string());
                    }
                } else if let Some(value) = token.strip_prefix("maxlength=") {
                    options.max_length = value.parse::<u32>().ok();
                } else {
                    hint_words.push(token);
                }
            }
        }
    }
    options.hint = hint_words.join(" ");
    options
}

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn calendar_days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Monday-first weekday index (0 = Monday) using Sakamoto's algorithm.
fn calendar_weekday_monday(year: i32, month: u32, day: u32) -> u32 {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = year;
    let m = month.clamp(1, 12) as usize;
    if m < 3 {
        y -= 1;
    }
    let sunday_based = (y + y / 4 - y / 100 + y / 400 + OFFSETS[m - 1] + day as i32).rem_euclid(7);
    ((sunday_based + 6) % 7) as u32
}

fn parse_year_month(raw: &str) -> Option<(i32, u32)> {
    let (year_part, month_part) = raw.split_once('-')?;
    let year = year_part.parse::<i32>().ok()?;
    let month = month_part.parse::<u32>().ok()?;
    if (1..=9999).contains(&year) && (1..=12).contains(&month) {
        Some((year, month))
    } else {
        None
    }
}

fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    let next_year = total.div_euclid(12).clamp(1, 9999);
    let next_month = (total.rem_euclid(12) + 1) as u32;
    (next_year, next_month)
}

fn alignment_pair(token: &str) -> Option<(&'static str, &'static str)> {
    match token {
        "top-left" => Some(("start", "start")),
        "top-right" => Some(("start", "end")),
        "bottom-left" => Some(("end", "start")),
        "bottom-right" => Some(("end", "end")),
        "center" => Some(("center", "center")),
        "top" => Some(("start", "center")),
        "bottom" => Some(("end", "center")),
        "left" => Some(("center", "start")),
        "right" => Some(("center", "end")),
        "stretch" => Some(("stretch", "stretch")),
        _ => None,
    }
}

fn aria_label_attr(node: &Node) -> String {
    if node.label.trim().is_empty() {
        String::new()
    } else {
        format!(r#" aria-label="{}""#, escape_html(&node.label))
    }
}

/// Only allow image sources that cannot execute script. Relative paths are allowed for
/// local preview assets; `javascript:`, `data:text/html`, protocol-relative URLs and other
/// schemes are rejected and render the fallback placeholder instead.
fn safe_image_src(raw: &str) -> Option<&str> {
    let src = raw.trim();
    if src.is_empty() || src.starts_with("//") {
        return None;
    }
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(src);
    }
    if let Some(rest) = lower.strip_prefix("data:image/") {
        const ALLOWED: [&str; 7] = ["png", "jpeg", "jpg", "gif", "webp", "avif", "svg+xml"];
        return if ALLOWED.iter().any(|kind| rest.starts_with(kind)) {
            Some(src)
        } else {
            None
        };
    }
    if lower.contains(':') {
        return None;
    }
    Some(src)
}

/// URL allowlist for iframes: only explicit http(s) URLs are accepted.
fn safe_frame_src(raw: &str) -> Option<&str> {
    let src = raw.trim();
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(src)
    } else {
        None
    }
}

/// URL allowlist for video/audio media: http(s), relative paths and safe data:video.
fn safe_media_src(raw: &str) -> Option<&str> {
    let src = raw.trim();
    if src.is_empty() || src.starts_with("//") {
        return None;
    }
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:video/")
        || lower.starts_with("data:audio/")
    {
        return Some(src);
    }
    if lower.contains(':') {
        return None;
    }
    Some(src)
}

fn safe_link_href(raw: &str) -> Option<&str> {
    let href = raw.trim();
    if href.is_empty() {
        return None;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with('#')
    {
        return Some(href);
    }
    if lower.contains(':') || href.starts_with("//") {
        return None;
    }
    Some(href)
}

fn parse_csv_numbers(value: Option<&str>) -> Vec<f64> {
    value
        .unwrap_or("")
        .split(',')
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .collect()
}

fn render_inline_markdown(text: &str) -> String {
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

fn render_markdown_block(node: &Node) -> String {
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

fn dom_id(node: &Node) -> String {
    let mut out = String::from("n-");
    for ch in node.id.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    out
}

fn is_primary(node: &Node) -> bool {
    let label = node.label.to_ascii_lowercase();
    node.id.ends_with("/primary")
        || node.id.ends_with("/new")
        || label.starts_with("save")
        || label.starts_with("create")
        || label.starts_with("new ")
}

fn looks_like_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

fn column_kind(cell: &Node) -> &'static str {
    match cell.role {
        Role::Checkbox => "col-check",
        Role::Combobox => "col-badge",
        Role::Button => "col-action",
        Role::Cell => {
            let label = cell.label.to_ascii_lowercase();
            let date_value = cell.value.as_deref().map(looks_like_date).unwrap_or(false);
            if label.contains("due") || label.contains("date") || date_value {
                "col-mono"
            } else {
                "col-text"
            }
        }
        _ => "",
    }
}

fn badge_tone(value: &str) -> &'static str {
    match value.to_ascii_lowercase().as_str() {
        "high" => "ink",
        "normal" | "medium" => "slate",
        "low" => "low",
        _ => "slate",
    }
}

fn render_button(node: &Node, small: bool) -> String {
    let small = small || node.description.as_deref() == Some("small");
    let primary = is_primary(node);
    let mut classes = String::from("btn");
    classes.push_str(if primary {
        " btn--primary"
    } else {
        " btn--secondary"
    });
    if small {
        classes.push_str(" btn--sm");
    }
    let busy = node.state.busy;
    if busy {
        classes.push_str(" is-loading");
    }
    let disabled = if node.state.enabled { "" } else { " disabled" };
    let aria_busy = if busy { r#" aria-busy="true""# } else { "" };
    let spinner = if busy {
        r#"<span class="btn-spinner" aria-hidden="true"></span>"#
    } else {
        ""
    };
    format!(
        r#"<button class="{classes}" type="button" data-node="{}"{disabled}{aria_busy}>{spinner}{}</button>"#,
        escape_html(&node.id),
        escape_html(&node.label)
    )
}

/// Line icons drawn on a 24px grid with `currentColor`, matching the Geist stroke weight.
fn icon_svg(name: &str, size: u32) -> String {
    let body = match name {
        "plus" => r#"<path d="M12 5v14M5 12h14"/>"#,
        "x" => r#"<path d="M6 6l12 12M18 6 6 18"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="7"/><path d="M16.5 16.5 21 21"/>"#,
        "more" => {
            r#"<circle cx="5" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.4" fill="currentColor" stroke="none"/>"#
        }
        "check" => r#"<path d="M5 12.5l4.5 4.5L19 7"/>"#,
        "chevron-down" => r#"<path d="M6 9l6 6 6-6"/>"#,
        "chevron-right" => r#"<path d="M9 6l6 6-6 6"/>"#,
        "pencil" => {
            r#"<path d="M4 20l4.2-.9L19 8.3 15.7 5 5 15.8 4 20z"/><path d="M13.5 7.2l3.3 3.3"/>"#
        }
        "trash" => r#"<path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"/>"#,
        "filter" => r#"<path d="M4 5h16l-6 7v6l-4 2v-8L4 5z"/>"#,
        "sliders" => {
            r#"<path d="M4 7h8M16 7h4M4 17h4M12 17h8"/><circle cx="14" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>"#
        }
        "download" => r#"<path d="M12 4v10M7 10l5 5 5-5M5 20h14"/>"#,
        "upload" => r#"<path d="M12 20V10M7 14l5-5 5 5M5 4h14"/>"#,
        "refresh" => r#"<path d="M20 12a8 8 0 1 1-2.3-5.6M20 4v5h-5"/>"#,
        "external" => {
            r#"<path d="M14 4h6v6M20 4l-9 9M10 6H5a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-5"/>"#
        }
        "menu" => r#"<path d="M4 7h16M4 12h16M4 17h16"/>"#,
        "inbox" => {
            r#"<path d="M4 13l2.2-7h11.6L20 13v6H4v-6z"/><path d="M4 13h4.6l1.2 2.2h4.4L15.4 13H20"/>"#
        }
        "home" => r#"<path d="M4 11l8-7 8 7"/><path d="M6 10v10h12V10"/>"#,
        "user" => {
            r#"<circle cx="12" cy="8" r="3.5"/><path d="M5 20c1-4 4-5.5 7-5.5S18 16 19 20"/>"#
        }
        "calendar" => {
            r#"<rect x="4" y="6" width="16" height="14" rx="2"/><path d="M8 3v4M16 3v4M4 11h16"/>"#
        }
        "clock" => r#"<circle cx="12" cy="12" r="8"/><path d="M12 7v5l3 2"/>"#,
        "star" => {
            r#"<path d="M12 3.5l2.7 5.4 6 .9-4.3 4.2 1 6-5.4-2.8-5.4 2.8 1-6L3.3 9.8l6-.9L12 3.5z"/>"#
        }
        "info" => r#"<circle cx="12" cy="12" r="8"/><path d="M12 11v5M12 8h.01"/>"#,
        "warning" => r#"<path d="M12 4l8 14H4L12 4z"/><path d="M12 10v4M12 16h.01"/>"#,
        "lock" => {
            r#"<rect x="5" y="10" width="14" height="10" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>"#
        }
        "chevron-left" => r#"<path d="M15 6l-6 6 6 6"/>"#,
        "chevron-up" => r#"<path d="M6 15l6-6 6 6"/>"#,
        "arrow-right" => r#"<path d="M5 12h14M13 6l6 6-6 6"/>"#,
        "location" => {
            r#"<path d="M12 21s7-6.2 7-11a7 7 0 1 0-14 0c0 4.8 7 11 7 11z"/><circle cx="12" cy="10" r="2.5"/>"#
        }
        _ => r#"<path d="M5 12h14M12 5v14"/>"#,
    };
    format!(
        r#"<svg width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{body}</svg>"#
    )
}

fn tooltip_placement(node: &Node) -> &'static str {
    let tokens = desc_tokens(node);
    if tokens.contains(&"bottom") {
        "bottom"
    } else if tokens.contains(&"left") {
        "left"
    } else if tokens.contains(&"right") {
        "right"
    } else {
        "top"
    }
}

fn render_tooltip_bubble(node: &Node, static_specimen: bool) -> String {
    let placement = tooltip_placement(node);
    let anchor = if static_specimen {
        " tip-bubble--static"
    } else {
        ""
    };
    let rich = node
        .value
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| {
            format!(
                r#"<span class="tip-bubble-body">{}</span>"#,
                escape_html(text)
            )
        })
        .unwrap_or_default();
    let rich_class = if rich.is_empty() {
        ""
    } else {
        " tip-bubble--rich"
    };
    format!(
        r#"<span class="tip-bubble tip-bubble--{placement}{anchor}{rich_class}" role="tooltip" id="{}" data-node="{}"><span class="tip-bubble-title">{}</span>{rich}</span>"#,
        dom_id(node),
        escape_html(&node.id),
        escape_html(&node.label)
    )
}

fn render_tooltip(node: &Node) -> String {
    format!(
        r#"<div class="tip-specimen">{}</div>"#,
        render_tooltip_bubble(node, true)
    )
}

/// Square icon-only button. `label` is the accessible name (and native tooltip), `value` is the
/// icon name, `description` accepts space-separated tokens: `primary`, `ghost`, `sm`, `lg`.
/// A `tooltip` child switches from the native tooltip to a styled hover/focus bubble.
fn render_icon_button(node: &Node) -> String {
    let tokens: Vec<&str> = node
        .description
        .as_deref()
        .unwrap_or("")
        .split_whitespace()
        .collect();
    let mut classes = String::from("icon-btn");
    if tokens.contains(&"primary") {
        classes.push_str(" icon-btn--primary");
    } else if tokens.contains(&"ghost") {
        classes.push_str(" icon-btn--ghost");
    }
    if tokens.contains(&"sm") {
        classes.push_str(" icon-btn--sm");
    } else if tokens.contains(&"lg") {
        classes.push_str(" icon-btn--lg");
    }
    let size = if tokens.contains(&"sm") {
        15
    } else if tokens.contains(&"lg") {
        18
    } else {
        16
    };
    let icon_name = node.value.clone().unwrap_or_else(|| "plus".into());
    let busy = node.state.busy;
    if busy {
        classes.push_str(" is-loading");
    }
    let glyph = if busy {
        r#"<span class="btn-spinner icon-btn-spinner" aria-hidden="true"></span>"#.to_string()
    } else {
        icon_svg(&icon_name, size)
    };
    let disabled = if node.state.enabled { "" } else { " disabled" };
    let aria_busy = if busy { r#" aria-busy="true""# } else { "" };
    let tooltip = node.children.iter().find(|c| c.role == Role::Tooltip);
    let described = tooltip
        .map(|tip| format!(r#" aria-describedby="{}""#, dom_id(tip)))
        .unwrap_or_default();
    let title = if tooltip.is_some() {
        String::new()
    } else {
        format!(r#" title="{}""#, escape_html(&node.label))
    };
    let button = format!(
        r#"<button class="{classes}" type="button" aria-label="{}" data-node="{}"{title}{described}{disabled}{aria_busy}>{glyph}</button>"#,
        escape_html(&node.label),
        escape_html(&node.id)
    );
    match tooltip {
        Some(tip) => format!(
            r#"<span class="tip-anchor">{button}{}</span>"#,
            render_tooltip_bubble(tip, false)
        ),
        None => button,
    }
}

/// Custom scrollbar track + thumb. `value` is the thumb position ratio in `0..1`
/// (`description = "horizontal"` switches orientation).
fn render_scrollbar(node: &Node) -> String {
    let horizontal = node.description.as_deref() == Some("horizontal");
    let ratio = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let thumb = 36.0f32;
    let offset = ratio * (100.0 - thumb);
    let orientation = if horizontal { "horizontal" } else { "vertical" };
    let track_class = if horizontal {
        "scrollbar scrollbar--h"
    } else {
        "scrollbar scrollbar--v"
    };
    let thumb_class = if horizontal {
        "scrollbar-thumb scrollbar-thumb--h"
    } else {
        "scrollbar-thumb scrollbar-thumb--v"
    };
    let position = if horizontal {
        format!("left:{offset:.0}%;")
    } else {
        format!("top:{offset:.0}%;")
    };
    let track = format!(
        r#"<div class="{track_class}" role="scrollbar" aria-label="{label}" aria-orientation="{orientation}" aria-valuenow="{pct:.0}" aria-valuemin="0" aria-valuemax="100" data-node="{id}"><div class="{thumb_class}" style="{position}"></div></div>"#,
        label = escape_html(&node.label),
        pct = ratio * 100.0,
        id = escape_html(&node.id)
    );
    if node.children.is_empty() {
        track
    } else {
        let body: String = node.children.iter().map(render_component).collect();
        format!(
            r#"<div class="trel-scrollbar-real"><div class="trel-scrollbar-view" tabindex="0">{body}</div>{track}</div>"#
        )
    }
}

/// Standalone empty state: title (`label`), supporting copy (`description`) and optional
/// action children (for example a primary button).
fn render_empty(node: &Node) -> String {
    let desc = node
        .description
        .clone()
        .map(|d| format!(r#"<p class="empty-desc">{}</p>"#, escape_html(&d)))
        .unwrap_or_default();
    let actions: String = node.children.iter().map(render_component).collect();
    let actions_html = if actions.is_empty() {
        String::new()
    } else {
        format!(r#"<div class="empty-actions">{actions}</div>"#)
    };
    format!(
        r#"<div class="empty-state" role="status" data-node="{id}"><span class="empty-art" aria-hidden="true">{art}</span><div class="empty-title">{label}</div>{desc}{actions_html}</div>"#,
        art = icon_svg("inbox", 20),
        id = escape_html(&node.id),
        label = escape_html(&node.label)
    )
}

/// Side sheet overlay. `description = "left"` anchors it to the left; default is right.
fn render_drawer(node: &Node) -> String {
    let left = node.description.as_deref() == Some("left");
    let wrap_class = if left {
        "drawer-wrap drawer-wrap--left"
    } else {
        "drawer-wrap"
    };
    let body: String = node.children.iter().map(render_component).collect();
    let eyebrow = node
        .id
        .strip_prefix("drawer.")
        .unwrap_or("drawer")
        .to_ascii_uppercase();
    format!(
        r#"<div class="drawer-scrim" aria-hidden="true"></div><div class="{wrap_class}"><aside class="drawer" role="dialog" aria-modal="true" aria-label="{label}" data-node="{id}"><header class="drawer-head"><div class="drawer-eyebrow"><span class="square-mark" aria-hidden="true"></span>{eyebrow}</div><h2 class="drawer-title">{label}</h2></header><div class="drawer-body">{body}</div></aside></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id)
    )
}

fn render_select_inline(node: &Node) -> String {
    let (prefix, rest) = match node.label.split_once(':') {
        Some((p, r)) => (p.trim().to_string(), r.trim().to_string()),
        None => (String::new(), node.label.clone()),
    };
    let display_label = if prefix.eq_ignore_ascii_case("filter") {
        rest.clone()
    } else if !prefix.is_empty() {
        format!("{prefix} · {rest}")
    } else {
        node.label.clone()
    };
    let value = node.value.clone().unwrap_or_default();
    let disabled = if node.state.enabled { "" } else { " disabled" };
    let title = node
        .description
        .clone()
        .map(|d| {
            format!(
                r#" title="{}" data-options="{}""#,
                escape_html(&d),
                escape_html(&d)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<button class="select-inline" type="button" aria-label="{}" data-node="{}"{disabled}{title}><span class="select-inline__label">{}</span><span class="select-inline__value">{}</span>{CHEVRON_SVG}</button>"#,
        escape_html(&node.label),
        escape_html(&node.id),
        escape_html(&display_label),
        escape_html(&value)
    )
}

fn render_toolbar(node: &Node) -> String {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for child in &node.children {
        match child.role {
            Role::Button => left.push(render_button(child, false)),
            Role::Combobox => right.push(render_select_inline(child)),
            _ => left.push(render_generic(child)),
        }
    }
    format!(
        r#"<div class="toolbar" role="toolbar" aria-label="{label}"><div class="toolbar-group">{left}</div><div class="toolbar-group toolbar-group--end">{right}</div></div>"#,
        label = escape_html(&node.label),
        left = left.join(""),
        right = right.join("")
    )
}

fn render_cell(node: &Node) -> String {
    match node.role {
        Role::Checkbox => {
            let checked = node.state.checked.unwrap_or(false);
            let disabled = if node.state.enabled { "" } else { " disabled" };
            let check = if checked { CHECK_SVG } else { "" };
            let mut classes = String::from("checkbox");
            if checked {
                classes.push_str(" is-checked");
            }
            format!(
                r#"<td class="col-check"><button class="{classes}" type="button" role="checkbox" aria-checked="{checked}" aria-label="{}" data-node="{}"{disabled}>{check}</button></td>"#,
                escape_html(&node.label),
                escape_html(&node.id)
            )
        }
        Role::Combobox => {
            let value = node.value.clone().unwrap_or_default();
            let tone = badge_tone(&value);
            let title = node
                .description
                .clone()
                .map(|d| {
                    format!(
                        r#" title="{}" data-options="{}""#,
                        escape_html(&d),
                        escape_html(&d)
                    )
                })
                .unwrap_or_default();
            format!(
                r#"<td class="col-badge"><span class="badge" data-node="{}"{title}><span class="dot dot--{tone}" aria-hidden="true"></span>{}</span></td>"#,
                escape_html(&node.id),
                escape_html(&value)
            )
        }
        Role::Button => format!(
            r#"<td class="col-action">{}</td>"#,
            render_button(node, true)
        ),
        Role::Cell => {
            let kind = column_kind(node);
            let editable = node
                .actions
                .iter()
                .any(|a| matches!(a, Action::SetText | Action::SetValue));
            let value = node.value.clone().unwrap_or_default();
            let edit_attr = if editable {
                r#" data-editable="true""#
            } else {
                ""
            };
            if kind == "col-mono" {
                let (display, extra_class) = if value.trim().is_empty() {
                    ("—".to_string(), " is-empty")
                } else {
                    (value.clone(), "")
                };
                format!(
                    r#"<td class="col-mono"><span class="cell-mono{extra_class}" data-node="{id}" data-value="{raw}"{edit_attr}>{display}</span></td>"#,
                    id = escape_html(&node.id),
                    raw = escape_html(&value),
                    display = escape_html(&display)
                )
            } else {
                format!(
                    r#"<td class="col-text"><span class="cell-title" data-node="{id}" data-value="{raw}"{edit_attr}>{value}</span></td>"#,
                    id = escape_html(&node.id),
                    raw = escape_html(&value),
                    value = escape_html(&value)
                )
            }
        }
        _ => format!(r#"<td>{}</td>"#, render_generic(node)),
    }
}

fn sort_svg(direction: Option<&str>) -> String {
    let up = if direction == Some("asc") {
        r#" class="is-active""#
    } else {
        ""
    };
    let down = if direction == Some("desc") {
        r#" class="is-active""#
    } else {
        ""
    };
    format!(
        r#"<svg class="sort" width="9" height="12" viewBox="0 0 9 12" aria-hidden="true"><path{up} d="M4.5 1.5 8 5.5H1z"/><path{down} d="M4.5 10.5 1 6.5h7z"/></svg>"#
    )
}

fn render_table(node: &Node) -> String {
    let headers: Vec<&Node> = node
        .children
        .iter()
        .filter(|c| c.role == Role::ColumnHeader)
        .collect();
    let mut rows: Vec<&Node> = node
        .children
        .iter()
        .filter(|c| c.role == Role::Row)
        .collect();
    let empty = node.children.iter().find(|c| c.role == Role::Status);
    let column_count = headers
        .len()
        .max(rows.iter().map(|r| r.children.len()).max().unwrap_or(0))
        .max(1);

    let mut kinds: Vec<&'static str> = vec![""; column_count];
    if let Some(first) = rows.first() {
        for (i, cell) in first.children.iter().enumerate() {
            if i < kinds.len() {
                kinds[i] = column_kind(cell);
            }
        }
    }

    let table_tokens = desc_tokens(node);
    if let Some(page_size) = token_num(&table_tokens, "page-size") {
        let page_size = page_size.clamp(1, 500) as usize;
        let page = token_num(&table_tokens, "page").unwrap_or(1).max(1) as usize;
        rows = rows
            .into_iter()
            .skip((page - 1).saturating_mul(page_size))
            .take(page_size)
            .collect();
    }
    let mut table_classes = String::from("table");
    for token in ["sticky", "virtual", "dense", "striped"] {
        if table_tokens.contains(&token) {
            table_classes.push_str(" table--");
            table_classes.push_str(token);
        }
    }

    let mut hidden = vec![false; column_count];
    let mut widths: Vec<Option<u32>> = vec![None; column_count];
    let mut pins: Vec<Option<&'static str>> = vec![None; column_count];
    for (i, header) in headers.iter().enumerate() {
        if i >= column_count {
            break;
        }
        let tokens = desc_tokens(header);
        hidden[i] = tokens.contains(&"hidden");
        widths[i] = token_num(&tokens, "w");
        pins[i] = match token_raw(&tokens, "pin") {
            Some("left") => Some("left"),
            Some("right") => Some("right"),
            _ => None,
        };
    }
    let visible: Vec<usize> = (0..column_count).filter(|i| !hidden[*i]).collect();
    let visible_count = visible.len().max(1);
    let has_column_meta = hidden.iter().any(|h| *h)
        || widths.iter().any(|w| w.is_some())
        || pins.iter().any(|p| p.is_some());

    let mut out = String::new();
    let _ = write!(out, r#"<table class="{table_classes}" role="grid">"#);
    if has_column_meta {
        out.push_str("<colgroup>");
        for &i in &visible {
            match widths[i] {
                Some(width) => {
                    let _ = write!(out, r#"<col style="width:{}px">"#, width.clamp(32, 960));
                }
                None => out.push_str("<col>"),
            }
        }
        out.push_str("</colgroup>");
    }
    out.push_str("<thead><tr>");
    for &i in &visible {
        let kind = kinds.get(i).copied().unwrap_or("");
        let pin_class = match pins[i] {
            Some("left") => " pin-left",
            Some("right") => " pin-right",
            _ => "",
        };
        match headers.get(i) {
            Some(header) => {
                let sortable = header.actions.contains(&Action::Click);
                let mut th_class = format!("{kind}{pin_class}");
                if sortable {
                    if !th_class.is_empty() {
                        th_class.push(' ');
                    }
                    th_class.push_str("is-sortable");
                }
                let content = if sortable {
                    let disabled = if header.state.enabled {
                        ""
                    } else {
                        " disabled"
                    };
                    format!(
                        r#"<button class="th-btn" type="button" data-node="{}"{disabled}><span>{}</span>{}</button>"#,
                        escape_html(&header.id),
                        escape_html(&header.label),
                        sort_svg(header.value.as_deref())
                    )
                } else {
                    format!("<span>{}</span>", escape_html(&header.label))
                };
                let style_attr = pins[i]
                    .map(|_| r#" style="pointer-events:auto""#)
                    .unwrap_or("");
                let _ = write!(
                    out,
                    r#"<th scope="col" class="{th_class}"{style_attr}>{content}</th>"#
                );
            }
            None => {
                let _ = write!(
                    out,
                    r#"<th scope="col" class="{kind}{pin_class}" aria-hidden="true"></th>"#
                );
            }
        }
    }
    out.push_str("</tr></thead><tbody>");
    if rows.is_empty() {
        let label = empty
            .map(|e| e.label.clone())
            .unwrap_or_else(|| "No rows.".to_string());
        let _ = write!(
            out,
            r#"<tr class="empty-row"><td colspan="{visible_count}"><div class="empty"><span class="empty-mark" aria-hidden="true"></span>{}</div></td></tr>"#,
            escape_html(&label)
        );
    } else {
        for (index, row) in rows.iter().enumerate() {
            let mut classes = String::from("row");
            if row.state.selected {
                classes.push_str(" is-selected");
            }
            if !row.state.enabled {
                classes.push_str(" is-locked");
            }
            let row_tokens = desc_tokens(row);
            let depth = token_num(&row_tokens, "depth").unwrap_or(0);
            if depth > 0 {
                classes.push_str(" row--tree");
            }
            let style = if depth > 0 {
                format!("--i:{index};--depth:{depth}")
            } else {
                format!("--i:{index}")
            };
            let _ = write!(
                out,
                r#"<tr class="{classes}" style="{style}" data-node="{}">"#,
                escape_html(&row.id)
            );
            for &col in &visible {
                if let Some(cell) = row.children.get(col) {
                    out.push_str(&render_cell(cell));
                }
            }
            out.push_str("</tr>");
            if row.state.expanded == Some(true) {
                let mut detail = String::new();
                for cell in &row.children {
                    let _ = write!(
                        detail,
                        r#"<div class="row-detail-cell"><span class="row-detail-label">{}</span><span>{}</span></div>"#,
                        escape_html(&cell.label),
                        escape_html(cell.value.as_deref().unwrap_or(""))
                    );
                }
                let _ = write!(
                    out,
                    r#"<tr class="row-expand"><td colspan="{visible_count}"><div class="row-detail">{detail}</div></td></tr>"#
                );
            }
        }
    }
    out.push_str("</tbody></table>");
    out
}

fn render_text_field(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = node.value.clone().unwrap_or_default();
    let invalid = node.state.invalid.clone();
    let options = parse_text_field_options(node.description.as_deref());
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let hint = if options.hint.is_empty() {
        String::new()
    } else {
        format!(
            r#"<span class="field-hint">{}</span>"#,
            escape_html(&options.hint)
        )
    };
    let placeholder = if options.hint.is_empty() {
        String::new()
    } else {
        format!(r#" placeholder="{}""#, escape_html(&options.hint))
    };
    let invalid_class = if invalid.is_some() { " is-invalid" } else { "" };
    let aria_invalid = if invalid.is_some() {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let input_type = if options.password { "password" } else { "text" };
    let maxlength_attr = options
        .max_length
        .map(|max| format!(r#" maxlength="{max}""#))
        .unwrap_or_default();
    let counter = if options.counter {
        let max_attr = options
            .max_length
            .map(|max| format!(r#" data-max="{max}""#))
            .unwrap_or_default();
        let total = options
            .max_length
            .map(|max| format!("/{max}"))
            .unwrap_or_default();
        format!(
            r#"<span class="trel-input-count" data-counter-for="{id}"{max_attr}>{}{total}</span>"#,
            value.chars().count()
        )
    } else {
        String::new()
    };
    let prefix = options
        .prefix
        .as_ref()
        .map(|value| format!(r#"<span class="trel-affix">{}</span>"#, escape_html(value)))
        .unwrap_or_default();
    let suffix = options
        .suffix
        .as_ref()
        .map(|value| format!(r#"<span class="trel-affix">{}</span>"#, escape_html(value)))
        .unwrap_or_default();
    let clear = if options.clear {
        format!(
            r#"<button class="trel-input-clear" type="button" data-node="{node_id}" data-trel-action="set-text" data-trel-arg="" aria-label="Clear {label}">{icon}</button>"#,
            icon = icon_svg("x", 13),
            node_id = escape_html(&node.id)
        )
    } else {
        String::new()
    };
    let mut wrap_class = String::from("trel-input-wrap");
    if options.mono {
        wrap_class.push_str(" trel-input-wrap--mono");
    }
    if options.clear {
        wrap_class.push_str(" trel-input-wrap--clear");
    }
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label>{hint}{counter}</div><div class="{wrap_class}">{prefix}<input class="input{invalid_class}" id="{id}" type="{input_type}" value="{value}"{placeholder}{maxlength_attr}{required}{aria_invalid} autocomplete="off" spellcheck="false" data-node="{node_id}">{suffix}{clear}</div>{error}</div>"#,
        value = escape_html(&value),
        node_id = escape_html(&node.id)
    )
}

fn render_dialog_select(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = node.value.clone().unwrap_or_default();
    let invalid = node.state.invalid.clone();
    let hint = node
        .description
        .clone()
        .map(|d| format!(r#"<span class="field-hint">{}</span>"#, escape_html(&d)))
        .unwrap_or_default();
    let options_attr = node
        .description
        .clone()
        .map(|d| {
            format!(
                r#" title="{}" data-options="{}""#,
                escape_html(&d),
                escape_html(&d)
            )
        })
        .unwrap_or_default();
    let invalid_class = if invalid.is_some() { " is-invalid" } else { "" };
    let aria_invalid = if invalid.is_some() {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let error = invalid
        .map(|message| {
            format!(
                r#"<div class="field-error" role="alert"><span class="err-mark" aria-hidden="true"></span><span>{}</span></div>"#,
                escape_html(&message)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="field"><div class="field-row"><span class="field-label" id="{id}-label">{label}</span>{hint}</div><button class="select{invalid_class}" type="button" aria-labelledby="{id}-label"{aria_invalid} data-node="{node_id}"{options_attr}><span class="select-value">{value}</span>{CHEVRON_SVG}</button>{error}</div>"#,
        value = escape_html(&value),
        node_id = escape_html(&node.id)
    )
}

fn render_dialog_checkbox(node: &Node) -> String {
    let id = dom_id(node);
    let checked = node.state.checked.unwrap_or(false);
    let mut classes = String::from("checkbox");
    if checked {
        classes.push_str(" is-checked");
    }
    let check = if checked { CHECK_SVG } else { "" };
    let invalid = node.state.invalid.clone();
    let error = invalid
        .map(|message| {
            format!(
                r#"<div class="field-error" role="alert"><span class="err-mark" aria-hidden="true"></span><span>{}</span></div>"#,
                escape_html(&message)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="field"><div class="field-row"><button class="{classes}" type="button" role="checkbox" aria-checked="{checked}" aria-labelledby="{id}-label" data-node="{node_id}">{check}</button><span class="field-label" id="{id}-label">{label}</span></div>{error}</div>"#,
        label = escape_html(&node.label),
        node_id = escape_html(&node.id)
    )
}

fn render_dialog(node: &Node) -> String {
    let mut fields = String::new();
    let mut secondary = Vec::new();
    let mut primary = Vec::new();
    for child in &node.children {
        match child.role {
            Role::Button => {
                if is_primary(child) {
                    primary.push(render_button(child, false));
                } else {
                    secondary.push(render_button(child, false));
                }
            }
            Role::TextInput => fields.push_str(&render_text_field(child)),
            Role::Textarea => fields.push_str(&render_textarea_field(child)),
            Role::Combobox => fields.push_str(&render_dialog_select(child)),
            Role::Checkbox | Role::Switch => fields.push_str(&render_dialog_checkbox(child)),
            Role::Heading => {}
            _ => fields.push_str(&render_component(child)),
        }
    }
    let eyebrow = node
        .id
        .strip_prefix("dialog.")
        .unwrap_or("dialog")
        .to_ascii_uppercase();
    let mut buttons = secondary;
    buttons.extend(primary);
    format!(
        r#"<div class="dialog-scrim" aria-hidden="true"></div><div class="dialog-wrap"><div class="dialog" role="dialog" aria-modal="true" aria-label="{label}" data-node="{id}"><div class="dialog-eyebrow"><span class="square-mark" aria-hidden="true"></span>{eyebrow}</div><h2 class="dialog-title">{label}</h2><div class="dialog-body">{fields}</div><div class="dialog-foot">{buttons}</div></div></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        buttons = buttons.join("")
    )
}

fn render_toast(node: &Node) -> String {
    let actions: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="toast" role="status" data-node="{}"><span class="dot dot--live" aria-hidden="true"></span><span class="toast-text">{}</span>{actions}<span class="toast-hint">click to dismiss</span></div>"#,
        escape_html(&node.id),
        escape_html(&node.label)
    )
}

fn render_textarea_field(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = node.value.clone().unwrap_or_default();
    let invalid = node.state.invalid.clone();
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let hint = node
        .description
        .clone()
        .map(|d| format!(r#"<span class="field-hint">{}</span>"#, escape_html(&d)))
        .unwrap_or_default();
    let placeholder = node
        .description
        .clone()
        .map(|d| format!(r#" placeholder="{}""#, escape_html(&d)))
        .unwrap_or_default();
    let invalid_class = if invalid.is_some() { " is-invalid" } else { "" };
    let aria_invalid = if invalid.is_some() {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let disabled = if node.state.enabled { "" } else { " disabled" };
    let error = invalid
        .map(|message| {
            format!(
                r#"<div class="field-error" role="alert"><span class="err-mark" aria-hidden="true"></span><span>{}</span></div>"#,
                escape_html(&message)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label>{hint}</div><textarea class="textarea{invalid_class}" id="{id}" rows="4"{placeholder}{required}{disabled}{aria_invalid} spellcheck="false" data-node="{node_id}">{value}</textarea>{error}</div>"#,
        value = escape_html(&value),
        node_id = escape_html(&node.id)
    )
}

fn initials(label: &str) -> String {
    let mut out = String::new();
    for word in label.split_whitespace() {
        if let Some(ch) = word.chars().find(|c| c.is_alphanumeric()) {
            for upper in ch.to_uppercase() {
                out.push(upper);
            }
            if out.chars().count() >= 2 {
                break;
            }
        }
    }
    if out.is_empty() {
        "?".to_string()
    } else {
        out
    }
}

fn control_disabled(node: &Node) -> &'static str {
    if node.state.enabled {
        ""
    } else {
        " disabled"
    }
}

fn render_switch_choice(node: &Node) -> String {
    let checked = node.state.checked.unwrap_or(false);
    let mut classes = String::from("switch");
    if checked {
        classes.push_str(" is-on");
    }
    let description = node
        .description
        .clone()
        .map(|d| format!(r#"<span class="choice-desc">{}</span>"#, escape_html(&d)))
        .unwrap_or_default();
    format!(
        r#"<div class="choice choice--switch"><div class="choice-main"><span class="choice-label">{label}</span>{description}</div><button class="{classes}" type="button" role="switch" aria-checked="{checked}" aria-label="{label}" data-node="{id}"{disabled}><span class="switch-knob" aria-hidden="true"></span></button></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

fn render_checkbox_choice(node: &Node) -> String {
    let checked = node.state.checked.unwrap_or(false);
    let mut classes = String::from("checkbox");
    if checked {
        classes.push_str(" is-checked");
    }
    let check = if checked { CHECK_SVG } else { "" };
    let description = node
        .description
        .clone()
        .map(|d| format!(r#"<span class="choice-desc">{}</span>"#, escape_html(&d)))
        .unwrap_or_default();
    format!(
        r#"<div class="choice"><button class="{classes}" type="button" role="checkbox" aria-checked="{checked}" aria-label="{label}" data-node="{id}"{disabled}>{check}</button><div class="choice-main"><span class="choice-label">{label}</span>{description}</div></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

fn render_radio_choice(node: &Node) -> String {
    let checked = node.state.checked.unwrap_or(false);
    let mut classes = String::from("radio");
    if checked {
        classes.push_str(" is-checked");
    }
    let description = node
        .description
        .clone()
        .map(|d| format!(r#"<span class="choice-desc">{}</span>"#, escape_html(&d)))
        .unwrap_or_default();
    format!(
        r#"<div class="choice"><button class="{classes}" type="button" role="radio" aria-checked="{checked}" aria-label="{label}" data-node="{id}"{disabled}><span class="radio-dot" aria-hidden="true"></span></button><div class="choice-main"><span class="choice-label">{label}</span>{description}</div></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

fn render_tag(node: &Node) -> String {
    let selected = node.state.selected;
    let mut classes = String::from("tag");
    if selected {
        classes.push_str(" is-selected");
    }
    let tone = match node.description.as_deref() {
        Some("ink") => "ink",
        Some("slate") => "slate",
        Some("low") => "low",
        Some("live") => "live",
        _ => "",
    };
    let dot = if tone.is_empty() {
        String::new()
    } else if tone == "ink" || tone == "slate" || tone == "live" {
        format!(r#"<span class="dot dot--{tone}" aria-hidden="true"></span>"#)
    } else {
        r#"<span class="dot dot--low" aria-hidden="true"></span>"#.to_string()
    };
    let pressed = if selected {
        r#" aria-pressed="true""#
    } else {
        ""
    };
    format!(
        r#"<span class="{classes}" data-node="{}"{pressed}>{dot}{}</span>"#,
        escape_html(&node.id),
        escape_html(&node.label)
    )
}

fn render_progress(node: &Node) -> String {
    let label = escape_html(&node.label);
    let parsed = node
        .value
        .as_deref()
        .and_then(|v| v.trim().trim_end_matches('%').trim().parse::<f32>().ok())
        .map(|v| v.clamp(0.0, 100.0));
    if desc_tokens(node).contains(&"circular") {
        let pct = parsed.unwrap_or(0.0);
        let radius = 18.0_f32;
        let circumference = 2.0 * std::f32::consts::PI * radius;
        let offset = circumference * (1.0 - pct / 100.0);
        let aria = if parsed.is_some() {
            format!(r#" aria-valuenow="{pct:.0}" aria-valuemin="0" aria-valuemax="100""#)
        } else {
            r#" aria-valuetext="loading""#.to_string()
        };
        return format!(
            r#"<div class="progress-field progress-field--circular" data-node="{id}"><div class="trel-ring" role="progressbar" aria-label="{label}"{aria}><svg width="48" height="48" viewBox="0 0 48 48" aria-hidden="true"><circle class="trel-ring-track" cx="24" cy="24" r="{radius}"/><circle class="trel-ring-bar" cx="24" cy="24" r="{radius}" stroke-dasharray="{circumference:.2}" stroke-dashoffset="{offset:.2}" transform="rotate(-90 24 24)"/></svg><span class="trel-ring-text">{pct:.0}%</span></div><span class="field-label">{label}</span></div>"#,
            id = escape_html(&node.id)
        );
    }
    let (bar_class, value_text, aria, width) = match parsed {
        Some(pct) => (
            "",
            format!("{pct:.0}%"),
            format!(r#" aria-valuenow="{pct:.0}" aria-valuemin="0" aria-valuemax="100""#),
            format!(r#" style="width:{pct:.0}%""#),
        ),
        None => (
            " is-indeterminate",
            "working".to_string(),
            r#" aria-valuetext="loading""#.to_string(),
            String::new(),
        ),
    };
    format!(
        r#"<div class="progress-field" data-node="{id}"><div class="field-row"><span class="field-label">{label}</span><span class="progress-value">{value_text}</span></div><div class="progress{bar_class}" role="progressbar" aria-label="{label}"{aria}><div class="progress-bar"{width}></div></div></div>"#,
        id = escape_html(&node.id)
    )
}

fn render_spinner(node: &Node) -> String {
    let size = match node.description.as_deref() {
        Some("sm") => " spinner--sm",
        Some("lg") => " spinner--lg",
        _ => "",
    };
    format!(
        r#"<span class="spinner{size}" role="progressbar" aria-label="{}" data-node="{}"></span>"#,
        escape_html(&node.label),
        escape_html(&node.id)
    )
}

fn render_skeleton(node: &Node) -> String {
    let shape = match node.description.as_deref() {
        Some("title") => " skeleton--title",
        Some("circle") => " skeleton--circle",
        Some("pill") => " skeleton--pill",
        Some("block") => " skeleton--block",
        _ => " skeleton--line",
    };
    let style = node
        .value
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .map(|v| format!(r#" style="width:{}""#, escape_html(v)))
        .unwrap_or_default();
    format!(
        r#"<span class="skeleton{shape}" aria-hidden="true" data-node="{}"{style}></span>"#,
        escape_html(&node.id)
    )
}

fn render_avatar(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let size = if tokens.contains(&"sm") {
        " avatar--sm"
    } else if tokens.contains(&"lg") {
        " avatar--lg"
    } else {
        ""
    };
    let status = tokens
        .iter()
        .find(|token| matches!(**token, "online" | "away" | "offline"))
        .map(|token| {
            format!(
                r#"<span class="avatar-status avatar-status--{token}" aria-hidden="true"></span>"#
            )
        })
        .unwrap_or_default();
    let content = match node.value.as_deref().and_then(safe_image_src) {
        Some(src) => format!(
            r#"<img class="avatar-img" src="{}" alt="{}" loading="lazy">"#,
            escape_html(src),
            escape_html(&node.label)
        ),
        None => escape_html(&initials(&node.label)),
    };
    let status_class = if status.is_empty() {
        ""
    } else {
        " avatar--status"
    };
    format!(
        r#"<span class="avatar{size}{status_class}" role="img" aria-label="{label}" title="{label}" data-node="{id}">{content}{status}</span>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id)
    )
}

fn render_banner(node: &Node) -> String {
    let inverse = node.description.as_deref() == Some("inverse");
    let mut classes = String::from("banner");
    if inverse {
        classes.push_str(" banner--inverse");
    }
    if node.state.busy {
        classes.push_str(" is-busy");
    }
    let mark = if node.state.busy {
        r#"<span class="spinner banner-spinner" aria-hidden="true"></span>"#.to_string()
    } else {
        r#"<span class="banner-mark" aria-hidden="true"></span>"#.to_string()
    };
    let body = node
        .value
        .clone()
        .map(|v| format!(r#"<p class="banner-text">{}</p>"#, escape_html(&v)))
        .unwrap_or_default();
    let children: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="{classes}" role="status" data-node="{id}">{mark}<div class="banner-body"><div class="banner-title">{title}</div>{body}{children}</div></div>"#,
        id = escape_html(&node.id),
        title = escape_html(&node.label)
    )
}

fn render_tab(node: &Node) -> String {
    let selected = node.state.selected;
    let mut classes = String::from("tab");
    if selected {
        classes.push_str(" is-selected");
    }
    format!(
        r#"<button class="{classes}" type="button" role="tab" aria-selected="{selected}" data-node="{}"{disabled}>{}</button>"#,
        escape_html(&node.id),
        escape_html(&node.label),
        disabled = control_disabled(node)
    )
}

fn render_tab_list(node: &Node) -> String {
    let tabs: String = node
        .children
        .iter()
        .map(|child| {
            if child.role == Role::Tab {
                render_tab(child)
            } else {
                render_component(child)
            }
        })
        .collect();
    format!(
        r#"<div class="tabs" role="tablist" aria-label="{}" data-node="{}">{tabs}</div>"#,
        escape_html(&node.label),
        escape_html(&node.id)
    )
}

fn render_card(node: &Node) -> String {
    let wide = node.description.as_deref() == Some("wide");
    let class = if wide { "card card--wide" } else { "card" };
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<section class="{class}" data-node="{id}"><h3 class="card-title">{title}</h3><div class="card-body">{body}</div></section>"#,
        id = escape_html(&node.id),
        title = escape_html(&node.label)
    )
}

fn render_text_node(node: &Node) -> String {
    let mut content = escape_html(&node.label);
    if let Some(value) = &node.value {
        if !value.is_empty() {
            content.push(' ');
            content.push_str(&escape_html(value));
        }
    }
    format!(r#"<p class="body-text">{content}</p>"#)
}

fn render_list(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let virtual_list = tokens.contains(&"virtual");
    let max_h = token_num(&tokens, "max-h");
    let mut classes = String::from("stack");
    if virtual_list || max_h.is_some() {
        classes.push_str(" stack--virtual");
    }
    let style = max_h
        .map(|value| format!(r#" style="max-height:{}px;""#, value.clamp(32, 4096)))
        .unwrap_or_default();
    let aria = aria_label_attr(node);
    let items: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="{classes}" role="list"{aria}{style} data-node="{id}">{items}</div>"#,
        id = escape_html(&node.id)
    )
}

fn render_list_item(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let mut classes = String::from("stack-item");
    if tokens.contains(&"swipe") {
        classes.push_str(" stack-item--swipe");
    }
    let inner = if node.children.is_empty() {
        let mut html = render_text_node(node);
        if let Some(desc) = node.description.as_ref().filter(|d| {
            !d.split_whitespace()
                .any(|token| token == "swipe" || token.starts_with("gap="))
        }) {
            html.push_str(&format!(
                r#"<p class="stack-item-desc">{}</p>"#,
                escape_html(desc)
            ));
        }
        html
    } else {
        node.children.iter().map(render_component).collect()
    };
    format!(
        r#"<div class="{classes}" role="listitem" data-node="{}">{inner}</div>"#,
        escape_html(&node.id)
    )
}

fn render_separator(node: &Node) -> String {
    if desc_tokens(node).contains(&"vertical") {
        r#"<span class="separator separator--v" role="separator" aria-orientation="vertical"></span>"#
            .to_string()
    } else {
        r#"<hr class="separator" role="separator">"#.to_string()
    }
}

fn render_icon(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let size = if tokens.contains(&"sm") {
        14
    } else if tokens.contains(&"lg") {
        22
    } else {
        18
    };
    let name = node.value.as_deref().unwrap_or("plus");
    let mut classes = String::from("trel-icon");
    if tokens.contains(&"muted") {
        classes.push_str(" trel-icon--muted");
    }
    if tokens.contains(&"accent") {
        classes.push_str(" trel-icon--accent");
    }
    let glyph = icon_svg(name, size);
    if node.label.trim().is_empty() {
        format!(
            r#"<span class="{classes}" aria-hidden="true" data-node="{}">{glyph}</span>"#,
            escape_html(&node.id)
        )
    } else {
        format!(
            r#"<span class="{classes}" role="img" aria-label="{}" data-node="{}">{glyph}</span>"#,
            escape_html(&node.label),
            escape_html(&node.id)
        )
    }
}

fn render_image(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let mut classes = String::from("trel-image");
    if tokens.contains(&"rounded") {
        classes.push_str(" trel-image--rounded");
    }
    if tokens.contains(&"circle") {
        classes.push_str(" trel-image--circle");
    }
    if tokens.contains(&"contain") {
        classes.push_str(" trel-image--contain");
    }
    let (default_w, default_h) = if tokens.contains(&"sm") {
        (48, 48)
    } else if tokens.contains(&"lg") {
        (180, 120)
    } else if tokens.contains(&"circle") {
        (64, 64)
    } else {
        (120, 80)
    };
    let width = token_num(&tokens, "w").unwrap_or(default_w).clamp(16, 640);
    let height = token_num(&tokens, "h").unwrap_or(default_h).clamp(16, 640);
    let style = if tokens.contains(&"circle") {
        format!("width:{width}px;height:{width}px;")
    } else {
        format!("width:{width}px;height:{height}px;")
    };
    let alt = if node.label.trim().is_empty() {
        "Image".to_string()
    } else {
        escape_html(&node.label)
    };
    match node.value.as_deref().and_then(safe_image_src) {
        Some(src) => format!(
            r#"<figure class="{classes}" style="{style}" data-node="{}"><img src="{}" alt="{alt}" loading="lazy"></figure>"#,
            escape_html(&node.id),
            escape_html(src)
        ),
        None => format!(
            r#"<figure class="{classes} trel-image--fallback" style="{style}" data-node="{}"><span class="trel-image-fallback" role="img" aria-label="{alt}">{alt}</span></figure>"#,
            escape_html(&node.id)
        ),
    }
}

fn render_badge(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let dot = tokens.contains(&"dot");
    let mut tone = String::new();
    if tokens.contains(&"accent") {
        tone.push_str(" trel-badge--accent");
    } else if tokens.contains(&"muted") {
        tone.push_str(" trel-badge--muted");
    }
    let value_text = node.value.clone().filter(|v| !v.is_empty());
    let marker_text = if dot {
        String::new()
    } else if let Some(text) = value_text {
        text
    } else if node.children.is_empty() {
        node.label.clone()
    } else {
        String::new()
    };
    let is_dot = dot || (marker_text.is_empty() && !node.children.is_empty());
    let mut marker_classes = format!("trel-badge{tone}");
    if is_dot {
        marker_classes.push_str(" trel-badge--dot");
    }
    let aria = if node.children.is_empty() {
        String::new()
    } else {
        aria_label_attr(node)
    };
    let marker = format!(
        r#"<span class="{marker_classes}"{aria}>{}</span>"#,
        escape_html(&marker_text)
    );
    if node.children.is_empty() {
        format!(
            r#"<span class="trel-badge-standalone" data-node="{}">{marker}</span>"#,
            escape_html(&node.id)
        )
    } else {
        let body: String = node.children.iter().map(render_component).collect();
        let wrap_class = if is_dot {
            "trel-badge-wrap trel-badge-wrap--dot"
        } else {
            "trel-badge-wrap"
        };
        format!(
            r#"<span class="{wrap_class}" data-node="{}">{body}{marker}</span>"#,
            escape_html(&node.id)
        )
    }
}

fn render_stack(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let (align_items, justify_items) = tokens
        .iter()
        .find_map(|token| alignment_pair(token))
        .unwrap_or(("start", "start"));
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-stack" style="align-items:{align_items};justify-items:{justify_items};" role="group"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_positioned(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let (align_self, justify_self) = tokens
        .iter()
        .find_map(|token| alignment_pair(token))
        .unwrap_or(("start", "start"));
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-positioned" style="align-self:{align_self};justify-self:{justify_self};" data-node="{}">{body}</div>"#,
        escape_html(&node.id)
    )
}

fn render_grid(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let cols = token_num(&tokens, "cols")
        .or_else(|| {
            node.value
                .as_deref()
                .and_then(|v| v.trim().parse::<u32>().ok())
        })
        .unwrap_or(2)
        .clamp(1, 12);
    let gap = token_num(&tokens, "gap").unwrap_or(12).clamp(0, 96);
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-grid" style="grid-template-columns:repeat({cols},minmax(0,1fr));gap:{gap}px;" role="group"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_wrap(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let gap = token_num(&tokens, "gap").unwrap_or(12).clamp(0, 96);
    let align = if tokens.contains(&"start") {
        "flex-start"
    } else if tokens.contains(&"end") {
        "flex-end"
    } else {
        "center"
    };
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-wrap" style="gap:{gap}px;align-items:{align};" role="group"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_padding(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let base = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .or_else(|| token_num(&tokens, "p"))
        .unwrap_or(12)
        .clamp(0, 256);
    let px = token_num(&tokens, "px").unwrap_or(base).clamp(0, 256);
    let py = token_num(&tokens, "py").unwrap_or(base).clamp(0, 256);
    let top = token_num(&tokens, "pt").unwrap_or(py).clamp(0, 256);
    let right = token_num(&tokens, "pr").unwrap_or(px).clamp(0, 256);
    let bottom = token_num(&tokens, "pb").unwrap_or(py).clamp(0, 256);
    let left = token_num(&tokens, "pl").unwrap_or(px).clamp(0, 256);
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-padding" style="padding:{top}px {right}px {bottom}px {left}px;" data-node="{}">{body}</div>"#,
        escape_html(&node.id)
    )
}

fn render_spacer(_node: &Node) -> String {
    r#"<div class="trel-spacer" aria-hidden="true"></div>"#.to_string()
}

fn render_scroll(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let horizontal = tokens.contains(&"horizontal");
    let fallback = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let style = if horizontal {
        let max_w = token_num(&tokens, "max-w").or(fallback);
        match max_w {
            Some(w) => format!("max-width:{}px;", w.clamp(32, 4096)),
            None => String::new(),
        }
    } else {
        let max_h = token_num(&tokens, "max-h").or(fallback).unwrap_or(240);
        format!("max-height:{}px;", max_h.clamp(32, 4096))
    };
    let class = if horizontal {
        "trel-scroll trel-scroll--h"
    } else {
        "trel-scroll trel-scroll--v"
    };
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="{class}" style="{style}" tabindex="0" role="group"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_slider(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let min = token_f64(&tokens, "min").unwrap_or(0.0);
    let mut max = token_f64(&tokens, "max").unwrap_or(100.0);
    if max <= min {
        max = min + 1.0;
    }
    let step = token_f64(&tokens, "step")
        .filter(|value| *value > 0.0)
        .unwrap_or(1.0);
    let value = node
        .value
        .as_deref()
        .and_then(|raw| raw.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(min)
        .clamp(min, max);
    let suffix = token_raw(&tokens, "suffix").unwrap_or("");
    let suffix_escaped = escape_html(suffix);
    let id = dom_id(node);
    let output = format!("{}{suffix_escaped}", fmt_num(value));
    let error = field_error_html(node);
    format!(
        r#"<div class="field trel-slider"><div class="trel-slider-head"><label class="field-label" for="{id}">{label}</label><output class="trel-slider-out" for="{id}" data-slider-out="{node_id}" data-suffix="{suffix_escaped}">{output}</output></div><input class="trel-slider-input" id="{id}" type="range" min="{min}" max="{max}" step="{step}" value="{value}" data-node="{node_id}" data-suffix="{suffix_escaped}"{disabled}>{error}</div>"#,
        label = escape_html(&node.label),
        node_id = escape_html(&node.id),
        min = fmt_num(min),
        max = fmt_num(max),
        step = fmt_num(step),
        value = fmt_num(value),
        disabled = control_disabled(node)
    )
}

fn render_number_input(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let invalid = node.state.invalid.is_some();
    let invalid_class = if invalid { " is-invalid" } else { "" };
    let aria_invalid = if invalid {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let prefix = token_raw(&tokens, "prefix")
        .map(|value| format!(r#"<span class="trel-affix">{}</span>"#, escape_html(value)))
        .unwrap_or_default();
    let suffix = token_raw(&tokens, "suffix")
        .map(|value| format!(r#"<span class="trel-affix">{}</span>"#, escape_html(value)))
        .unwrap_or_default();
    let min_attr = token_f64(&tokens, "min")
        .map(|value| format!(r#" min="{}""#, fmt_num(value)))
        .unwrap_or_default();
    let max_attr = token_f64(&tokens, "max")
        .map(|value| format!(r#" max="{}""#, fmt_num(value)))
        .unwrap_or_default();
    let step_attr = token_f64(&tokens, "step")
        .filter(|value| *value > 0.0)
        .map(|value| format!(r#" step="{}""#, fmt_num(value)))
        .unwrap_or_default();
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label></div><div class="trel-number-row">{prefix}<input class="input trel-number{invalid_class}" id="{id}" type="number" value="{value}"{min_attr}{max_attr}{step_attr}{required}{aria_invalid} data-node="{node_id}">{suffix}</div>{error}</div>"#,
        node_id = escape_html(&node.id)
    )
}

fn render_search(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let invalid = node.state.invalid.is_some();
    let invalid_class = if invalid { " is-invalid" } else { "" };
    let aria_invalid = if invalid {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let hint = node
        .description
        .as_ref()
        .map(|d| format!(r#"<span class="field-hint">{}</span>"#, escape_html(d)))
        .unwrap_or_default();
    let placeholder = node
        .description
        .as_ref()
        .map(|d| format!(r#" placeholder="{}""#, escape_html(d)))
        .unwrap_or_default();
    let results = if node.children.is_empty() {
        String::new()
    } else {
        let children: String = node.children.iter().map(render_component).collect();
        format!(
            r#"<div class="trel-search-results" role="listbox" aria-label="{}">{children}</div>"#,
            escape_html(&node.label)
        )
    };
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label>{hint}</div><div class="trel-search-wrap"><span class="trel-search-icon" aria-hidden="true">{icon}</span><input class="input trel-search{invalid_class}" id="{id}" type="search" value="{value}"{placeholder}{required}{aria_invalid} autocomplete="off" spellcheck="false" data-node="{node_id}"></div>{results}{error}</div>"#,
        icon = icon_svg("search", 16),
        node_id = escape_html(&node.id)
    )
}

fn render_multi_select(node: &Node) -> String {
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let hint = node
        .description
        .as_ref()
        .map(|d| format!(r#"<span class="field-hint">{}</span>"#, escape_html(d)))
        .unwrap_or_default();
    let options = if node.children.is_empty() {
        r#"<div class="trel-multiselect-empty">No options</div>"#.to_string()
    } else {
        node.children.iter().map(render_component).collect()
    };
    let error = field_error_html(node);
    let node_id = escape_html(&node.id);
    if node.state.expanded == Some(false) {
        let selected: Vec<&str> = node
            .children
            .iter()
            .filter(|child| child.state.checked == Some(true))
            .map(|child| child.label.as_str())
            .collect();
        let summary = if selected.is_empty() {
            "Select…".to_string()
        } else {
            selected.join(", ")
        };
        let selected_count = selected.len();
        return format!(
            r#"<div class="field trel-multiselect"><div class="field-row"><span class="field-label" id="{id}-label">{label}</span>{hint}</div><button class="select trel-multiselect-trigger" type="button" id="{id}" data-node="{node_id}" data-trel-action="click" aria-labelledby="{id}-label" aria-expanded="false" data-selected-count="{selected_count}"><span class="select-value">{summary}</span>{CHEVRON_SVG}</button>{error}</div>"#,
            summary = escape_html(&summary)
        );
    }
    format!(
        r#"<div class="field trel-multiselect"><div class="field-row"><span class="field-label" id="{id}-label">{label}</span>{hint}</div><div class="trel-multiselect-list" role="group" aria-labelledby="{id}-label" data-node="{node_id}">{options}</div>{error}</div>"#
    )
}

fn render_segmented_button(node: &Node) -> String {
    let mut segments = String::new();
    for child in &node.children {
        let selected = child.state.selected;
        let classes = if selected {
            "trel-segment is-selected"
        } else {
            "trel-segment"
        };
        let _ = write!(
            segments,
            r#"<button class="{classes}" type="button" aria-pressed="{selected}" data-node="{id}"{disabled}>{label}</button>"#,
            id = escape_html(&child.id),
            disabled = control_disabled(child),
            label = escape_html(&child.label)
        );
    }
    format!(
        r#"<div class="trel-segmented" role="group"{aria} data-node="{id}">{segments}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_date_picker(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let selected = node.value.as_deref().and_then(Date::parse);
    let (year, month) = selected
        .map(|date| (date.year() as i32, date.month() as u32))
        .or_else(|| token_raw(&tokens, "month").and_then(parse_year_month))
        .unwrap_or((2026, 1));
    let (prev_year, prev_month) = shift_month(year, month, -1);
    let (next_year, next_month) = shift_month(year, month, 1);
    let prev_arg = format!("{prev_year:04}-{prev_month:02}-01");
    let next_arg = format!("{next_year:04}-{next_month:02}-01");
    let disabled = control_disabled(node);
    let title = format!("{} {}", MONTH_NAMES[(month - 1) as usize], year);
    let mut grid = String::new();
    for day_name in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
        let _ = write!(grid, r#"<span class="trel-cal-week">{day_name}</span>"#);
    }
    let blanks = calendar_weekday_monday(year, month, 1);
    for _ in 0..blanks {
        grid.push_str(r#"<span class="trel-cal-blank" aria-hidden="true"></span>"#);
    }
    let total_days = calendar_days_in_month(year, month);
    for day in 1..=total_days {
        let date_text = format!("{year:04}-{month:02}-{day:02}");
        let is_selected = selected
            .map(|date| {
                date.year() as i32 == year
                    && date.month() as u32 == month
                    && date.day() as u32 == day
            })
            .unwrap_or(false);
        let classes = if is_selected {
            "trel-cal-day is-selected"
        } else {
            "trel-cal-day"
        };
        let current = if is_selected {
            r#" aria-current="date""#
        } else {
            ""
        };
        let _ = write!(
            grid,
            r#"<button class="{classes}" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{date_text}" aria-label="{date_text}"{current}{disabled}>{day}</button>"#,
            node_id = escape_html(&node.id)
        );
    }
    let footer = selected
        .map(|date| {
            format!(
                r#"<div class="trel-cal-foot">Selected · {}</div>"#,
                escape_html(&date.to_string())
            )
        })
        .unwrap_or_default();
    let label = if node.label.trim().is_empty() {
        "Date picker".to_string()
    } else {
        escape_html(&node.label)
    };
    format!(
        r#"<div class="trel-datepicker" role="group" aria-label="{label}" data-node="{node_id}"><div class="trel-cal-head"><button class="trel-cal-nav" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{prev_arg}" aria-label="Previous month"{disabled}>{prev_icon}</button><span class="trel-cal-title">{title}</span><button class="trel-cal-nav" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{next_arg}" aria-label="Next month"{disabled}>{next_icon}</button></div><div class="trel-cal-grid">{grid}</div>{footer}</div>"#,
        node_id = escape_html(&node.id),
        prev_icon = icon_svg("chevron-left", 15),
        next_icon = icon_svg("chevron-right", 15),
    )
}

fn render_time_picker(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let id = dom_id(node);
    let label = escape_html(&node.label);
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let invalid = node.state.invalid.is_some();
    let invalid_class = if invalid { " is-invalid" } else { "" };
    let aria_invalid = if invalid {
        r#" aria-invalid="true""#
    } else {
        ""
    };
    let required = if node.state.required { " required" } else { "" };
    let required_mark = if node.state.required {
        r#"<span class="req" aria-hidden="true">*</span>"#
    } else {
        ""
    };
    let step = token_num(&tokens, "step").unwrap_or(60).clamp(1, 3600);
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label></div><div class="trel-time-wrap"><span class="trel-icon" aria-hidden="true">{icon}</span><input class="input trel-time{invalid_class}" id="{id}" type="time" value="{value}" step="{step}"{required}{aria_invalid} data-node="{node_id}"></div>{error}</div>"#,
        icon = icon_svg("clock", 16),
        node_id = escape_html(&node.id)
    )
}

fn render_popup_menu(node: &Node) -> String {
    if node.state.expanded == Some(false) {
        return String::new();
    }
    let mut items = String::new();
    for child in &node.children {
        match child.role {
            Role::Button => {
                let meta = child
                    .description
                    .as_ref()
                    .map(|d| format!(r#"<span class="trel-menu-meta">{}</span>"#, escape_html(d)))
                    .unwrap_or_default();
                let _ = write!(
                    items,
                    r#"<button class="trel-menu-item" type="button" role="menuitem" data-node="{}"{}><span>{}</span>{meta}</button>"#,
                    escape_html(&child.id),
                    control_disabled(child),
                    escape_html(&child.label)
                );
            }
            Role::ListItem => {
                let meta = child
                    .description
                    .as_ref()
                    .map(|d| format!(r#"<span class="trel-menu-meta">{}</span>"#, escape_html(d)))
                    .unwrap_or_default();
                let _ = write!(
                    items,
                    r#"<div class="trel-menu-item trel-menu-item--static" role="menuitem"><span>{}</span>{meta}</div>"#,
                    escape_html(&child.label)
                );
            }
            _ => items.push_str(&render_component(child)),
        }
    }
    format!(
        r#"<div class="trel-menu" role="menu"{aria} data-node="{id}">{items}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_bottom_sheet(node: &Node) -> String {
    if node.state.expanded == Some(false) {
        return String::new();
    }
    let label = if node.label.trim().is_empty() {
        "Sheet".to_string()
    } else {
        escape_html(&node.label)
    };
    let subtitle = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| format!(r#"<p class="sheet-subtitle">{}</p>"#, escape_html(text)))
        .unwrap_or_default();
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="sheet-scrim" aria-hidden="true"></div><div class="sheet-wrap"><section class="sheet" role="dialog" aria-modal="true" aria-label="{label}" data-node="{node_id}"><header class="sheet-head"><h2 class="sheet-title">{label}</h2>{subtitle}</header><div class="sheet-body">{body}</div></section></div>"#,
        node_id = escape_html(&node.id)
    )
}

fn render_loading_overlay(node: &Node) -> String {
    let label = if node.label.trim().is_empty() {
        "Loading".to_string()
    } else {
        escape_html(&node.label)
    };
    let description = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| {
            format!(
                r#"<span class="trel-loading-desc">{}</span>"#,
                escape_html(text)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="trel-loading" role="status" aria-live="polite" data-node="{id}"><span class="spinner" aria-hidden="true"></span><span class="trel-loading-text"><span class="trel-loading-title">{label}</span>{description}</span></div>"#,
        id = escape_html(&node.id)
    )
}

fn render_confirm_dialog(node: &Node) -> String {
    if node.state.expanded == Some(false) {
        return String::new();
    }
    let label = if node.label.trim().is_empty() {
        "Confirm".to_string()
    } else {
        escape_html(&node.label)
    };
    let message = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| format!(r#"<p class="confirm-message">{}</p>"#, escape_html(text)))
        .unwrap_or_default();
    let actions: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="confirm-scrim" aria-hidden="true"></div><div class="confirm-wrap"><div class="confirm-dialog" role="alertdialog" aria-modal="true" aria-label="{label}" data-node="{id}"><h2 class="confirm-title">{label}</h2>{message}<div class="confirm-actions">{actions}</div></div></div>"#,
        id = escape_html(&node.id)
    )
}

fn render_form(node: &Node) -> String {
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-form" role="form"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_form_field(node: &Node) -> String {
    let label = if node.label.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<span class="field-label">{}</span>"#,
            escape_html(&node.label)
        )
    };
    let hint = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| format!(r#"<span class="field-hint">{}</span>"#, escape_html(text)))
        .unwrap_or_default();
    let body: String = node.children.iter().map(render_component).collect();
    let error = field_error_html(node);
    format!(
        r#"<div class="field trel-form-field" data-node="{id}"><div class="field-row">{label}{hint}</div>{body}{error}</div>"#,
        id = escape_html(&node.id)
    )
}

fn render_pagination(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let pages = token_num(&tokens, "pages").unwrap_or(1).max(1) as usize;
    let current = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, pages);
    let disabled = control_disabled(node);
    let node_id = escape_html(&node.id);
    let mut buttons = String::new();
    let prev = current.saturating_sub(1).max(1);
    let next = (current + 1).min(pages);
    let _ = write!(
        buttons,
        r#"<button class="trel-page-btn" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{prev}" aria-label="Previous page"{disabled}>{}</button>"#,
        icon_svg("chevron-left", 14)
    );
    for page in 1..=pages {
        let classes = if page == current {
            "trel-page-btn is-current"
        } else {
            "trel-page-btn"
        };
        let current_attr = if page == current {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(
            buttons,
            r#"<button class="{classes}" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{page}" aria-label="Page {page}"{current_attr}{disabled}>{page}</button>"#
        );
    }
    let _ = write!(
        buttons,
        r#"<button class="trel-page-btn" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{next}" aria-label="Next page"{disabled}>{}</button>"#,
        icon_svg("chevron-right", 14)
    );
    format!(
        r#"<nav class="trel-pagination" role="navigation"{aria} data-node="{node_id}">{buttons}</nav>"#,
        aria = if node.label.trim().is_empty() {
            r#" aria-label="Pagination""#.to_string()
        } else {
            aria_label_attr(node)
        }
    )
}

fn render_expansion_tile(node: &Node) -> String {
    let expanded = node.state.expanded == Some(true);
    let classes = if expanded {
        "trel-expansion is-open"
    } else {
        "trel-expansion"
    };
    let subtitle = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| {
            format!(
                r#"<span class="trel-expansion-sub">{}</span>"#,
                escape_html(text)
            )
        })
        .unwrap_or_default();
    let body = if expanded {
        let inner: String = node.children.iter().map(render_component).collect();
        format!(r#"<div class="trel-expansion-body">{inner}</div>"#)
    } else {
        String::new()
    };
    format!(
        r#"<div class="{classes}" data-node="{id}"><button class="trel-expansion-head" type="button" data-node="{id}" data-trel-action="click" aria-expanded="{expanded}"{disabled}><span class="trel-expansion-title">{label}</span>{subtitle}<span class="trel-expansion-chevron" aria-hidden="true">{chevron}</span></button>{body}</div>"#,
        id = escape_html(&node.id),
        label = escape_html(&node.label),
        disabled = control_disabled(node),
        chevron = icon_svg("chevron-down", 16)
    )
}

fn render_breadcrumb(node: &Node) -> String {
    let total = node.children.len();
    let mut items = String::new();
    for (index, child) in node.children.iter().enumerate() {
        let last = index + 1 == total;
        let label = escape_html(&child.label);
        let current_attr = if last { r#" aria-current="page""# } else { "" };
        let content = if last {
            format!(r#"<span class="trel-crumb is-current"{current_attr}>{label}</span>"#)
        } else if child.actions.contains(&Action::Click) {
            format!(
                r#"<button class="trel-crumb" type="button" data-node="{}"{current_attr}>{label}</button>"#,
                escape_html(&child.id)
            )
        } else {
            format!(r#"<span class="trel-crumb"{current_attr}>{label}</span>"#)
        };
        if index > 0 {
            items.push_str(r#"<span class="trel-crumb-sep" aria-hidden="true">/</span>"#);
        }
        items.push_str(&content);
    }
    format!(
        r#"<nav class="trel-breadcrumb" role="navigation"{aria} data-node="{id}">{items}</nav>"#,
        aria = if node.label.trim().is_empty() {
            r#" aria-label="Breadcrumb""#.to_string()
        } else {
            aria_label_attr(node)
        },
        id = escape_html(&node.id)
    )
}

fn render_tree_node(node: &Node) -> String {
    let children = if node.children.is_empty() || node.state.expanded == Some(false) {
        String::new()
    } else {
        let nested: String = node.children.iter().map(render_tree_node).collect();
        format!(r#"<ul class="trel-tree-group" role="group">{nested}</ul>"#)
    };
    let expanded_attr = if node.children.is_empty() {
        String::new()
    } else {
        format!(r#" aria-expanded="{}""#, node.state.expanded != Some(false))
    };
    let desc = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| {
            format!(
                r#"<span class="trel-tree-desc">{}</span>"#,
                escape_html(text)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<li class="trel-tree-item" role="treeitem" data-node="{id}"{expanded_attr}><span class="trel-tree-label">{label}</span>{desc}{children}</li>"#,
        id = escape_html(&node.id),
        label = escape_html(&node.label)
    )
}

fn render_tree_view(node: &Node) -> String {
    let items: String = node.children.iter().map(render_tree_node).collect();
    format!(
        r#"<ul class="trel-tree" role="tree"{aria} data-node="{id}">{items}</ul>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_stepper(node: &Node) -> String {
    let current = node
        .children
        .iter()
        .position(|child| child.state.selected)
        .unwrap_or(0);
    let mut items = String::new();
    for (index, child) in node.children.iter().enumerate() {
        let state = if index == current {
            " is-current"
        } else if index < current {
            " is-done"
        } else {
            ""
        };
        let desc = child
            .description
            .as_ref()
            .filter(|text| !text.is_empty())
            .map(|text| {
                format!(
                    r#"<span class="trel-step-desc">{}</span>"#,
                    escape_html(text)
                )
            })
            .unwrap_or_default();
        let marker = if index < current {
            icon_svg("check", 13)
        } else {
            format!("{}", index + 1)
        };
        let _ = write!(
            items,
            r#"<li class="trel-step{state}" data-node="{}"><span class="trel-step-marker" aria-hidden="true">{marker}</span><span class="trel-step-text"><span class="trel-step-title">{}</span>{desc}</span></li>"#,
            escape_html(&child.id),
            escape_html(&child.label)
        );
    }
    format!(
        r#"<ol class="trel-stepper"{aria} data-node="{id}">{items}</ol>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_chip(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let input = tokens.contains(&"input");
    let mut classes = String::from("trel-chip");
    for variant in ["filter", "choice", "input", "action"] {
        if tokens.contains(&variant) {
            classes.push_str(&format!(" trel-chip--{variant}"));
        }
    }
    if node.state.selected {
        classes.push_str(" is-selected");
    }
    let interactive =
        !input && (node.actions.contains(&Action::Click) || tokens.contains(&"action"));
    let check = if node.state.selected {
        format!(
            r#"<span class="trel-chip-check" aria-hidden="true">{}</span>"#,
            icon_svg("check", 12)
        )
    } else {
        String::new()
    };
    let dismiss = if input || tokens.contains(&"dismissible") {
        format!(
            r#"<button class="trel-chip-x" type="button" data-node="{}" data-trel-action="set-value" data-trel-arg="" aria-label="Remove {}">{}</button>"#,
            escape_html(&node.id),
            escape_html(&node.label),
            icon_svg("x", 12)
        )
    } else {
        String::new()
    };
    if interactive {
        format!(
            r#"<button class="{classes}" type="button" data-node="{id}" aria-pressed="{selected}"{disabled}>{check}<span>{label}</span></button>"#,
            id = escape_html(&node.id),
            selected = node.state.selected,
            disabled = control_disabled(node),
            label = escape_html(&node.label)
        )
    } else {
        format!(
            r#"<span class="{classes}" data-node="{id}">{check}<span>{label}</span>{dismiss}</span>"#,
            id = escape_html(&node.id),
            label = escape_html(&node.label)
        )
    }
}

fn render_upload(node: &Node) -> String {
    let desc = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| {
            format!(
                r#"<span class="trel-upload-desc">{}</span>"#,
                escape_html(text)
            )
        })
        .unwrap_or_default();
    let actions: String = node.children.iter().map(render_component).collect();
    let actions_html = if actions.is_empty() {
        String::new()
    } else {
        format!(r#"<div class="trel-upload-actions">{actions}</div>"#)
    };
    format!(
        r#"<div class="trel-upload" role="group"{aria} data-node="{id}"><span class="trel-upload-icon" aria-hidden="true">{icon}</span><span class="trel-upload-title">{label}</span>{desc}{actions_html}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id),
        icon = icon_svg("upload", 22),
        label = escape_html(&node.label)
    )
}

fn render_color_picker(node: &Node) -> String {
    let id = dom_id(node);
    let value = node
        .value
        .as_deref()
        .filter(|v| v.starts_with('#') && (v.len() == 4 || v.len() == 7))
        .unwrap_or("#171717");
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}</label></div><div class="trel-color-wrap"><input class="trel-color" id="{id}" type="color" value="{value}" data-node="{node_id}"{disabled}><span class="trel-color-hex">{value}</span></div>{error}</div>"#,
        label = escape_html(&node.label),
        value = escape_html(value),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

fn render_rating(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let max = token_num(&tokens, "max").unwrap_or(5).clamp(1, 10);
    let value = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .unwrap_or(0.0);
    let mut stars = String::new();
    for index in 1..=max {
        let active = (index as f64) <= value;
        let class = if active {
            "trel-star is-active"
        } else {
            "trel-star"
        };
        let _ = write!(
            stars,
            r#"<button class="{class}" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{index}" aria-label="{index} of {max}"{disabled}>{icon}</button>"#,
            node_id = escape_html(&node.id),
            disabled = control_disabled(node),
            icon = icon_svg("star", 18)
        );
    }
    format!(
        r#"<div class="trel-rating" role="group"{aria} data-node="{node_id}">{stars}</div>"#,
        aria = aria_label_attr(node),
        node_id = escape_html(&node.id)
    )
}

fn render_tag_input(node: &Node) -> String {
    let id = dom_id(node);
    let tags: String = node
        .value
        .as_deref()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(|tag| format!(r#"<span class="trel-tag-item">{}</span>"#, escape_html(tag)))
        .collect();
    let placeholder = node
        .description
        .as_ref()
        .map(|d| format!(r#" placeholder="{}""#, escape_html(d)))
        .unwrap_or_default();
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}</label></div><div class="trel-tag-input">{tags}<input class="input trel-tag-field" id="{id}" type="text" value=""{placeholder} data-node="{node_id}"{disabled}></div>{error}</div>"#,
        label = escape_html(&node.label),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

fn render_masked_input(node: &Node) -> String {
    let id = dom_id(node);
    let mask = node
        .description
        .clone()
        .unwrap_or_else(|| "XXXX-XXXX".into());
    let max_len = mask.chars().count();
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}</label></div><input class="input trel-masked" id="{id}" type="text" value="{value}" placeholder="{mask}" maxlength="{max_len}" inputmode="numeric" data-node="{node_id}"{disabled}>{error}</div>"#,
        label = escape_html(&node.label),
        mask = escape_html(&mask),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

fn render_otp_input(node: &Node) -> String {
    let id = dom_id(node);
    let tokens = desc_tokens(node);
    let length = token_num(&tokens, "length").unwrap_or(6).clamp(4, 10);
    let value = escape_html(node.value.as_deref().unwrap_or(""));
    let error = field_error_html(node);
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}</label></div><input class="input trel-otp" id="{id}" type="text" value="{value}" maxlength="{length}" inputmode="numeric" autocomplete="one-time-code" aria-label="{label}" data-node="{node_id}"{disabled}>{error}</div>"#,
        label = escape_html(&node.label),
        node_id = escape_html(&node.id),
        disabled = control_disabled(node)
    )
}

fn render_timeline(node: &Node) -> String {
    let items: String = node
        .children
        .iter()
        .map(|child| {
            format!(
                r#"<li class="trel-timeline-item"><span class="trel-timeline-dot" aria-hidden="true"></span><div class="trel-timeline-content">{}</div></li>"#,
                render_component(child)
            )
        })
        .collect();
    format!(
        r#"<ol class="trel-timeline"{aria} data-node="{id}">{items}</ol>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_carousel(node: &Node) -> String {
    let total = node.children.len();
    if total == 0 {
        return String::new();
    }
    let index = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0)
        .min(total - 1);
    let active = render_component(&node.children[index]);
    let node_id = escape_html(&node.id);
    let disabled = control_disabled(node);
    let prev = if index == 0 { total - 1 } else { index - 1 };
    let next = (index + 1) % total;
    let dots: String = (0..total)
        .map(|i| {
            let class = if i == index {
                "trel-carousel-dot is-active"
            } else {
                "trel-carousel-dot"
            };
            format!(
                r#"<button class="{class}" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{i}" aria-label="Go to slide {}"{disabled}></button>"#,
                i + 1
            )
        })
        .collect();
    format!(
        r#"<div class="trel-carousel" role="group" aria-roledescription="carousel"{aria} data-node="{node_id}"><div class="trel-carousel-viewport">{active}</div><div class="trel-carousel-controls"><button class="trel-carousel-nav" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{prev}" aria-label="Previous slide"{disabled}>{prev_icon}</button><div class="trel-carousel-dots">{dots}</div><button class="trel-carousel-nav" type="button" data-node="{node_id}" data-trel-action="set-value" data-trel-arg="{next}" aria-label="Next slide"{disabled}>{next_icon}</button></div></div>"#,
        aria = aria_label_attr(node),
        prev_icon = icon_svg("chevron-left", 15),
        next_icon = icon_svg("chevron-right", 15)
    )
}

fn render_statistic(node: &Node) -> String {
    let delta = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| {
            format!(
                r#"<span class="trel-stat-delta">{}</span>"#,
                escape_html(text)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="trel-stat" data-node="{id}"><span class="trel-stat-label">{label}</span><span class="trel-stat-value">{value}</span>{delta}</div>"#,
        id = escape_html(&node.id),
        label = escape_html(&node.label),
        value = escape_html(node.value.as_deref().unwrap_or("-"))
    )
}

fn render_chart(node: &Node) -> String {
    let values = parse_csv_numbers(node.value.as_deref());
    let max = values.iter().cloned().fold(0.0_f64, f64::max).max(1.0);
    let bars: String = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let height = ((value.max(0.0) / max) * 100.0).clamp(4.0, 100.0);
            format!(
                r#"<span class="trel-chart-bar" style="height:{height:.0}%" title="{}: {}"></span>"#,
                index + 1,
                fmt_num(*value)
            )
        })
        .collect();
    format!(
        r#"<div class="trel-chart" role="img"{aria} data-node="{id}"><div class="trel-chart-bars">{bars}</div></div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_heatmap(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let cols = token_num(&tokens, "cols").unwrap_or(7).clamp(1, 52);
    let values = parse_csv_numbers(node.value.as_deref());
    let cells: String = values
        .iter()
        .map(|value| {
            let level = value.round().clamp(0.0, 4.0) as u32;
            format!(r#"<span class="trel-heat-cell trel-heat--{level}"></span>"#)
        })
        .collect();
    format!(
        r#"<div class="trel-heatmap" role="img" style="grid-template-columns:repeat({cols},minmax(0,1fr));"{aria} data-node="{id}">{cells}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_code_viewer(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let diff = tokens.contains(&"diff");
    let lang = token_raw(&tokens, "lang").unwrap_or("");
    let code = node.value.clone().unwrap_or_else(|| node.label.clone());
    let lines: String = code
        .lines()
        .map(|line| {
            let (class, text) = if diff {
                if let Some(rest) = line.strip_prefix('+') {
                    ("trel-code-line is-add", rest)
                } else if let Some(rest) = line.strip_prefix('-') {
                    ("trel-code-line is-del", rest)
                } else {
                    ("trel-code-line", line)
                }
            } else {
                ("trel-code-line", line)
            };
            format!(r#"<span class="{class}">{}</span>"#, escape_html(text))
        })
        .collect::<Vec<_>>()
        .join("\n");
    let aria = if node.label.trim().is_empty() {
        "Code".to_string()
    } else {
        escape_html(&node.label)
    };
    format!(
        r#"<pre class="trel-code" tabindex="0" aria-label="{aria}" data-lang="{}" data-node="{id}"><code>{lines}</code></pre>"#,
        escape_html(lang),
        id = escape_html(&node.id)
    )
}

fn render_tab_panel(node: &Node) -> String {
    let hidden = if node.state.selected { "" } else { " hidden" };
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-tabpanel" role="tabpanel"{aria} data-node="{id}"{hidden}>{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_popover(node: &Node, hover_card: bool) -> String {
    let class = if hover_card {
        "trel-popover trel-hovercard"
    } else {
        "trel-popover"
    };
    let title = if node.label.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<div class="trel-popover-title">{}</div>"#,
            escape_html(&node.label)
        )
    };
    let body = node
        .description
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| format!(r#"<p class="trel-popover-text">{}</p>"#, escape_html(text)))
        .unwrap_or_default();
    let children: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="{class}" role="dialog"{aria} data-node="{id}">{title}{body}{children}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_command_palette(node: &Node) -> String {
    let placeholder = node.description.as_deref().unwrap_or("Type a command…");
    let mut list = String::new();
    for child in &node.children {
        if child.role == Role::Button {
            let meta = child
                .description
                .as_ref()
                .map(|d| format!(r#"<span class="trel-menu-meta">{}</span>"#, escape_html(d)))
                .unwrap_or_default();
            let _ = write!(
                list,
                r#"<button class="trel-menu-item" type="button" role="menuitem" data-node="{}"{}><span>{}</span>{meta}</button>"#,
                escape_html(&child.id),
                control_disabled(child),
                escape_html(&child.label)
            );
        } else {
            list.push_str(&render_component(child));
        }
    }
    format!(
        r#"<div class="trel-command" role="dialog"{aria} data-node="{id}"><div class="trel-command-input-wrap"><span class="trel-search-icon" aria-hidden="true">{icon}</span><input class="input trel-command-input" type="search" placeholder="{placeholder}" aria-label="{label}" autocomplete="off" spellcheck="false" data-node="{id}"></div><div class="trel-command-list" role="menu">{list}</div></div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id),
        icon = icon_svg("search", 16),
        placeholder = escape_html(placeholder),
        label = escape_html(if node.label.trim().is_empty() {
            "Command palette"
        } else {
            &node.label
        })
    )
}

fn render_refresh_indicator(node: &Node) -> String {
    let label = if node.label.trim().is_empty() {
        "Refreshing…".to_string()
    } else {
        escape_html(&node.label)
    };
    format!(
        r#"<div class="trel-refresh" role="status" aria-live="polite" data-node="{id}"><span class="spinner spinner--sm" aria-hidden="true"></span><span>{label}</span></div>"#,
        id = escape_html(&node.id)
    )
}

fn render_app_bar(node: &Node) -> String {
    let actions: String = node.children.iter().map(render_component).collect();
    let actions_html = if actions.is_empty() {
        String::new()
    } else {
        format!(r#"<div class="trel-appbar-actions">{actions}</div>"#)
    };
    format!(
        r#"<header class="trel-appbar" role="banner"{aria} data-node="{id}"><div class="trel-appbar-title">{label}</div>{actions_html}</header>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id),
        label = escape_html(&node.label)
    )
}

fn render_nav_item(child: &Node) -> String {
    let selected = child.state.selected;
    let class = if selected {
        "trel-nav-item is-selected"
    } else {
        "trel-nav-item"
    };
    let current = if selected {
        r#" aria-current="page""#
    } else {
        ""
    };
    let icon = child
        .value
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(|name| {
            format!(
                r#"<span class="trel-nav-icon" aria-hidden="true">{}</span>"#,
                icon_svg(name, 18)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<button class="{class}" type="button" data-node="{id}"{current}{disabled}>{icon}<span>{label}</span></button>"#,
        id = escape_html(&child.id),
        disabled = control_disabled(child),
        label = escape_html(&child.label)
    )
}

fn render_navigation_bar(node: &Node, vertical: bool) -> String {
    let items: String = node.children.iter().map(render_nav_item).collect();
    let class = if vertical {
        "trel-navrail"
    } else {
        "trel-navbar"
    };
    format!(
        r#"<nav class="{class}" role="navigation"{aria} data-node="{id}">{items}</nav>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_navigation_drawer(node: &Node) -> String {
    let title = if node.label.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<div class="trel-navdrawer-title">{}</div>"#,
            escape_html(&node.label)
        )
    };
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<nav class="trel-navdrawer" role="navigation"{aria} data-node="{id}">{title}{body}</nav>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

fn render_scaffold(node: &Node) -> String {
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-scaffold" data-node="{id}">{body}</div>"#,
        id = escape_html(&node.id)
    )
}

fn render_map(node: &Node) -> String {
    let coords = node
        .value
        .as_ref()
        .filter(|text| !text.is_empty())
        .map(|text| {
            format!(
                r#"<span class="trel-map-coords">{}</span>"#,
                escape_html(text)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="trel-map" role="img"{aria} data-node="{id}"><span class="trel-map-pin" aria-hidden="true">{pin}</span><span class="trel-map-label">{label}</span>{coords}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id),
        pin = icon_svg("location", 22),
        label = escape_html(&node.label)
    )
}

fn render_web_view(node: &Node) -> String {
    let title = if node.label.trim().is_empty() {
        "Embedded view".to_string()
    } else {
        escape_html(&node.label)
    };
    match node.value.as_deref().and_then(safe_frame_src) {
        Some(src) => format!(
            r#"<div class="trel-webview" data-node="{id}"><iframe src="{}" title="{title}" loading="lazy" referrerpolicy="no-referrer" sandbox="allow-scripts allow-forms allow-popups"></iframe></div>"#,
            escape_html(src),
            id = escape_html(&node.id)
        ),
        None => format!(
            r#"<div class="trel-webview trel-webview--fallback" data-node="{id}"><span>{title}</span><span class="trel-media-note">Blocked or missing URL</span></div>"#,
            id = escape_html(&node.id)
        ),
    }
}

fn render_video(node: &Node) -> String {
    let label = if node.label.trim().is_empty() {
        "Video".to_string()
    } else {
        escape_html(&node.label)
    };
    match node.value.as_deref().and_then(safe_media_src) {
        Some(src) => format!(
            r#"<video class="trel-video" controls preload="metadata" data-node="{id}" src="{}" aria-label="{label}">{label}</video>"#,
            escape_html(src),
            id = escape_html(&node.id)
        ),
        None => format!(
            r#"<div class="trel-video trel-video--fallback" data-node="{id}"><span>{label}</span><span class="trel-media-note">Blocked or missing media URL</span></div>"#,
            id = escape_html(&node.id)
        ),
    }
}

fn render_canvas(node: &Node) -> String {
    let tokens = desc_tokens(node);
    let width = token_num(&tokens, "w").unwrap_or(240).clamp(16, 1920);
    let height = token_num(&tokens, "h").unwrap_or(140).clamp(16, 1080);
    let label = if node.label.trim().is_empty() {
        "Canvas".to_string()
    } else {
        escape_html(&node.label)
    };
    format!(
        r#"<canvas class="trel-canvas" width="{width}" height="{height}" role="img" aria-label="{label}" data-node="{id}">{label}</canvas>"#,
        id = escape_html(&node.id)
    )
}

fn render_context_menu(node: &Node) -> String {
    render_popup_menu(node).replacen(
        r#"class="trel-menu""#,
        r#"class="trel-menu trel-menu--context""#,
        1,
    )
}

/// Renders a single semantic node as a standalone component (used for cards, galleries and
/// any role that is not part of the fixed window/screen/table/dialog layout).
fn render_component(node: &Node) -> String {
    match node.role {
        Role::Button => render_button(node, false),
        Role::IconButton => render_icon_button(node),
        Role::Switch => render_switch_choice(node),
        Role::Checkbox => render_checkbox_choice(node),
        Role::Radio => render_radio_choice(node),
        Role::Tag => render_tag(node),
        Role::TextInput => render_text_field(node),
        Role::Textarea => render_textarea_field(node),
        Role::Combobox => render_dialog_select(node),
        Role::Spinner => render_spinner(node),
        Role::Skeleton => render_skeleton(node),
        Role::Progress => render_progress(node),
        Role::Avatar => render_avatar(node),
        Role::Banner => render_banner(node),
        Role::Tooltip => render_tooltip(node),
        Role::Scrollbar => render_scrollbar(node),
        Role::Empty => render_empty(node),
        Role::Drawer => render_drawer(node),
        Role::Separator => render_separator(node),
        Role::Stack => render_stack(node),
        Role::Positioned => render_positioned(node),
        Role::Grid => render_grid(node),
        Role::Wrap => render_wrap(node),
        Role::Padding => render_padding(node),
        Role::Spacer => render_spacer(node),
        Role::Scroll => render_scroll(node),
        Role::Icon => render_icon(node),
        Role::Image => render_image(node),
        Role::Badge => render_badge(node),
        Role::Slider => render_slider(node),
        Role::NumberInput => render_number_input(node),
        Role::Search => render_search(node),
        Role::MultiSelect => render_multi_select(node),
        Role::SegmentedButton => render_segmented_button(node),
        Role::DatePicker => render_date_picker(node),
        Role::TimePicker => render_time_picker(node),
        Role::PopupMenu => render_popup_menu(node),
        Role::BottomSheet => render_bottom_sheet(node),
        Role::LoadingOverlay => render_loading_overlay(node),
        Role::ConfirmDialog => render_confirm_dialog(node),
        Role::Form => render_form(node),
        Role::FormField => render_form_field(node),
        Role::Pagination => render_pagination(node),
        Role::ExpansionTile => render_expansion_tile(node),
        Role::Breadcrumb => render_breadcrumb(node),
        Role::TreeView => render_tree_view(node),
        Role::Stepper => render_stepper(node),
        Role::Chip => render_chip(node),
        Role::Upload => render_upload(node),
        Role::ColorPicker => render_color_picker(node),
        Role::Rating => render_rating(node),
        Role::TagInput => render_tag_input(node),
        Role::MaskedInput => render_masked_input(node),
        Role::OtpInput => render_otp_input(node),
        Role::Timeline => render_timeline(node),
        Role::Carousel => render_carousel(node),
        Role::Calendar => render_date_picker(node),
        Role::Statistic => render_statistic(node),
        Role::Chart => render_chart(node),
        Role::Heatmap => render_heatmap(node),
        Role::CodeViewer => render_code_viewer(node),
        Role::RichText => format!(
            r#"<div class="trel-richtext" data-node="{}">{}</div>"#,
            escape_html(&node.id),
            render_markdown_block(node)
        ),
        Role::TabPanel => render_tab_panel(node),
        Role::Popover => render_popover(node, false),
        Role::HoverCard => render_popover(node, true),
        Role::CommandPalette => render_command_palette(node),
        Role::ContextMenu => render_context_menu(node),
        Role::RefreshIndicator => render_refresh_indicator(node),
        Role::AppBar => render_app_bar(node),
        Role::NavigationBar => render_navigation_bar(node, false),
        Role::NavigationRail => render_navigation_bar(node, true),
        Role::NavigationDrawer => render_navigation_drawer(node),
        Role::Scaffold => render_scaffold(node),
        Role::Map => render_map(node),
        Role::WebView => render_web_view(node),
        Role::Video => render_video(node),
        Role::Canvas => render_canvas(node),
        Role::TabList => render_tab_list(node),
        Role::Tab => render_tab(node),
        Role::Card => render_card(node),
        Role::Toolbar => render_toolbar(node),
        Role::List => render_list(node),
        Role::ListItem => render_list_item(node),
        Role::Row => format!(
            r#"<div class="g-row">{}</div>"#,
            node.children
                .iter()
                .map(render_component)
                .collect::<String>()
        ),
        Role::Heading => format!(
            r#"<h3 class="group-title">{}</h3>"#,
            escape_html(&node.label)
        ),
        Role::Text => render_text_node(node),
        Role::Status => format!(
            r#"<div class="inline-status"><span class="empty-mark" aria-hidden="true"></span>{}</div>"#,
            escape_html(&node.label)
        ),
        Role::Table => format!(r#"<div class="table-scroll">{}</div>"#, render_table(node)),
        Role::Toast => render_toast(node),
        Role::Dialog => render_dialog(node),
        _ => render_generic(node),
    }
}

fn render_generic(node: &Node) -> String {
    let mut out = format!(
        r#"<span class="gen-node" data-role="{}">{}"#,
        node.role.as_str(),
        escape_html(&node.label)
    );
    if let Some(value) = &node.value {
        if !value.is_empty() {
            let _ = write!(out, ": {}", escape_html(value));
        }
    }
    out.push_str("</span>");
    out
}

/// Renders the body of a free-form screen (no toolbar/table layout): every direct child
/// becomes a component, so galleries and custom screens compose naturally.
fn render_screen_body(screen: &Node) -> String {
    screen
        .children
        .iter()
        .filter(|c| {
            !matches!(
                c.role,
                Role::Heading
                    | Role::Dialog
                    | Role::Drawer
                    | Role::Toast
                    | Role::BottomSheet
                    | Role::ConfirmDialog
            )
        })
        .map(render_component)
        .collect()
}

/// Renders a full, self-contained HTML document for the given semantic tree.
pub fn render_document(tree: &SemanticTree, options: &RenderOptions) -> String {
    let window = &tree.root;
    let screen = window.children.iter().find(|c| c.role == Role::Screen);
    let dialog = window
        .children
        .iter()
        .find(|c| c.role == Role::Dialog)
        .or_else(|| screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Dialog)));
    let heading = screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Heading));
    let title = heading
        .map(|h| h.label.clone())
        .unwrap_or_else(|| window.label.clone());
    let drawer = window
        .children
        .iter()
        .find(|c| c.role == Role::Drawer)
        .or_else(|| screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Drawer)));
    let bottom_sheet = window
        .children
        .iter()
        .find(|c| c.role == Role::BottomSheet)
        .or_else(|| screen.and_then(|s| s.children.iter().find(|c| c.role == Role::BottomSheet)));
    let confirm_dialog = window
        .children
        .iter()
        .find(|c| c.role == Role::ConfirmDialog)
        .or_else(|| screen.and_then(|s| s.children.iter().find(|c| c.role == Role::ConfirmDialog)));
    let toolbar = screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Toolbar));
    let table = screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Table));
    let mut toasts: Vec<&Node> = screen
        .map(|s| {
            s.children
                .iter()
                .filter(|c| c.role == Role::Toast)
                .collect()
        })
        .unwrap_or_default();
    toasts.extend(window.children.iter().filter(|c| c.role == Role::Toast));

    let (toolbar_html, table_html, stage_meta) = match table {
        Some(table) => {
            let rows = table
                .children
                .iter()
                .filter(|c| c.role == Role::Row)
                .count();
            let selected = table
                .children
                .iter()
                .filter(|c| c.role == Role::Row && c.state.selected)
                .count();
            let toolbar_html = toolbar.map(render_toolbar).unwrap_or_default();
            let table_html = render_table(table);
            let meta = format!(
                r#"<div class="stage-meta"><span>{rows} {rows_word} · {selected} selected</span><span>semantic tree → html</span></div>"#,
                rows_word = if rows == 1 { "row" } else { "rows" }
            );
            (toolbar_html, table_html, meta)
        }
        None => {
            let fallback = match screen {
                Some(screen) => render_screen_body(screen),
                None => render_screen_body(window),
            };
            (String::new(), fallback, String::new())
        }
    };

    let toast_html = if toasts.is_empty() {
        String::new()
    } else {
        format!(
            r#"<div class="toast-stack">{}</div>"#,
            toasts
                .iter()
                .map(|toast| render_toast(toast))
                .collect::<String>()
        )
    };
    let dialog_html = dialog.map(render_dialog).unwrap_or_default();
    let drawer_html = drawer.map(render_drawer).unwrap_or_default();
    let sheet_html = bottom_sheet.map(render_bottom_sheet).unwrap_or_default();
    let confirm_html = confirm_dialog
        .map(render_confirm_dialog)
        .unwrap_or_default();
    let fonts = "https://fonts.googleapis.com/css2?family=Geist:wght@400;500;600;700&family=Geist+Mono:wght@400;500&family=Noto+Sans+SC:wght@400;500;600;700&display=swap";

    let dark_theme = matches!(options.theme.as_deref(), Some("dark"));
    let rtl = matches!(options.direction.as_deref(), Some("rtl"));
    let lang = options.lang.as_deref().unwrap_or("en");
    let mut html = String::with_capacity(32 * 1024);
    let _ = writeln!(
        html,
        "<!DOCTYPE html>\n<html lang=\"{}\"{}>\n<head>\n<meta charset=\"utf-8\">",
        escape_html(lang),
        if rtl { " dir=\"rtl\"" } else { "" }
    );
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    html.push_str("<meta name=\"color-scheme\" content=\"light\">\n");
    if options.interactive {
        if let Some(token) = &options.preview_token {
            let _ = writeln!(
                html,
                "<meta name=\"trel-preview-token\" content=\"{}\">",
                escape_html(token)
            );
        }
    }
    let _ = writeln!(
        html,
        "<title>{} · Trel preview</title>",
        escape_html(&title)
    );
    let _ = writeln!(
        html,
        "<link rel=\"preconnect\" href=\"https://fonts.googleapis.com\">"
    );
    let _ = writeln!(
        html,
        "<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>"
    );
    let _ = writeln!(html, "<link rel=\"stylesheet\" href=\"{fonts}\">");
    html.push_str("<style>\n");
    html.push_str(&trel_theme::css_variables());
    html.push_str(&trel_theme::css_variables_dark());
    html.push_str(BASE_CSS);
    html.push_str("</style>\n</head>\n");
    let body_class = match (options.interactive, dark_theme) {
        (true, true) => "trel is-live trel--dark",
        (true, false) => "trel is-live",
        (false, true) => "trel trel--dark",
        (false, false) => "trel",
    };
    let _ = writeln!(html, "<body class=\"{body_class}\">");
    html.push_str("<main class=\"page\">\n");

    // Top bar
    let _ = writeln!(
        html,
        r#"<header class="topbar"><div class="brand"><span class="brand-mark" aria-hidden="true">T</span><span class="brand-name">TREL</span><span class="brand-sep" aria-hidden="true">/</span><span class="brand-page">{}</span></div><span class="pill pill--sm"><span class="dot dot--live" aria-hidden="true"></span>{}</span></header>"#,
        escape_html(&window.label),
        escape_html(&options.status)
    );

    // Hero
    html.push_str("<section class=\"hero zone\">\n");
    html.push_str("<span class=\"crosshair crosshair--l\" aria-hidden=\"true\">+</span><span class=\"crosshair crosshair--r\" aria-hidden=\"true\">+</span>\n");
    html.push_str("<div class=\"pill\"><span class=\"dot dot--live\" aria-hidden=\"true\"></span>Semantic tree · live preview</div>\n");
    let _ = writeln!(html, "<h1 class=\"display\">{}</h1>", escape_html(&title));
    let _ = writeln!(
        html,
        "<p class=\"lede\">{}</p>",
        escape_html(&options.subtitle)
    );
    html.push_str("<div class=\"hero-meta\"><span>Stable node IDs</span><span class=\"slash\">/</span><span>Origin on every node</span><span class=\"slash\">/</span><span>Deterministic session</span></div>\n");
    html.push_str("</section>\n");

    // Stage
    html.push_str("<section class=\"stage zone\">\n");
    html.push_str("<span class=\"crosshair crosshair--l\" aria-hidden=\"true\">+</span><span class=\"crosshair crosshair--r\" aria-hidden=\"true\">+</span>\n");
    if toolbar.is_some() || table.is_some() {
        html.push_str(&toolbar_html);
        html.push_str("<div class=\"table-scroll\">");
        html.push_str(&table_html);
        html.push_str("</div>\n");
        html.push_str(&stage_meta);
        html.push('\n');
    } else {
        html.push_str("<div class=\"fallback\">");
        html.push_str(&table_html);
        html.push_str("</div>\n");
    }
    html.push_str("</section>\n");

    // Footer
    html.push_str("<footer class=\"footer zone\">\n");
    html.push_str("<span class=\"crosshair crosshair--l\" aria-hidden=\"true\">+</span><span class=\"crosshair crosshair--r\" aria-hidden=\"true\">+</span>\n");
    let _ = writeln!(
        html,
        "<span>{}</span><span>{}</span>",
        escape_html(&options.footer_left),
        escape_html(&options.footer_right)
    );
    html.push_str("</footer>\n");
    html.push_str("</main>\n");

    if !toast_html.is_empty() {
        html.push_str(&toast_html);
        html.push('\n');
    }
    if !dialog_html.is_empty() {
        html.push_str(&dialog_html);
        html.push('\n');
    }
    if !drawer_html.is_empty() {
        html.push_str(&drawer_html);
        html.push('\n');
    }
    if !sheet_html.is_empty() {
        html.push_str(&sheet_html);
        html.push('\n');
    }
    if !confirm_html.is_empty() {
        html.push_str(&confirm_html);
        html.push('\n');
    }
    if options.interactive {
        html.push_str("<script>\n");
        html.push_str(INTERACTIVE_JS);
        html.push_str("</script>\n");
    }
    html.push_str("</body>\n</html>\n");
    html
}

const BASE_CSS: &str = r#"
*, *::before, *::after { box-sizing: border-box; }
html { -webkit-text-size-adjust: 100%; }
body {
  margin: 0;
  min-height: 100dvh;
  background: var(--bg-canvas);
  color: var(--ink-primary);
  font-family: var(--font-body);
  font-size: 15px;
  line-height: 1.5;
  -webkit-font-smoothing: antialiased;
  -moz-osx-font-smoothing: grayscale;
  text-rendering: optimizeLegibility;
}
button, input { font: inherit; color: inherit; }
button { -webkit-tap-highlight-color: transparent; }

.page {
  max-width: 1120px;
  min-height: 100dvh;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  background: var(--bg-canvas);
  border-inline: 1px solid var(--border-hairline);
}

/* ---- Top bar ------------------------------------------------------------------------ */
.topbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  min-height: 56px;
  padding: 0 22px;
  border-bottom: 1px solid var(--border-hairline);
}
.brand { display: flex; align-items: center; gap: 10px; min-width: 0; }
.brand-mark {
  width: 22px; height: 22px;
  border-radius: 6px;
  background: var(--ink-primary);
  color: var(--btn-ink);
  font-family: var(--font-mono);
  font-size: 11.5px;
  font-weight: 500;
  display: inline-grid;
  place-items: center;
  flex: none;
}
.brand-name {
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 500;
  letter-spacing: 0.12em;
  color: var(--ink-primary);
}
.brand-sep { color: var(--border-strong); font-family: var(--font-mono); }
.brand-page { font-size: 13px; color: var(--ink-secondary); letter-spacing: -0.005em; white-space: nowrap; }

/* ---- Pills & dots ------------------------------------------------------------------- */
.pill {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  width: fit-content;
  padding: 5px 11px 5px 10px;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: 999px;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-secondary);
  white-space: nowrap;
}
.pill--sm { padding: 4px 10px 4px 9px; font-size: 10.5px; }
.dot { width: 6px; height: 6px; border-radius: 50%; background: var(--ink-muted); flex: none; }
.dot--live { background: var(--accent-dot); box-shadow: 0 0 0 3px rgba(0, 112, 243, 0.12); }
.dot--ink { background: var(--ink-primary); }
.dot--slate { background: var(--ink-muted); }
.dot--low { background: transparent; border: 1px solid var(--border-strong); }

/* ---- Zones & architectural crosshairs ----------------------------------------------- */
.zone { position: relative; }
.zone + .zone { border-top: 1px solid var(--border-hairline); }
.crosshair {
  position: absolute;
  top: -9px;
  font-family: var(--font-mono);
  font-size: 13px;
  line-height: 16px;
  color: var(--border-strong);
  background: var(--bg-canvas);
  padding: 0 2px;
  user-select: none;
  pointer-events: none;
  z-index: 2;
}
.crosshair--l { left: -5px; }
.crosshair--r { left: auto; right: -5px; }

/* ---- Hero --------------------------------------------------------------------------- */
.hero { padding: 52px 48px 44px; }
.display {
  margin: 20px 0 18px;
  font-family: var(--font-display);
  font-weight: 600;
  font-size: clamp(2.25rem, 5.5vw, 4rem);
  line-height: 1.06;
  letter-spacing: -0.04em;
  color: var(--ink-primary);
}
.lede {
  margin: 0;
  max-width: 60ch;
  font-size: 16px;
  line-height: 1.7;
  letter-spacing: -0.005em;
  color: var(--ink-secondary);
}
.hero-meta {
  margin-top: 26px;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.slash { color: var(--border-strong); }

/* ---- Toolbar ------------------------------------------------------------------------ */
.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  padding: 22px 48px;
  background: var(--bg-canvas);
  border-bottom: 1px solid var(--border-hairline);
}
.toolbar-group { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
.toolbar-group--end { margin-left: auto; }

/* ---- Buttons (Primary / Secondary) -------------------------------------------------- */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 44px;
  padding: 0 18px;
  border-radius: var(--radius-md);
  border: 1px solid transparent;
  font-family: var(--font-body);
  font-size: 14px;
  font-weight: 500;
  line-height: 1;
  letter-spacing: -0.005em;
  white-space: nowrap;
  cursor: pointer;
  user-select: none;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease),
    color 150ms var(--ease), box-shadow 150ms var(--ease), transform 100ms var(--ease);
}
.btn--primary {
  background: var(--btn-bg);
  border-color: var(--btn-bg);
  color: var(--btn-ink);
}
.btn--primary:hover { background: var(--btn-hover); border-color: var(--btn-hover); }
.btn--primary:active { transform: translateY(1px); }
.btn--secondary {
  background: var(--bg-canvas);
  border-color: var(--border-hairline);
  color: var(--ink-primary);
  box-shadow: var(--shadow-whisper);
}
.btn--secondary:hover {
  background: var(--bg-hover);
  border-color: var(--border-strong);
}
.btn--secondary:active { transform: translateY(1px); }
.btn:focus-visible { outline: none; box-shadow: var(--focus-halo); border-color: var(--ink-primary); }
.btn:disabled { cursor: not-allowed; transform: none; box-shadow: none; }
.btn--primary:disabled { background: var(--border-strong); border-color: var(--border-strong); color: var(--bg-canvas); }
.btn--secondary:disabled { background: var(--bg-subtle); border-color: var(--border-hairline); color: var(--ink-muted); }
.btn.is-loading { pointer-events: none; }
.btn-spinner {
  width: 13px; height: 13px;
  margin-right: 8px;
  border-radius: 50%;
  border: 1.5px solid currentColor;
  border-top-color: transparent;
  opacity: 0.75;
  flex: none;
  animation: spin 700ms linear infinite;
}

.btn--sm { height: 32px; padding: 0 12px; font-size: 12.5px; border-radius: var(--radius-sm); }
.btn--sm.btn--secondary { color: var(--ink-secondary); }
.btn--sm.btn--secondary:hover { color: var(--ink-primary); }

/* ---- Inline select (toolbar filters) ------------------------------------------------ */
.select-inline {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 36px;
  padding: 0 10px 0 12px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  font-family: var(--font-body);
  font-size: 13px;
  color: var(--ink-primary);
  cursor: pointer;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), box-shadow 150ms var(--ease);
}
.select-inline:hover { background: var(--bg-hover); border-color: var(--border-strong); }
.select-inline:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.select-inline:disabled { cursor: not-allowed; color: var(--ink-muted); background: var(--bg-subtle); border-color: var(--border-hairline); }
.select-inline__label {
  font-family: var(--font-mono);
  font-size: 10.5px;
  font-weight: 500;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.select-inline__value { font-weight: 500; }
.select-inline svg { color: var(--ink-muted); flex: none; }

/* ---- Table -------------------------------------------------------------------------- */
.table-scroll { overflow-x: auto; }
.table { width: 100%; border-collapse: collapse; font-size: 14px; }
.table th {
  background: var(--bg-subtle);
  padding: 11px 20px;
  text-align: left;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-secondary);
  white-space: nowrap;
}
.table th + th, .table td + td { border-left: 1px solid var(--border-hairline); }
.table td {
  padding: 15px 20px;
  vertical-align: middle;
  border-bottom: 1px solid var(--border-hairline);
}
.table tbody tr:last-child td { border-bottom: 0; }
.th-btn {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 0;
  border: 0;
  background: none;
  font: inherit;
  letter-spacing: inherit;
  text-transform: inherit;
  color: inherit;
  cursor: pointer;
  transition: color 150ms var(--ease);
}
.th-btn:hover { color: var(--ink-primary); }
.th-btn:focus-visible { outline: none; color: var(--ink-primary); box-shadow: 0 0 0 2px rgba(23, 23, 23, 0.18); border-radius: 3px; }
.th-btn:disabled { cursor: default; }
.sort { flex: none; }
.sort path { fill: var(--border-strong); transition: fill 150ms var(--ease); }
.sort path.is-active { fill: var(--ink-primary); }
.th-btn:hover .sort path { fill: var(--ink-muted); }
.th-btn:hover .sort path.is-active { fill: var(--ink-primary); }

td.col-check { width: 58px; padding-right: 10px; }
th.col-check { width: 58px; }
td.col-text { min-width: 220px; }
td.col-badge, th.col-badge { width: 150px; white-space: nowrap; }
td.col-mono, th.col-mono { width: 150px; white-space: nowrap; }
td.col-action, th.col-action { width: 1%; text-align: right; white-space: nowrap; }

.row { transition: background-color 150ms var(--ease); }
.row td { transition: background-color 150ms var(--ease); }
.row:hover td { background: var(--bg-hover); }
.row.is-selected td { background: var(--bg-subtle); }
.row.is-selected:hover td { background: var(--bg-hover); }
.row.is-selected td:first-child { box-shadow: inset 2px 0 0 var(--ink-primary); }

.cell-title {
  display: inline-block;
  max-width: 52ch;
  font-size: 14.5px;
  letter-spacing: -0.008em;
  color: var(--ink-primary);
  overflow-wrap: anywhere;
}
.cell-title[data-editable="true"] { cursor: text; }
.cell-mono {
  font-family: var(--font-mono);
  font-size: 12.5px;
  font-variant-numeric: tabular-nums;
  letter-spacing: 0.01em;
  color: var(--ink-secondary);
}
.cell-mono.is-empty { color: var(--ink-muted); }
.cell-mono[data-editable="true"] { cursor: text; }
.row:hover .cell-title[data-editable="true"],
.row:hover .cell-mono[data-editable="true"] {
  text-decoration: underline;
  text-decoration-color: var(--border-strong);
  text-underline-offset: 4px;
}

/* ---- Checkbox ----------------------------------------------------------------------- */
.checkbox {
  width: 20px;
  height: 20px;
  padding: 0;
  display: inline-grid;
  place-items: center;
  vertical-align: middle;
  background: var(--bg-canvas);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  color: var(--btn-ink);
  cursor: pointer;
  line-height: 0;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), box-shadow 150ms var(--ease), transform 100ms var(--ease);
}
.checkbox:hover { border-color: var(--ink-primary); }
.checkbox:active { transform: translateY(1px); }
.checkbox:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.checkbox.is-checked { background: var(--ink-primary); border-color: var(--ink-primary); }
.checkbox.is-checked:hover { background: var(--btn-hover); border-color: var(--btn-hover); }
.checkbox:disabled { cursor: not-allowed; opacity: 0.45; transform: none; }

/* ---- Badge (inline enum cells) ------------------------------------------------------ */
.badge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 26px;
  padding: 0 10px;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  font-family: var(--font-mono);
  font-size: 11.5px;
  letter-spacing: 0.02em;
  color: var(--ink-primary);
  white-space: nowrap;
}
.badge .dot { width: 6px; height: 6px; }

/* ---- Empty state & stage meta ------------------------------------------------------- */
.empty-row td { padding: 56px 20px !important; text-align: center; border-bottom: 0; }
.empty { display: inline-flex; align-items: center; gap: 9px; font-family: var(--font-mono); font-size: 11.5px; letter-spacing: 0.07em; text-transform: uppercase; color: var(--ink-muted); }
.empty-mark { width: 6px; height: 6px; border-radius: 1px; background: var(--border-strong); flex: none; }
.stage-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 16px;
  padding: 12px 20px;
  border-top: 1px solid var(--border-hairline);
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

/* ---- Footer ------------------------------------------------------------------------- */
.footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 16px;
  margin-top: auto;
  padding: 15px 48px;
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

/* ---- Toast -------------------------------------------------------------------------- */
.toast-stack {
  position: fixed;
  left: 50%;
  bottom: 28px;
  transform: translateX(-50%);
  z-index: 60;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  max-width: calc(100vw - 32px);
}
.toast {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 16px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-whisper), 0 8px 24px rgba(23, 23, 23, 0.06);
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--ink-primary);
  white-space: nowrap;
}
.toast .btn {
  height: 28px;
  padding: 0 10px;
  font-size: 12px;
  box-shadow: none;
}
.toast-hint {
  margin-left: 4px;
  padding-left: 10px;
  border-left: 1px solid var(--border-hairline);
  font-size: 10px;
  letter-spacing: 0.07em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

/* ---- Dialog ------------------------------------------------------------------------- */
.dialog-scrim {
  position: fixed;
  inset: 0;
  z-index: 40;
  background: rgba(23, 23, 23, 0.32);
  -webkit-backdrop-filter: blur(2px);
  backdrop-filter: blur(2px);
}
.dialog-wrap {
  position: fixed;
  inset: 0;
  z-index: 50;
  display: grid;
  place-items: center;
  padding: 24px;
  overflow-y: auto;
}
.dialog {
  width: min(540px, 100%);
  padding: 30px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-dialog);
}
.dialog-eyebrow {
  display: flex;
  align-items: center;
  gap: 8px;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.square-mark { width: 6px; height: 6px; border-radius: 1px; background: var(--ink-primary); flex: none; }
.dialog-title {
  margin: 12px 0 0;
  font-family: var(--font-display);
  font-weight: 600;
  font-size: 28px;
  line-height: 1.12;
  letter-spacing: -0.035em;
  color: var(--ink-primary);
}
.dialog-body { margin: 26px 0 28px; display: flex; flex-direction: column; gap: 18px; }
.field { display: flex; flex-direction: column; gap: 7px; }
.field-row { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }
.field-label { font-size: 13px; font-weight: 500; letter-spacing: -0.005em; color: var(--ink-primary); }
.req { color: var(--ink-muted); margin-left: 3px; }
.field-hint {
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.input, .textarea, .select {
  width: 100%;
  height: 44px;
  padding: 0 12px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  font-family: var(--font-body);
  font-size: 15px;
  color: var(--ink-primary);
  transition: border-color 150ms var(--ease), box-shadow 150ms var(--ease), background-color 150ms var(--ease);
}
.input::placeholder, .textarea::placeholder { color: var(--ink-muted); }
.textarea {
  height: auto;
  min-height: 108px;
  padding: 11px 12px;
  line-height: 1.6;
  resize: vertical;
  display: block;
}
.select { display: flex; align-items: center; justify-content: space-between; gap: 10px; text-align: left; cursor: pointer; }
.select svg { color: var(--ink-muted); flex: none; }
.input:hover, .textarea:hover, .select:hover { border-color: var(--border-strong); }
.input:focus, .textarea:focus, .select:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.input.is-invalid, .textarea.is-invalid, .select.is-invalid { border-color: var(--ink-primary); box-shadow: 0 0 0 1px var(--ink-primary); }
.field-error {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
  font-weight: 500;
  letter-spacing: -0.005em;
  color: var(--ink-primary);
}
.err-mark { width: 6px; height: 6px; border-radius: 1px; background: var(--ink-primary); flex: none; }
.dialog-foot { display: flex; justify-content: flex-end; gap: 10px; }

.fallback {
  padding: 36px 48px 44px;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 20px;
  align-items: start;
}
.gen-node { font-size: 14px; color: var(--ink-primary); }

/* ---- Live interactive preview ------------------------------------------------------- */
.is-live .row { cursor: pointer; }
.is-live .badge[data-node] { cursor: pointer; }
.is-live .toast { cursor: pointer; }
.inline-edit {
  width: 100%;
  min-width: 120px;
  height: 32px;
  padding: 0 9px;
  background: var(--bg-canvas);
  border: 1px solid var(--ink-primary);
  border-radius: var(--radius-sm);
  box-shadow: var(--focus-halo);
  font-family: var(--font-body);
  font-size: 13.5px;
  color: var(--ink-primary);
  outline: none;
}
.live-error {
  position: fixed;
  left: 50%;
  bottom: 84px;
  transform: translateX(-50%);
  z-index: 70;
  max-width: min(520px, calc(100vw - 32px));
  padding: 10px 14px;
  background: var(--ink-primary);
  color: var(--btn-ink);
  border-radius: var(--radius-md);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.5;
  box-shadow: 0 8px 24px rgba(23, 23, 23, 0.16);
}

/* ---- Switch / Radio / standalone Checkbox ------------------------------------------- */
.choice { display: flex; align-items: flex-start; gap: 11px; min-width: 0; }
.choice--switch { align-items: center; justify-content: space-between; gap: 16px; }
.choice-main { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.choice-label { font-size: 14px; font-weight: 500; letter-spacing: -0.005em; color: var(--ink-primary); }
.choice-desc { font-size: 12.5px; line-height: 1.55; color: var(--ink-secondary); }

.switch {
  position: relative;
  width: 40px;
  height: 24px;
  padding: 0;
  flex: none;
  background: var(--bg-hover);
  border: 1px solid var(--border-strong);
  border-radius: 999px;
  cursor: pointer;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), box-shadow 150ms var(--ease);
}
.switch-knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--bg-canvas);
  border: 1px solid var(--border-strong);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);
  transition: transform 180ms var(--ease), border-color 150ms var(--ease);
}
.switch:hover { border-color: var(--ink-primary); }
.switch:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.switch.is-on { background: var(--ink-primary); border-color: var(--ink-primary); }
.switch.is-on .switch-knob { transform: translateX(16px); border-color: var(--ink-primary); }
.switch:disabled { cursor: not-allowed; opacity: 0.45; }

.radio {
  width: 20px;
  height: 20px;
  padding: 0;
  flex: none;
  display: inline-grid;
  place-items: center;
  background: var(--bg-canvas);
  border: 1px solid var(--border-strong);
  border-radius: 50%;
  cursor: pointer;
  transition: border-color 150ms var(--ease), box-shadow 150ms var(--ease), background-color 150ms var(--ease);
}
.radio:hover { border-color: var(--ink-primary); }
.radio:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.radio-dot { width: 8px; height: 8px; border-radius: 50%; background: transparent; transition: background-color 150ms var(--ease), transform 150ms var(--ease); transform: scale(0.4); }
.radio.is-checked { border-color: var(--ink-primary); }
.radio.is-checked .radio-dot { background: var(--ink-primary); transform: scale(1); }
.radio:disabled { cursor: not-allowed; opacity: 0.45; }

/* ---- Tag ---------------------------------------------------------------------------- */
.tag {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 26px;
  padding: 0 10px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: 999px;
  font-family: var(--font-mono);
  font-size: 11.5px;
  letter-spacing: 0.01em;
  color: var(--ink-secondary);
  white-space: nowrap;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), color 150ms var(--ease);
}
.tag:hover { border-color: var(--border-strong); color: var(--ink-primary); }
.tag .dot { width: 6px; height: 6px; }
.tag.is-selected { background: var(--ink-primary); border-color: var(--ink-primary); color: var(--btn-ink); }
.tag.is-selected .dot { background: var(--btn-ink); box-shadow: none; border-color: var(--btn-ink); }
.tag.is-selected .dot--low { background: transparent; border-color: var(--btn-ink); }

/* ---- Progress ----------------------------------------------------------------------- */
.progress-field { display: flex; flex-direction: column; gap: 8px; }
.progress-value {
  font-family: var(--font-mono);
  font-size: 11px;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-muted);
  font-variant-numeric: tabular-nums;
}
.progress { height: 6px; border-radius: 999px; background: var(--bg-hover); overflow: hidden; }
.progress-bar { height: 100%; border-radius: 999px; background: var(--ink-primary); }
.progress.is-indeterminate .progress-bar { width: 35%; animation: indeterminate 1.3s var(--ease) infinite; }

/* ---- Spinner / Skeleton / Avatar ---------------------------------------------------- */
.spinner {
  width: 18px;
  height: 18px;
  flex: none;
  display: inline-block;
  vertical-align: middle;
  border-radius: 50%;
  border: 1.6px solid var(--border-hairline);
  border-top-color: var(--ink-primary);
  animation: spin 800ms linear infinite;
}
.spinner--sm { width: 14px; height: 14px; border-width: 1.4px; }
.spinner--lg { width: 26px; height: 26px; border-width: 2px; }

.skeleton {
  display: inline-block;
  height: 10px;
  border-radius: var(--radius-sm);
  background: linear-gradient(90deg, var(--bg-hover) 25%, var(--bg-subtle) 37%, var(--bg-hover) 63%);
  background-size: 400% 100%;
  animation: shimmer 1.4s ease infinite;
  vertical-align: middle;
  flex: none;
}
.skeleton--title { height: 18px; }
.skeleton--circle { width: 36px; height: 36px; border-radius: 50%; }
.skeleton--pill { height: 26px; border-radius: 999px; }
.skeleton--block { height: 64px; width: 100%; border-radius: var(--radius-md); }

.avatar {
  width: 34px;
  height: 34px;
  flex: none;
  display: inline-grid;
  place-items: center;
  border-radius: 50%;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  font-family: var(--font-mono);
  font-size: 11.5px;
  font-weight: 500;
  letter-spacing: 0.02em;
  color: var(--ink-primary);
}
.avatar--sm { width: 26px; height: 26px; font-size: 10px; }
.avatar--lg { width: 44px; height: 44px; font-size: 13px; }

/* ---- Banner ------------------------------------------------------------------------- */
.banner {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 14px 16px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-whisper);
}
.banner-mark { width: 6px; height: 6px; margin-top: 6px; border-radius: 1px; background: var(--ink-primary); flex: none; }
.banner-body { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
.banner-title { font-size: 13.5px; font-weight: 500; letter-spacing: -0.005em; color: var(--ink-primary); }
.banner-text { margin: 0; font-size: 13px; line-height: 1.6; color: var(--ink-secondary); }
.banner--inverse { background: var(--ink-primary); border-color: var(--ink-primary); }
.banner--inverse .banner-mark { background: var(--btn-ink); }
.banner--inverse .banner-title { color: var(--btn-ink); }
.banner--inverse .banner-text { color: rgba(255, 255, 255, 0.72); }
.banner.is-busy { align-items: flex-start; }
.banner-spinner { width: 14px; height: 14px; margin-top: 2px; border-color: rgba(23, 23, 23, 0.16); border-top-color: var(--ink-primary); }
.banner--inverse .banner-spinner { border-color: rgba(255, 255, 255, 0.24); border-top-color: #fff; }

/* ---- Icon button -------------------------------------------------------------------- */
.icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  padding: 0;
  flex: none;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  color: var(--ink-primary);
  box-shadow: var(--shadow-whisper);
  cursor: pointer;
  transition: background-color 150ms var(--ease), border-color 150ms var(--ease), color 150ms var(--ease), box-shadow 150ms var(--ease), transform 100ms var(--ease);
}
.icon-btn:hover { background: var(--bg-hover); border-color: var(--border-strong); }
.icon-btn:active { transform: translateY(1px); }
.icon-btn:focus-visible { outline: none; border-color: var(--ink-primary); box-shadow: var(--focus-halo); }
.icon-btn--primary { background: var(--btn-bg); border-color: var(--btn-bg); color: var(--btn-ink); }
.icon-btn--primary:hover { background: var(--btn-hover); border-color: var(--btn-hover); color: var(--btn-ink); }
.icon-btn--ghost { background: transparent; border-color: transparent; box-shadow: none; color: var(--ink-secondary); }
.icon-btn--ghost:hover { background: var(--bg-hover); border-color: transparent; color: var(--ink-primary); }
.icon-btn--sm { width: 28px; height: 28px; border-radius: var(--radius-sm); }
.icon-btn--lg { width: 44px; height: 44px; }
.icon-btn:disabled { cursor: not-allowed; transform: none; box-shadow: none; background: var(--bg-subtle); border-color: var(--border-hairline); color: var(--ink-muted); }
.icon-btn.is-loading { pointer-events: none; }
.icon-btn-spinner { margin-right: 0; width: 14px; height: 14px; }

/* ---- Tooltip ------------------------------------------------------------------------ */
.tip-anchor { position: relative; display: inline-flex; }
.tip-bubble {
  display: inline-block;
  max-width: 260px;
  padding: 6px 9px;
  background: var(--ink-primary);
  color: var(--btn-ink);
  border-radius: var(--radius-sm);
  font-family: var(--font-body);
  font-size: 12px;
  font-weight: 500;
  line-height: 1.35;
  letter-spacing: -0.005em;
  white-space: nowrap;
  box-shadow: 0 4px 12px rgba(23, 23, 23, 0.16);
}
.tip-bubble::after {
  content: "";
  position: absolute;
  width: 7px;
  height: 7px;
  background: inherit;
  border-radius: 1px;
  transform: rotate(45deg);
}
.tip-bubble--top::after { left: 50%; bottom: -3px; margin-left: -3.5px; }
.tip-bubble--bottom::after { left: 50%; top: -3px; margin-left: -3.5px; }
.tip-bubble--left::after { top: 50%; right: -3px; margin-top: -3.5px; }
.tip-bubble--right::after { top: 50%; left: -3px; margin-top: -3.5px; }
.tip-specimen { display: inline-flex; padding: 9px 3px; }
.tip-bubble--static { white-space: normal; max-width: 220px; }
.tip-anchor > .tip-bubble {
  position: absolute;
  z-index: 35;
  opacity: 0;
  visibility: hidden;
  pointer-events: none;
  transition: opacity 150ms var(--ease), transform 150ms var(--ease);
}
.tip-anchor:hover > .tip-bubble,
.tip-anchor:focus-within > .tip-bubble { opacity: 1; visibility: visible; }
.tip-anchor > .tip-bubble--top { bottom: calc(100% + 9px); left: 50%; transform: translate(-50%, 2px); }
.tip-anchor:hover > .tip-bubble--top,
.tip-anchor:focus-within > .tip-bubble--top { transform: translate(-50%, 0); }
.tip-anchor > .tip-bubble--bottom { top: calc(100% + 9px); left: 50%; transform: translate(-50%, -2px); }
.tip-anchor:hover > .tip-bubble--bottom,
.tip-anchor:focus-within > .tip-bubble--bottom { transform: translate(-50%, 0); }
.tip-anchor > .tip-bubble--left { right: calc(100% + 9px); top: 50%; transform: translate(2px, -50%); }
.tip-anchor:hover > .tip-bubble--left,
.tip-anchor:focus-within > .tip-bubble--left { transform: translate(0, -50%); }
.tip-anchor > .tip-bubble--right { left: calc(100% + 9px); top: 50%; transform: translate(-2px, -50%); }
.tip-anchor:hover > .tip-bubble--right,
.tip-anchor:focus-within > .tip-bubble--right { transform: translate(0, -50%); }

/* ---- Scrollbar ---------------------------------------------------------------------- */
.scrollbar {
  position: relative;
  flex: none;
  background: var(--bg-hover);
  border-radius: 999px;
  overflow: hidden;
}
.scrollbar--v { width: 8px; height: 144px; }
.scrollbar--h { width: 100%; min-width: 180px; height: 8px; }
.scrollbar-thumb {
  position: absolute;
  background: var(--border-strong);
  border-radius: 999px;
  transition: background-color 150ms var(--ease);
}
.scrollbar-thumb--v { width: 100%; height: 36%; }
.scrollbar-thumb--h { height: 100%; width: 36%; }
.scrollbar:hover .scrollbar-thumb { background: var(--ink-muted); }
.table-scroll::-webkit-scrollbar, .drawer-body::-webkit-scrollbar, .dialog-wrap::-webkit-scrollbar { width: 8px; height: 8px; }
.table-scroll::-webkit-scrollbar-thumb, .drawer-body::-webkit-scrollbar-thumb, .dialog-wrap::-webkit-scrollbar-thumb { background: var(--border-strong); border-radius: 999px; }
.table-scroll::-webkit-scrollbar-track, .drawer-body::-webkit-scrollbar-track, .dialog-wrap::-webkit-scrollbar-track { background: transparent; }

/* ---- Empty state -------------------------------------------------------------------- */
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 34px 24px;
  text-align: center;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
}
.empty-art {
  width: 40px;
  height: 40px;
  margin-bottom: 8px;
  display: inline-grid;
  place-items: center;
  border-radius: 50%;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  color: var(--ink-secondary);
}
.empty-title { font-size: 14.5px; font-weight: 500; letter-spacing: -0.008em; color: var(--ink-primary); }
.empty-desc { margin: 0; max-width: 38ch; font-size: 13px; line-height: 1.6; color: var(--ink-secondary); }
.empty-actions { margin-top: 12px; display: flex; flex-wrap: wrap; justify-content: center; gap: 10px; }

/* ---- Drawer ------------------------------------------------------------------------- */
.drawer-scrim {
  position: fixed;
  inset: 0;
  z-index: 42;
  background: rgba(23, 23, 23, 0.32);
  -webkit-backdrop-filter: blur(2px);
  backdrop-filter: blur(2px);
}
.drawer-wrap {
  position: fixed;
  inset: 0;
  z-index: 44;
  display: flex;
  justify-content: flex-end;
}
.drawer-wrap--left { justify-content: flex-start; }
.drawer {
  width: min(420px, 100vw);
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--bg-canvas);
  border-left: 1px solid var(--border-hairline);
  box-shadow: -16px 0 40px rgba(23, 23, 23, 0.08);
}
.drawer-wrap--left .drawer { border-left: 0; border-right: 1px solid var(--border-hairline); box-shadow: 16px 0 40px rgba(23, 23, 23, 0.08); }
.drawer-head {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 26px 26px 20px;
  border-bottom: 1px solid var(--border-hairline);
}
.drawer-eyebrow {
  display: flex;
  align-items: center;
  gap: 8px;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.drawer-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 24px;
  font-weight: 600;
  line-height: 1.12;
  letter-spacing: -0.035em;
  color: var(--ink-primary);
}
.drawer-body {
  flex: 1;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 18px;
  padding: 22px 26px 28px;
}

/* ---- Tabs --------------------------------------------------------------------------- */
.tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 2px;
  border-bottom: 1px solid var(--border-hairline);
}
.tab {
  height: 40px;
  padding: 0 14px;
  margin-bottom: -1px;
  background: none;
  border: 0;
  border-bottom: 2px solid transparent;
  font-family: var(--font-body);
  font-size: 13.5px;
  font-weight: 500;
  letter-spacing: -0.005em;
  color: var(--ink-secondary);
  cursor: pointer;
  transition: color 150ms var(--ease), border-color 150ms var(--ease), box-shadow 150ms var(--ease);
}
.tab:hover { color: var(--ink-primary); }
.tab:focus-visible { outline: none; color: var(--ink-primary); box-shadow: var(--focus-halo); border-radius: 4px 4px 0 0; }
.tab.is-selected { color: var(--ink-primary); border-bottom-color: var(--ink-primary); }
.tab:disabled { color: var(--ink-muted); cursor: not-allowed; opacity: 0.6; }

/* ---- Card & generic containers (galleries) ------------------------------------------ */
.card {
  min-width: 0;
  padding: 22px 24px 24px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-whisper);
}
.card--wide { grid-column: 1 / -1; }
.card-title {
  margin: 0 0 18px;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--ink-secondary);
}
.card-body { display: flex; flex-direction: column; gap: 18px; min-width: 0; }
.g-row { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; min-width: 0; }
.g-row > .btn { flex: none; }
.g-row > .field { flex: 1 1 220px; min-width: 0; }
.stack { display: flex; flex-direction: column; gap: 14px; min-width: 0; }
.stack-item { min-width: 0; }
.group-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 15px;
  font-weight: 600;
  letter-spacing: -0.02em;
  color: var(--ink-primary);
}
.body-text { margin: 0; font-size: 13.5px; line-height: 1.65; color: var(--ink-secondary); }
.separator { border: 0; border-top: 1px solid var(--border-hairline); margin: 2px 0; }
.separator--v {
  display: inline-block;
  width: 1px;
  height: 1.1em;
  border: 0;
  border-left: 1px solid var(--border-hairline);
  margin: 0 2px;
  vertical-align: middle;
}

/* ---- Layout primitives -------------------------------------------------------------- */
.trel-stack { position: relative; display: grid; min-width: 0; }
.trel-stack > * { grid-area: 1 / 1; }
.trel-positioned { min-width: 0; max-width: 100%; }
.trel-grid { display: grid; min-width: 0; }
.trel-grid > * { min-width: 0; }
.trel-wrap { display: flex; flex-wrap: wrap; min-width: 0; }
.trel-padding { min-width: 0; }
.trel-spacer { flex: 1 1 auto; min-width: 0; min-height: 0; }
.trel-scroll {
  min-width: 0;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-width: thin;
  scrollbar-color: var(--border-strong) transparent;
  padding-right: 4px;
}
.trel-scroll--v { display: flex; flex-direction: column; gap: 12px; }
.trel-scroll--h {
  display: flex;
  gap: 12px;
  align-items: center;
  overflow-x: auto;
  overflow-y: hidden;
  padding-bottom: 4px;
}
.trel-scroll:focus-visible {
  outline: none;
  border-radius: var(--radius-sm);
  box-shadow: var(--focus-halo);
}

/* ---- Standalone icon / image / badge ------------------------------------------------ */
.trel-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  vertical-align: middle;
  color: var(--ink-primary);
}
.trel-icon--muted { color: var(--ink-secondary); }
.trel-icon--accent { color: var(--accent-dot); }
.trel-image { margin: 0; display: inline-block; min-width: 0; line-height: 0; }
.trel-image img { display: block; width: 100%; height: 100%; object-fit: cover; }
.trel-image--rounded img,
.trel-image--rounded .trel-image-fallback { border-radius: var(--radius-md); }
.trel-image--circle img,
.trel-image--circle .trel-image-fallback { border-radius: 50%; }
.trel-image--contain img { object-fit: contain; }
.trel-image--fallback .trel-image-fallback {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
  padding: 6px;
  overflow: hidden;
  background: var(--bg-subtle);
  border: 1px dashed var(--border-strong);
  color: var(--ink-muted);
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 1.3;
  text-align: center;
}
.trel-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--ink-primary);
  color: var(--btn-ink);
  font-family: var(--font-mono);
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
}
.trel-badge--accent { background: var(--accent-dot); color: #FFFFFF; }
.trel-badge--muted {
  background: var(--bg-subtle);
  color: var(--ink-secondary);
  border: 1px solid var(--border-hairline);
}
.trel-badge--dot { width: 8px; height: 8px; min-width: 0; padding: 0; }
.trel-badge-standalone { display: inline-flex; align-items: center; }
.trel-badge-wrap { position: relative; display: inline-flex; align-items: center; min-width: 0; }
.trel-badge-wrap > .trel-badge {
  position: absolute;
  top: -6px;
  right: -8px;
  box-shadow: 0 0 0 2px var(--bg-canvas);
  pointer-events: none;
}
.trel-badge-wrap--dot > .trel-badge { top: -2px; right: -2px; }

/* ---- Batch 2 inputs & overlays ------------------------------------------------------ */
.trel-slider-head { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }
.trel-slider-out {
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--ink-secondary);
}
.trel-slider-input { width: 100%; height: 20px; margin: 0; accent-color: var(--ink-primary); cursor: pointer; }
.trel-slider-input:disabled { cursor: not-allowed; opacity: 0.5; }
.trel-slider-input:focus-visible { outline: none; box-shadow: var(--focus-halo); border-radius: 4px; }
.trel-number-row { display: flex; align-items: center; gap: 8px; }
.trel-number-row .input { flex: 1 1 auto; min-width: 0; }
.trel-input-wrap { position: relative; display: flex; align-items: center; gap: 8px; min-width: 0; }
.trel-input-wrap .input { flex: 1 1 auto; min-width: 0; }
.trel-input-wrap--clear .input { padding-right: 36px; }
.trel-input-wrap--mono .input { font-family: var(--font-mono); font-size: 13px; }
.trel-input-clear {
  position: absolute;
  right: 8px;
  top: 50%;
  transform: translateY(-50%);
  width: 26px;
  height: 26px;
  display: inline-grid;
  place-items: center;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--ink-muted);
  cursor: pointer;
}
.trel-input-clear:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-input-clear:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-input-count {
  margin-left: 8px;
  font-family: var(--font-mono);
  font-size: 10.5px;
  color: var(--ink-muted);
}
.trel-affix {
  flex: none;
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--ink-muted);
}
.trel-search-wrap { position: relative; display: flex; align-items: center; }
.trel-search-icon {
  position: absolute;
  left: 12px;
  display: inline-flex;
  color: var(--ink-muted);
  pointer-events: none;
}
.trel-search { padding-left: 36px; }
.trel-search-results {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 6px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-dialog);
}
.trel-search-results .btn { justify-content: flex-start; width: 100%; }
.trel-multiselect-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
  max-height: 180px;
  overflow-y: auto;
  padding: 12px;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}
.trel-multiselect-empty { font-size: 12.5px; color: var(--ink-muted); }
.trel-segmented {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 2px;
  padding: 2px;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}
.trel-segment {
  height: 30px;
  padding: 0 12px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-family: var(--font-body);
  font-size: 12.5px;
  font-weight: 500;
  color: var(--ink-secondary);
  cursor: pointer;
  transition: background-color 150ms var(--ease), color 150ms var(--ease);
}
.trel-segment:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-segment.is-selected { background: var(--btn-bg); color: var(--btn-ink); }
.trel-segment:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-segment:disabled { opacity: 0.45; cursor: not-allowed; }
.trel-datepicker {
  width: 280px;
  max-width: 100%;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-whisper);
}
.trel-cal-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.trel-cal-title {
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--ink-primary);
}
.trel-cal-nav {
  width: 28px;
  height: 28px;
  display: inline-grid;
  place-items: center;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--ink-secondary);
  cursor: pointer;
}
.trel-cal-nav:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-cal-nav:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-cal-grid { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 2px; }
.trel-cal-week {
  padding: 2px 0;
  text-align: center;
  font-family: var(--font-mono);
  font-size: 10px;
  letter-spacing: 0.04em;
  color: var(--ink-muted);
}
.trel-cal-blank { height: 30px; }
.trel-cal-day {
  height: 30px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--ink-primary);
  cursor: pointer;
}
.trel-cal-day:hover { background: var(--bg-hover); }
.trel-cal-day:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-cal-day.is-selected { background: var(--btn-bg); color: var(--btn-ink); font-weight: 600; }
.trel-cal-nav:disabled,
.trel-cal-day:disabled { opacity: 0.45; cursor: not-allowed; }
.trel-cal-foot {
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--ink-muted);
}
.trel-time-wrap { display: flex; align-items: center; gap: 8px; }
.trel-time-wrap .trel-icon { color: var(--ink-muted); }
.trel-time-wrap .input.trel-time { max-width: 160px; }
.trel-menu {
  min-width: 200px;
  max-width: 320px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-dialog);
}
.trel-menu-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  width: 100%;
  padding: 8px 10px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-family: var(--font-body);
  font-size: 13px;
  text-align: left;
  color: var(--ink-primary);
  cursor: pointer;
}
.trel-menu-item:hover { background: var(--bg-hover); }
.trel-menu-item:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-menu-item:disabled { opacity: 0.45; cursor: not-allowed; }
.trel-menu-item--static { cursor: default; }
.trel-menu-meta {
  font-family: var(--font-mono);
  font-size: 10.5px;
  letter-spacing: 0.04em;
  color: var(--ink-muted);
}
.sheet-scrim {
  position: fixed;
  inset: 0;
  z-index: 46;
  background: rgba(23, 23, 23, 0.32);
  -webkit-backdrop-filter: blur(2px);
  backdrop-filter: blur(2px);
}
.sheet-wrap {
  position: fixed;
  inset: 0;
  z-index: 48;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  pointer-events: none;
}
.sheet {
  width: min(680px, 100vw);
  max-height: 75vh;
  display: flex;
  flex-direction: column;
  pointer-events: auto;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-bottom: 0;
  border-radius: var(--radius-lg) var(--radius-lg) 0 0;
  box-shadow: 0 -16px 40px rgba(23, 23, 23, 0.1);
}
.sheet-head {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 20px 24px 14px;
  border-bottom: 1px solid var(--border-hairline);
}
.sheet-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 19px;
  font-weight: 600;
  letter-spacing: -0.02em;
  color: var(--ink-primary);
}
.sheet-subtitle { margin: 0; font-size: 13px; color: var(--ink-secondary); }
.sheet-body {
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px 24px 24px;
}
.confirm-scrim {
  position: fixed;
  inset: 0;
  z-index: 50;
  background: rgba(23, 23, 23, 0.32);
  -webkit-backdrop-filter: blur(2px);
  backdrop-filter: blur(2px);
}
.confirm-wrap {
  position: fixed;
  inset: 0;
  z-index: 52;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
}
.confirm-dialog {
  width: min(420px, 100%);
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 22px 24px 20px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-dialog);
}
.confirm-title {
  margin: 0;
  font-family: var(--font-display);
  font-size: 17px;
  font-weight: 600;
  letter-spacing: -0.02em;
  color: var(--ink-primary);
}
.confirm-message { margin: 0; font-size: 13.5px; line-height: 1.6; color: var(--ink-secondary); }
.confirm-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 8px;
}

/* ---- P0/P1/P2 component batch ------------------------------------------------------- */
.trel-form { display: flex; flex-direction: column; gap: 16px; min-width: 0; }
.trel-form-field { min-width: 0; }
.trel-pagination { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 4px; }
.trel-page-btn {
  min-width: 30px;
  height: 30px;
  padding: 0 8px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-sm);
  background: var(--bg-canvas);
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--ink-secondary);
  cursor: pointer;
}
.trel-page-btn:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-page-btn.is-current { background: var(--btn-bg); border-color: var(--btn-bg); color: var(--btn-ink); }
.trel-page-btn:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-page-btn:disabled { opacity: 0.45; cursor: not-allowed; }

.trel-expansion { border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-canvas); overflow: hidden; }
.trel-expansion-head {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 14px;
  border: 0;
  background: transparent;
  font-family: var(--font-body);
  font-size: 13.5px;
  font-weight: 500;
  text-align: left;
  color: var(--ink-primary);
  cursor: pointer;
}
.trel-expansion-head:hover { background: var(--bg-hover); }
.trel-expansion-head:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-expansion-title { flex: 1 1 auto; }
.trel-expansion-sub { font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }
.trel-expansion-chevron { display: inline-flex; transition: transform 150ms var(--ease); }
.trel-expansion.is-open .trel-expansion-chevron { transform: rotate(180deg); }
.trel-expansion-body { display: flex; flex-direction: column; gap: 12px; padding: 12px 14px 14px; border-top: 1px solid var(--border-hairline); }

.trel-breadcrumb { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 12.5px; color: var(--ink-secondary); }
.trel-crumb { border: 0; background: transparent; padding: 0; font-family: var(--font-body); font-size: 12.5px; color: var(--ink-secondary); cursor: pointer; }
.trel-crumb:hover { color: var(--ink-primary); text-decoration: underline; }
.trel-crumb.is-current { color: var(--ink-primary); font-weight: 500; }
.trel-crumb-sep { color: var(--ink-muted); }

.trel-tree, .trel-tree-group { list-style: none; margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 4px; }
.trel-tree { padding-left: 0; font-size: 13px; }
.trel-tree-item { padding: 3px 0; }
.trel-tree-label { color: var(--ink-primary); }
.trel-tree-desc { margin-left: 8px; font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }

.trel-stepper { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
.trel-step { display: flex; align-items: flex-start; gap: 10px; }
.trel-step-marker {
  width: 24px;
  height: 24px;
  flex: none;
  display: inline-grid;
  place-items: center;
  border-radius: 50%;
  border: 1px solid var(--border-strong);
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--ink-secondary);
  background: var(--bg-canvas);
}
.trel-step.is-done .trel-step-marker { background: var(--btn-bg); border-color: var(--btn-bg); color: var(--btn-ink); }
.trel-step.is-current .trel-step-marker { border-color: var(--ink-primary); color: var(--ink-primary); font-weight: 600; }
.trel-step-text { display: flex; flex-direction: column; gap: 2px; padding-top: 3px; }
.trel-step-title { font-size: 13px; font-weight: 500; color: var(--ink-primary); }
.trel-step-desc { font-size: 12px; color: var(--ink-secondary); }

.trel-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  padding: 0 10px;
  border: 1px solid var(--border-hairline);
  border-radius: 999px;
  background: var(--bg-canvas);
  font-family: var(--font-body);
  font-size: 12px;
  color: var(--ink-secondary);
  cursor: default;
}
button.trel-chip { cursor: pointer; }
.trel-chip:hover { border-color: var(--border-strong); color: var(--ink-primary); }
.trel-chip:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-chip.is-selected { background: var(--btn-bg); border-color: var(--btn-bg); color: var(--btn-ink); }
.trel-chip--filter, .trel-chip--choice { cursor: pointer; }
.trel-chip-check { display: inline-flex; }
.trel-chip-x { display: inline-flex; padding: 0; border: 0; background: transparent; color: inherit; cursor: pointer; }

.trel-upload {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 24px;
  border: 1px dashed var(--border-strong);
  border-radius: var(--radius-lg);
  background: var(--bg-subtle);
  text-align: center;
}
.trel-upload-icon { display: inline-flex; color: var(--ink-secondary); }
.trel-upload-title { font-size: 13.5px; font-weight: 500; color: var(--ink-primary); }
.trel-upload-desc { font-size: 12px; color: var(--ink-secondary); }
.trel-upload-actions { margin-top: 8px; display: flex; gap: 8px; flex-wrap: wrap; justify-content: center; }

.trel-color-wrap { display: flex; align-items: center; gap: 10px; }
.trel-color { width: 44px; height: 36px; padding: 2px; border: 1px solid var(--border-hairline); border-radius: var(--radius-sm); background: var(--bg-canvas); cursor: pointer; }
.trel-color-hex { font-family: var(--font-mono); font-size: 11.5px; color: var(--ink-secondary); }

.trel-rating { display: inline-flex; align-items: center; gap: 2px; }
.trel-star { display: inline-grid; place-items: center; width: 28px; height: 28px; border: 0; border-radius: var(--radius-sm); background: transparent; color: var(--border-strong); cursor: pointer; }
.trel-star:hover { color: var(--ink-secondary); }
.trel-star:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-star.is-active { color: var(--ink-primary); }
.trel-star.is-active svg { fill: currentColor; }

.trel-tag-input { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.trel-tag-item { display: inline-flex; align-items: center; height: 24px; padding: 0 8px; border-radius: 999px; background: var(--bg-subtle); border: 1px solid var(--border-hairline); font-size: 11.5px; color: var(--ink-secondary); }
.trel-tag-field { flex: 1 1 140px; min-width: 120px; width: auto; }
.trel-masked, .trel-otp { font-family: var(--font-mono); font-size: 13px; }
.trel-otp { letter-spacing: 0.35em; max-width: 200px; }

.trel-timeline { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 0; }
.trel-timeline-item { position: relative; display: flex; gap: 12px; padding: 0 0 18px 0; }
.trel-timeline-item::before { content: ""; position: absolute; left: 4px; top: 12px; bottom: 0; width: 1px; background: var(--border-hairline); }
.trel-timeline-item:last-child::before { display: none; }
.trel-timeline-dot { width: 9px; height: 9px; margin-top: 5px; flex: none; border-radius: 50%; background: var(--ink-primary); }
.trel-timeline-content { min-width: 0; flex: 1 1 auto; }

.trel-carousel { display: flex; flex-direction: column; gap: 10px; }
.trel-carousel-viewport { padding: 4px; }
.trel-carousel-controls { display: flex; align-items: center; justify-content: center; gap: 10px; }
.trel-carousel-nav { width: 28px; height: 28px; display: inline-grid; place-items: center; border: 1px solid var(--border-hairline); border-radius: var(--radius-sm); background: var(--bg-canvas); color: var(--ink-secondary); cursor: pointer; }
.trel-carousel-nav:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-carousel-nav:disabled { opacity: 0.45; cursor: not-allowed; }
.trel-carousel-dots { display: inline-flex; gap: 5px; }
.trel-carousel-dot { width: 7px; height: 7px; padding: 0; border: 0; border-radius: 50%; background: var(--border-strong); cursor: pointer; }
.trel-carousel-dot.is-active { background: var(--ink-primary); }

.trel-stat { display: flex; flex-direction: column; gap: 4px; padding: 16px 18px; border: 1px solid var(--border-hairline); border-radius: var(--radius-lg); background: var(--bg-canvas); box-shadow: var(--shadow-whisper); }
.trel-stat-label { font-family: var(--font-mono); font-size: 10.5px; letter-spacing: 0.06em; text-transform: uppercase; color: var(--ink-muted); }
.trel-stat-value { font-family: var(--font-display); font-size: 26px; font-weight: 600; letter-spacing: -0.04em; color: var(--ink-primary); }
.trel-stat-delta { font-family: var(--font-mono); font-size: 11px; color: var(--ink-secondary); }

.trel-chart { height: 120px; display: flex; align-items: stretch; padding: 8px; border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-subtle); }
.trel-chart-bars { display: flex; align-items: flex-end; gap: 6px; width: 100%; height: 100%; }
.trel-chart-bar { flex: 1 1 0; min-width: 6px; border-radius: 3px 3px 0 0; background: var(--ink-primary); opacity: 0.82; }
.trel-chart-bar:hover { opacity: 1; }

.trel-heatmap { display: grid; gap: 4px; }
.trel-heat-cell { aspect-ratio: 1 / 1; min-width: 12px; border-radius: 3px; border: 1px solid var(--border-hairline); }
.trel-heat--0 { background: var(--bg-subtle); }
.trel-heat--1 { background: var(--bg-hover); }
.trel-heat--2 { background: var(--border-strong); }
.trel-heat--3 { background: var(--ink-secondary); }
.trel-heat--4 { background: var(--ink-primary); }

.trel-code {
  margin: 0;
  padding: 14px 16px;
  max-height: 280px;
  overflow: auto;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  background: var(--bg-subtle);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.65;
  color: var(--ink-primary);
  white-space: pre;
}
.trel-code:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-code-line { display: block; }
.trel-code-line.is-add { background: rgba(0, 112, 243, 0.08); }
.trel-code-line.is-del { background: rgba(23, 23, 23, 0.06); text-decoration: line-through; opacity: 0.75; }

.trel-richtext { font-size: 13.5px; line-height: 1.65; color: var(--ink-secondary); }
.trel-richtext h2, .trel-richtext h3, .trel-richtext h4 { margin: 0 0 6px; color: var(--ink-primary); letter-spacing: -0.02em; }
.trel-richtext h2 { font-size: 17px; }
.trel-richtext h3 { font-size: 15px; }
.trel-richtext h4 { font-size: 13.5px; }
.trel-richtext p { margin: 0 0 8px; }
.trel-richtext ul { margin: 0 0 8px; padding-left: 20px; }
.trel-richtext code { padding: 1px 4px; border-radius: 4px; background: var(--bg-hover); font-family: var(--font-mono); font-size: 12px; color: var(--ink-primary); }
.trel-richtext a { color: var(--ink-primary); text-underline-offset: 2px; }
.trel-richtext blockquote { margin: 0 0 8px; padding-left: 10px; border-left: 2px solid var(--border-strong); }

.trel-tabpanel { padding-top: 12px; }
.trel-tabpanel[hidden] { display: none; }

.trel-popover {
  position: relative;
  max-width: 300px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 12px 14px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-dialog);
  font-size: 12.5px;
  color: var(--ink-secondary);
}
.trel-popover-title { font-size: 13px; font-weight: 600; color: var(--ink-primary); }
.trel-popover-text { margin: 0; line-height: 1.55; }
.trel-hovercard { border-color: var(--border-strong); }
.tip-bubble--rich { display: inline-flex; flex-direction: column; gap: 3px; }
.tip-bubble-body { font-weight: 400; opacity: 0.78; white-space: normal; }

.trel-command {
  width: min(460px, 100%);
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-dialog);
}
.trel-command-input-wrap { position: relative; display: flex; align-items: center; }
.trel-command-input { padding-left: 36px; }
.trel-command-list { display: flex; flex-direction: column; gap: 2px; max-height: 260px; overflow-y: auto; }
.trel-menu--context { border-radius: var(--radius-md); box-shadow: var(--shadow-dialog); }

.trel-refresh { display: inline-flex; align-items: center; gap: 8px; font-family: var(--font-mono); font-size: 11px; letter-spacing: 0.04em; color: var(--ink-secondary); }

.trel-appbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 52px;
  padding: 0 16px;
  background: var(--bg-canvas);
  border-bottom: 1px solid var(--border-hairline);
}
.trel-appbar-title { font-size: 14px; font-weight: 600; letter-spacing: -0.01em; color: var(--ink-primary); }
.trel-appbar-actions { display: flex; align-items: center; gap: 8px; }
.trel-navbar {
  display: flex;
  align-items: stretch;
  justify-content: space-around;
  gap: 4px;
  padding: 4px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}
.trel-navrail {
  display: inline-flex;
  flex-direction: column;
  align-items: stretch;
  gap: 4px;
  width: 76px;
  padding: 6px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-md);
}
.trel-nav-item {
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 4px;
  padding: 7px 10px;
  border: 0;
  border-radius: var(--radius-sm);
  background: transparent;
  font-family: var(--font-body);
  font-size: 11.5px;
  color: var(--ink-secondary);
  cursor: pointer;
}
.trel-nav-item:hover { background: var(--bg-hover); color: var(--ink-primary); }
.trel-nav-item:focus-visible { outline: none; box-shadow: var(--focus-halo); }
.trel-nav-item.is-selected { background: var(--bg-subtle); color: var(--ink-primary); font-weight: 500; }
.trel-nav-icon { display: inline-flex; }
.trel-navdrawer {
  width: 240px;
  max-width: 100%;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px;
  background: var(--bg-canvas);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
}
.trel-navdrawer-title { font-family: var(--font-mono); font-size: 10.5px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--ink-muted); padding: 4px 8px; }
.trel-scaffold { display: flex; flex-direction: column; gap: 12px; min-width: 0; }

.trel-map {
  position: relative;
  min-height: 160px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 4px;
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  background:
    linear-gradient(90deg, var(--border-hairline) 1px, transparent 1px) 0 0 / 28px 28px,
    linear-gradient(0deg, var(--border-hairline) 1px, transparent 1px) 0 0 / 28px 28px,
    var(--bg-subtle);
  color: var(--ink-secondary);
}
.trel-map-pin { display: inline-flex; color: var(--ink-primary); }
.trel-map-label { font-size: 12.5px; font-weight: 500; color: var(--ink-primary); }
.trel-map-coords { font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }
.trel-webview { width: 100%; height: 200px; overflow: hidden; border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-subtle); }
.trel-webview iframe { display: block; width: 100%; height: 100%; border: 0; }
.trel-webview--fallback, .trel-video--fallback {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 4px;
  border: 1px dashed var(--border-strong);
  border-radius: var(--radius-md);
  background: var(--bg-subtle);
  font-size: 12.5px;
  color: var(--ink-secondary);
  min-height: 140px;
}
.trel-media-note { font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-muted); }
.trel-video { width: 100%; max-height: 320px; border-radius: var(--radius-md); background: #000; }
.trel-canvas { max-width: 100%; border: 1px solid var(--border-hairline); border-radius: var(--radius-md); background: var(--bg-subtle); }

/* ---- Table enhancements ------------------------------------------------------------- */
.table--sticky thead th { position: sticky; top: 0; z-index: 2; background: var(--bg-subtle); }
.table--virtual tbody tr { content-visibility: auto; contain-intrinsic-size: auto 48px; }
.table--dense th { padding: 8px 10px; }
.table--dense td { padding: 8px 10px; }
.table--striped tbody tr:nth-child(even) td { background: var(--bg-subtle); }
.table th.pin-left, .table td.pin-left { position: sticky; left: 0; z-index: 1; background: var(--bg-canvas); }
.table th.pin-right, .table td.pin-right { position: sticky; right: 0; z-index: 1; background: var(--bg-canvas); }
.row--tree td:first-child { padding-left: calc(14px + var(--depth, 0) * 16px); }
.row-expand td { padding: 0 0 10px; background: var(--bg-subtle); }
.row-detail { display: grid; grid-template-columns: repeat(auto-fit, minmax(140px, 1fr)); gap: 8px; padding: 10px 14px; border-radius: var(--radius-sm); background: var(--bg-subtle); }
.row-detail-cell { display: flex; flex-direction: column; gap: 2px; font-size: 12px; color: var(--ink-primary); }
.row-detail-label { font-family: var(--font-mono); font-size: 10px; letter-spacing: 0.05em; text-transform: uppercase; color: var(--ink-muted); }

/* ---- Avatar / progress / scrollbar / list enhancements ------------------------------- */
.avatar { position: relative; overflow: visible; }
.avatar-img { width: 100%; height: 100%; object-fit: cover; border-radius: 50%; display: block; }
.avatar-status {
  position: absolute;
  right: -1px;
  bottom: -1px;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  border: 2px solid var(--bg-canvas);
  background: var(--ink-muted);
}
.avatar-status--online { background: var(--accent-dot); }
.avatar-status--away { background: var(--border-strong); }
.avatar-status--offline { background: var(--ink-muted); }
.progress-field--circular { align-items: center; gap: 8px; }
.trel-ring { position: relative; display: inline-grid; place-items: center; width: 48px; height: 48px; }
.trel-ring svg { position: absolute; inset: 0; }
.trel-ring-track { fill: none; stroke: var(--border-hairline); stroke-width: 4; }
.trel-ring-bar { fill: none; stroke: var(--ink-primary); stroke-width: 4; stroke-linecap: round; transition: stroke-dashoffset 220ms var(--ease); }
.trel-ring-text { font-family: var(--font-mono); font-size: 10px; color: var(--ink-secondary); }
.trel-scrollbar-real { display: flex; align-items: stretch; gap: 8px; min-width: 0; }
.trel-scrollbar-view { flex: 1 1 auto; min-width: 0; max-height: 200px; overflow: auto; scrollbar-width: none; }
.trel-scrollbar-view::-webkit-scrollbar { display: none; }
.stack--virtual { overflow-y: auto; padding-right: 4px; }
.stack--virtual > * { content-visibility: auto; contain-intrinsic-size: auto 42px; }
.stack-item--swipe { border-left: 2px solid var(--ink-primary); padding-left: 10px; }
.stack > .group-title { font-size: 12px; font-family: var(--font-mono); text-transform: uppercase; letter-spacing: 0.06em; color: var(--ink-muted); }
.stack-item-desc { margin: 2px 0 0; font-size: 12.5px; color: var(--ink-secondary); }

@keyframes trel-fade-in {
  from { opacity: 0; }
  to { opacity: 1; }
}
@keyframes trel-slide-up {
  from { opacity: 0; transform: translateY(12px); }
  to { opacity: 1; transform: translateY(0); }
}
.dialog, .confirm-dialog, .trel-popover, .trel-command { animation: trel-fade-in 160ms var(--ease); }
.sheet { animation: trel-slide-up 200ms var(--ease); }
.toast { animation: trel-slide-up 180ms var(--ease); }

.trel-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  min-height: 120px;
  padding: 24px;
  background: var(--bg-subtle);
  border: 1px solid var(--border-hairline);
  border-radius: var(--radius-lg);
  color: var(--ink-secondary);
}
.trel-loading-text { display: flex; flex-direction: column; gap: 2px; }
.trel-loading-title { font-size: 13.5px; font-weight: 500; color: var(--ink-primary); }
.trel-loading-desc { font-size: 12.5px; color: var(--ink-secondary); }
.inline-status {
  display: inline-flex;
  align-items: center;
  gap: 9px;
  font-family: var(--font-mono);
  font-size: 11.5px;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

@keyframes spin {
  to { transform: rotate(360deg); }
}
@keyframes shimmer {
  0% { background-position: 100% 50%; }
  100% { background-position: 0 50%; }
}
@keyframes indeterminate {
  0% { transform: translateX(-110%); }
  100% { transform: translateX(320%); }
}

@media (max-width: 760px) {
  .topbar { padding: 0 16px; }
  .brand-page { display: none; }
  .hero { padding: 36px 20px 30px; }
  .fallback { grid-template-columns: 1fr; padding: 24px 20px 32px; gap: 16px; }
  .card { padding: 18px; }
  .toolbar { padding: 16px 20px; }
  .toolbar-group--end { margin-left: 0; }
  .table th { padding: 10px 14px; }
  .table td { padding: 13px 14px; }
  .stage-meta { padding: 11px 14px; }
  .footer { padding: 14px 20px; flex-direction: column; align-items: flex-start; }
  .dialog { padding: 22px; }
  .dialog-title { font-size: 24px; }
  .btn { height: 44px; }
  .btn--sm { height: 36px; }
  .crosshair { display: none; }
  .toast { max-width: calc(100vw - 24px); white-space: normal; }
}

@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after { animation: none !important; transition: none !important; }
}
"#;

/// Client script embedded in interactive previews (`trel preview --serve`).
/// It delegates clicks/typing, serializes actions through a queue, and morphs the page
/// from the HTML returned by the preview server after each action.
const INTERACTIVE_JS: &str = r##"(() => {
  const queue = [];
  let busy = false;
  function enqueue(task) {
    queue.push(task);
    if (!busy) drain();
  }
  async function drain() {
    busy = true;
    while (queue.length) {
      const task = queue.shift();
      try { await task(); } catch (error) { showError(String((error && error.message) || error)); }
    }
    busy = false;
  }
  function showError(message) {
    document.querySelectorAll('.live-error').forEach((el) => el.remove());
    const box = document.createElement('div');
    box.className = 'live-error';
    box.setAttribute('role', 'alert');
    box.textContent = message;
    document.body.appendChild(box);
    window.setTimeout(() => box.remove(), 3200);
  }
  function morph(html) {
    const active = document.activeElement;
    const focusNode = active && active.getAttribute ? active.getAttribute('data-node') : null;
    const hadDialog = !!document.querySelector('.dialog, .drawer');
    const doc = new DOMParser().parseFromString(html, 'text/html');
    document.title = doc.title;
    document.body.className = doc.body.className;
    document.body.innerHTML = doc.body.innerHTML;
    let target = focusNode ? document.querySelector('[data-node="' + CSS.escape(focusNode) + '"]') : null;
    if (!target && !hadDialog) target = document.querySelector('.dialog .input, .dialog .textarea, .drawer .input, .drawer .textarea, .sheet .input, .confirm-dialog .btn--primary, .confirm-dialog .btn, .trel-command-input');
    if (!target || typeof target.focus !== 'function') return;
    try {
      target.focus({ preventScroll: true });
      if (target.matches('input, textarea') && typeof target.setSelectionRange === 'function') {
        const len = target.value.length;
        target.setSelectionRange(len, len);
      }
    } catch (error) { /* ignore focus restore failures */ }
  }
  function previewToken() {
    const meta = document.querySelector('meta[name="trel-preview-token"]');
    return meta ? (meta.getAttribute('content') || '') : '';
  }
  async function postAction(node, action, arg) {
    const payload = { node, action };
    if (arg !== undefined && arg !== null) payload.arg = String(arg);
    const headers = { 'Content-Type': 'application/json' };
    const token = previewToken();
    if (token) headers['X-Trel-Preview-Token'] = token;
    const response = await fetch('/action', {
      method: 'POST',
      headers,
      body: JSON.stringify(payload),
    });
    const data = await response.json();
    if (data && data.html) morph(data.html);
    if (!data || !data.ok) {
      const error = data && data.error ? data.error : null;
      showError(error && error.message ? error.message : 'Action failed');
    } else {
      document.querySelectorAll('.live-error').forEach((el) => el.remove());
    }
  }
  function parseOptions(raw) {
    const text = (raw || '').replace(/^\s*options\s*:\s*/i, '');
    return text.split(',').map((part) => part.trim()).filter(Boolean);
  }
  function nextOption(target) {
    const options = parseOptions(target.getAttribute('data-options') || target.getAttribute('title') || '');
    if (!options.length) return null;
    const valueEl = target.querySelector('.select-inline__value, .select-value');
    const current = target.classList.contains('badge') ? target.textContent.trim() : (valueEl ? valueEl.textContent.trim() : '');
    const index = options.findIndex((option) => option.toLowerCase() === current.toLowerCase());
    return options[(index + 1) % options.length];
  }
  function startInlineEdit(cell, node) {
    if (document.querySelector('.inline-edit')) return;
    const raw = cell.getAttribute('data-value') || '';
    const input = document.createElement('input');
    input.className = 'inline-edit';
    input.type = 'text';
    input.value = raw;
    input.setAttribute('aria-label', 'Edit value');
    cell.replaceWith(input);
    input.focus({ preventScroll: true });
    input.select();
    let finished = false;
    const cancel = () => {
      finished = true;
      fetch('/').then((response) => response.text()).then(morph).catch(() => {});
    };
    const commit = () => {
      if (finished) return;
      finished = true;
      const value = input.value;
      enqueue(() => postAction(node, 'set-text', value));
    };
    input.addEventListener('keydown', (event) => {
      if (event.key === 'Enter') { event.preventDefault(); commit(); }
      else if (event.key === 'Escape') { event.preventDefault(); cancel(); }
    });
    input.addEventListener('blur', () => { if (!finished) commit(); });
  }
  document.addEventListener('click', (event) => {
    const target = event.target.closest('[data-node]');
    if (!target) return;
    if (target.matches('input, textarea')) return;
    const node = target.getAttribute('data-node');
    const explicitAction = target.getAttribute('data-trel-action');
    if (explicitAction) {
      event.preventDefault();
      enqueue(() => postAction(node, explicitAction, target.getAttribute('data-trel-arg')));
      return;
    }
    if (target.matches('.btn, .icon-btn, .trel-segment, .trel-menu-item')) {
      event.preventDefault();
      enqueue(() => postAction(node, 'click'));
      return;
    }
    if (target.matches('.checkbox, .switch, .radio')) {
      event.preventDefault();
      enqueue(() => postAction(node, 'click'));
      return;
    }
    if (target.matches('.select-inline, .select, .badge')) {
      event.preventDefault();
      const next = nextOption(target);
      if (next !== null) enqueue(() => postAction(node, 'set-value', next));
      return;
    }
    if (target.matches('.cell-title[data-editable="true"], .cell-mono[data-editable="true"]')) {
      event.preventDefault();
      startInlineEdit(target, node);
      return;
    }
    if (target.matches('.toast')) {
      event.preventDefault();
      enqueue(() => postAction(node, 'click'));
      return;
    }
    if (target.classList.contains('row')) {
      enqueue(() => postAction(node, 'select'));
    }
  });
  document.addEventListener('input', (event) => {
    const target = event.target;
    if (!target || !target.matches) return;
    if (target.matches('input[type="range"][data-node]')) {
      const node = target.getAttribute('data-node');
      const out = document.querySelector('[data-slider-out="' + CSS.escape(node) + '"]');
      if (out) out.textContent = target.value + (target.getAttribute('data-suffix') || '');
      return;
    }
    if (target.matches('.trel-input-wrap input.input[data-node]')) {
      const wrap = target.closest('.trel-input-wrap');
      const count = wrap && wrap.parentElement ? wrap.parentElement.querySelector('.trel-input-count') : null;
      if (count) {
        const max = count.getAttribute('data-max');
        count.textContent = String(target.value.length) + (max ? '/' + max : '');
      }
    }
  });
  document.addEventListener('change', (event) => {
    const target = event.target;
    if (!target || !target.matches) return;
    const node = target.getAttribute('data-node');
    const value = target.value;
    if (!node) return;
    if (target.matches('input[type="range"][data-node], .trel-number, .trel-time, .trel-color')) {
      enqueue(() => postAction(node, 'set-value', value));
    } else if (target.matches('input.input[data-node], textarea.textarea[data-node]')) {
      enqueue(() => postAction(node, 'set-text', value));
    }
  });
  document.addEventListener('keydown', (event) => {
    const target = event.target;
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
      const command = document.querySelector('.trel-command-input');
      if (command) { event.preventDefault(); command.focus(); return; }
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
      const save = document.querySelector('.dialog .btn--primary, .trel-appbar .btn--primary');
      if (save) { event.preventDefault(); save.click(); return; }
    }
    if (event.key === 'Enter' && target && target.matches && target.matches('input.input[data-node]')) {
      event.preventDefault();
      target.blur();
      return;
    }
    if (!target || !target.matches) return;
    const modal = target.closest ? target.closest('.dialog, .drawer, .sheet, .confirm-dialog, .trel-command') : null;
    if (modal && event.key === 'Escape') {
      const cancel = modal.querySelector('[data-node$="/cancel"], [data-node*="/cancel"]');
      if (cancel) { event.preventDefault(); cancel.click(); }
      return;
    }
    if (modal && event.key === 'Tab') {
      const focusable = Array.from(modal.querySelectorAll('a[href], button:not(:disabled), input:not(:disabled), textarea:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex="-1"])'));
      if (focusable.length) {
        const first = focusable[0];
        const last = focusable[focusable.length - 1];
        if (event.shiftKey && target === first) { event.preventDefault(); last.focus(); }
        else if (!event.shiftKey && target === last) { event.preventDefault(); first.focus(); }
      }
      return;
    }
    if (target.matches('.trel-search')) {
      const field = target.closest('.field');
      const results = field ? Array.from(field.querySelectorAll('.trel-search-results .btn, .trel-search-results .trel-menu-item')) : [];
      if (event.key === 'ArrowDown' && results.length) { event.preventDefault(); results[0].focus(); }
      return;
    }
    if (target.matches('.trel-search-results .btn, .trel-search-results .trel-menu-item')) {
      const list = target.closest('.trel-search-results');
      const results = list ? Array.from(list.querySelectorAll('.btn, .trel-menu-item')) : [];
      const index = results.indexOf(target);
      if (event.key === 'ArrowDown') { event.preventDefault(); results[(index + 1) % results.length].focus(); }
      else if (event.key === 'ArrowUp') { event.preventDefault(); results[(index - 1 + results.length) % results.length].focus(); }
      else if (event.key === 'Escape') { const input = list && list.parentElement ? list.parentElement.querySelector('.trel-search') : null; if (input) input.focus(); }
      return;
    }
    if (target.matches('.trel-menu-item')) {
      const menu = target.closest('.trel-menu');
      if (!menu) return;
      const items = Array.from(menu.querySelectorAll('.trel-menu-item:not(:disabled):not(.trel-menu-item--static)'));
      if (!items.length) return;
      const index = items.indexOf(target);
      if (event.key === 'ArrowDown') { event.preventDefault(); items[(index + 1) % items.length].focus(); }
      else if (event.key === 'ArrowUp') { event.preventDefault(); items[(index - 1 + items.length) % items.length].focus(); }
      else if (event.key === 'Home') { event.preventDefault(); items[0].focus(); }
      else if (event.key === 'End') { event.preventDefault(); items[items.length - 1].focus(); }
      else if (event.key === 'Escape') { event.preventDefault(); target.blur(); }
      return;
    }
    if (target.matches('.trel-segment, .tab')) {
      const group = target.closest('.trel-segmented, .tabs');
      if (!group) return;
      const items = Array.from(group.querySelectorAll('.trel-segment:not(:disabled), .tab:not(:disabled)'));
      const index = items.indexOf(target);
      if (items.length && (event.key === 'ArrowRight' || event.key === 'ArrowLeft')) {
        event.preventDefault();
        const delta = event.key === 'ArrowRight' ? 1 : -1;
        items[(index + delta + items.length) % items.length].focus();
      }
    }
  });
})();"##;

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{NodeState, Origin, SemanticTree};

    fn node(id: &str, role: Role, label: &str) -> Node {
        Node::new(id, role, label)
    }

    #[test]
    fn renders_layout_primitives_and_media_components() {
        let children = vec![
            node("stack", Role::Stack, "Avatar")
                .description("center")
                .child(node("avatar", Role::Avatar, "Ada Lovelace").description("lg"))
                .child(
                    node("pos", Role::Positioned, "")
                        .description("bottom-right")
                        .child(node("online", Role::Badge, "Online").description("dot accent")),
                ),
            node("grid", Role::Grid, "Grid")
                .description("cols=3 gap=8")
                .children(vec![
                    node("g1", Role::Text, "A"),
                    node("g2", Role::Text, "B"),
                    node("g3", Role::Text, "C"),
                ]),
            node("wrap", Role::Wrap, "Wrap")
                .description("gap=6 start")
                .child(node("w1", Role::Tag, "One")),
            node("padding", Role::Padding, "Padded")
                .description("p=8 px=16")
                .child(node("pt", Role::Text, "Padded")),
            node("row", Role::Row, "Row").children(vec![
                node("s1", Role::Text, "Left"),
                node("spacer", Role::Spacer, ""),
                node("s2", Role::Text, "Right"),
            ]),
            node("scroll", Role::Scroll, "Scrolling")
                .description("max-h=120")
                .child(node("si", Role::Text, "Inside")),
            node("icon", Role::Icon, "Search")
                .value("search")
                .description("lg muted"),
            node("img", Role::Image, "Diagram")
                .value("data:image/png;base64,AAAA")
                .description("sm rounded"),
            node("img-bad", Role::Image, "Bad").value("javascript:alert(1)"),
            node("badge", Role::Badge, "Unread")
                .value("3")
                .description("accent"),
            node("badge-wrap", Role::Badge, "Inbox unread")
                .value("5")
                .child(node("inbox", Role::IconButton, "Inbox").value("inbox")),
            node("sep", Role::Separator, "").description("vertical"),
        ];
        let tree = SemanticTree::new(
            node("app", Role::Window, "Demo")
                .child(node("screen", Role::Screen, "Demo").children(children)),
        );
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains("class=\"trel-stack\""));
        assert!(html.contains("class=\"trel-positioned\""));
        assert!(html.contains("align-self:end;justify-self:end;"));
        assert!(html.contains("grid-template-columns:repeat(3,minmax(0,1fr));gap:8px;"));
        assert!(html.contains("class=\"trel-wrap\""));
        assert!(html.contains("padding:8px 16px 8px 16px;"));
        assert!(html.contains("class=\"trel-spacer\""));
        assert!(html.contains("max-height:120px;"));
        assert!(html.contains("role=\"img\" aria-label=\"Search\""));
        assert!(html.contains("data:image/png;base64,AAAA"));
        assert!(html.contains("trel-image--fallback"));
        assert!(!html.contains("javascript:alert"));
        assert!(html.contains("trel-badge--accent"));
        assert!(html.contains("trel-badge-wrap"));
        assert!(html.contains("separator--v"));
    }

    #[test]
    fn renders_batch_two_inputs_and_overlays() {
        let children = vec![
            node("slider", Role::Slider, "Progress")
                .value("40")
                .description("min=0 max=100 step=5 suffix=%"),
            node("number", Role::NumberInput, "Page size")
                .value("20")
                .description("min=1 max=100 step=5 prefix=# suffix=rows"),
            node("search", Role::Search, "Search tasks")
                .value("semantic")
                .description("Search tasks…")
                .child(
                    node("result", Role::Button, "Ship the component set").action(Action::Click),
                ),
            node("multi", Role::MultiSelect, "Priority")
                .description("Include priorities")
                .children(vec![
                    node("m-low", Role::Checkbox, "Low")
                        .checked(false)
                        .action(Action::Click),
                    node("m-high", Role::Checkbox, "High")
                        .checked(true)
                        .action(Action::Click),
                ]),
            node("seg", Role::SegmentedButton, "View mode").children(vec![
                node("seg-list", Role::Button, "List")
                    .selected(true)
                    .action(Action::Click),
                node("seg-board", Role::Button, "Board").action(Action::Click),
                node("seg-off", Role::Button, "Off")
                    .enabled(false)
                    .action(Action::Click),
            ]),
            node("date", Role::DatePicker, "Due date").value("2026-12-25"),
            node("time", Role::TimePicker, "Reminder")
                .value("09:30")
                .description("step=300"),
            node("menu", Role::PopupMenu, "Row actions").children(vec![
                node("menu-edit", Role::Button, "Edit task")
                    .description("⌘E")
                    .action(Action::Click),
                node("menu-copy", Role::ListItem, "Duplicate").description("⌘D"),
                node("menu-del", Role::Button, "Delete task")
                    .enabled(false)
                    .action(Action::Click),
            ]),
            node("loading", Role::LoadingOverlay, "Syncing tasks")
                .description("Waiting for the session"),
        ];
        let sheet = node("sheet", Role::BottomSheet, "Filters")
            .description("Refine the current view")
            .child(node("sheet-apply", Role::Button, "Apply").action(Action::Click));
        let tree = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
            node("screen", Role::Screen, "Demo").children(children),
            sheet,
        ]));
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains(r#"class="trel-slider-input" id="n-slider" type="range" min="0" max="100" step="5" value="40""#));
        assert!(html.contains("data-suffix=\"%\""));
        assert!(html.contains("class=\"input trel-number\""));
        assert!(html.contains("min=\"1\" max=\"100\" step=\"5\""));
        assert!(html.contains("<span class=\"trel-affix\">#</span>"));
        assert!(html.contains("class=\"input trel-search\""));
        assert!(html.contains("class=\"trel-search-results\""));
        assert!(html.contains("Ship the component set"));
        assert!(html.contains("class=\"trel-multiselect-list\""));
        assert!(html.contains("class=\"trel-segmented\""));
        assert!(html.contains("class=\"trel-segment is-selected\""));
        assert!(html.contains("aria-pressed=\"true\""));
        assert!(html.contains("December 2026"));
        assert!(html.contains("data-trel-arg=\"2026-12-25\""));
        assert!(html.contains("aria-current=\"date\""));
        assert!(html.contains("type=\"time\" value=\"09:30\" step=\"300\""));
        assert!(html.contains("role=\"menu\""));
        assert!(html.contains("class=\"trel-menu-item\""));
        assert!(html.contains("⌘E"));
        assert!(html.contains("role=\"menuitem\""));
        assert!(html.contains("class=\"sheet-scrim\""));
        assert!(html.contains(
            "class=\"sheet\" role=\"dialog\" aria-modal=\"true\" aria-label=\"Filters\""
        ));
        assert!(html.contains("class=\"trel-loading\""));
        assert!(html.contains("class=\"trel-loading-desc\""));

        let live = render_document(
            &tree,
            &RenderOptions {
                interactive: true,
                ..RenderOptions::default()
            },
        );
        assert!(live.contains("target.getAttribute('data-trel-action')"));
        assert!(live.contains("postAction(node, explicitAction"));
        assert!(live.contains("'set-value', value"));
    }

    #[test]
    fn renders_confirm_dialog_toast_stack_advanced_inputs_and_keyboard_js() {
        let children = vec![
            node("pwd", Role::TextInput, "API token")
                .value("abc")
                .description("password clear mono"),
            node("limit", Role::TextInput, "Limit")
                .value("12")
                .description("counter maxlength=20 prefix=# suffix=tasks"),
            node("toast1", Role::Toast, "Deleted 1 task")
                .child(node("toast-undo", Role::Button, "Undo").action(Action::Click)),
            node("toast2", Role::Toast, "Saved"),
        ];
        let confirm = node("confirm", Role::ConfirmDialog, "Delete 2 tasks?")
            .description("This action can be undone.")
            .children(vec![
                node("confirm/cancel", Role::Button, "Cancel").action(Action::Click),
                node("confirm/delete", Role::Button, "Delete tasks").action(Action::Click),
            ]);
        let tree = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
            node("screen", Role::Screen, "Demo").children(children),
            confirm,
        ]));
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains(r#"type="password""#));
        assert!(html.contains("trel-input-wrap trel-input-wrap--mono trel-input-wrap--clear"));
        assert!(html.contains(r#"data-trel-action="set-text" data-trel-arg="""#));
        assert!(html.contains(r#"maxlength="20""#));
        assert!(html.contains(
            r#"class="trel-input-count" data-counter-for="n-limit" data-max="20">2/20</span>"#
        ));
        assert!(html.contains(r#"<span class="trel-affix">#</span>"#));
        assert!(html.contains(r#"<span class="trel-affix">tasks</span>"#));
        assert!(html.contains(r#"class="toast-stack""#));
        assert_eq!(html.matches(r#"class="toast" role="status""#).count(), 2);
        assert!(html.contains("Undo</button>"));
        assert!(html.contains(r#"class="confirm-dialog" role="alertdialog" aria-modal="true" aria-label="Delete 2 tasks?""#));
        assert!(html.contains(r#"class="confirm-message">This action can be undone.</p>"#));
        assert!(html.contains("confirm-actions"));

        let live = render_document(
            &tree,
            &RenderOptions {
                interactive: true,
                ..RenderOptions::default()
            },
        );
        assert!(live.contains("target.getAttribute('data-trel-action')"));
        assert!(live.contains("trel-menu-item:not(:disabled)"));
        assert!(live.contains("ArrowDown"));
        assert!(live.contains("trel-segment:not(:disabled), .tab:not(:disabled)"));
        assert!(live.contains("trel-input-count"));
    }

    #[test]
    fn renders_table_enhancements_and_remaining_components() {
        let headers = vec![
            node("table/header/name", Role::ColumnHeader, "Name")
                .description("w=140 pin=left")
                .action(Action::Click)
                .value("asc"),
            node("table/header/secret", Role::ColumnHeader, "Secret").description("hidden"),
            node("table/header/due", Role::ColumnHeader, "Due").description("w=80 pin=right"),
        ];
        let row = node("table/row/1", Role::Row, "Row one")
            .description("depth=2")
            .children(vec![
                node("row/name", Role::Cell, "Name").value("Alpha"),
                node("row/secret", Role::Cell, "Secret").value("TopSecret"),
                node("row/due", Role::Cell, "Due").value("2026-12-25"),
            ]);
        let expanded_row = node("table/row/2", Role::Row, "Row two").children(vec![
            node("row2/name", Role::Cell, "Name").value("Beta"),
            node("row2/secret", Role::Cell, "Secret").value("Hidden"),
            node("row2/due", Role::Cell, "Due").value("2026-12-26"),
        ]);
        let table = node("table", Role::Table, "Tasks")
            .description("sticky virtual dense striped")
            .children(
                headers
                    .into_iter()
                    .chain(vec![row, expanded_row])
                    .collect::<Vec<_>>(),
            );

        let mut hidden_expanded = node("table2/row/1", Role::Row, "Row three");
        hidden_expanded.state.expanded = Some(true);
        hidden_expanded.children = vec![node("r3/name", Role::Cell, "Name").value("Gamma")];
        let table2 = node("table2", Role::Table, "Tasks 2").child(hidden_expanded);

        let table_tree = SemanticTree::new(
            node("app", Role::Window, "Demo")
                .child(node("screen", Role::Screen, "Demo").children(vec![table, table2])),
        );
        let table_html = render_document(&table_tree, &RenderOptions::default());
        assert!(table_html
            .contains(r#"class="table table--sticky table--virtual table--dense table--striped""#));
        assert!(table_html.contains("<colgroup>"));
        assert!(table_html.contains(r#"<col style="width:140px">"#));
        assert!(table_html.contains("pin-left"));
        assert!(!table_html.contains("TopSecret"));
        assert!(!table_html.contains("Hidden"));
        assert!(table_html.contains("row--tree"));
        assert!(table_html.contains("--depth:2"));
        assert!(table_html.contains("row-expand"));
        assert!(table_html.contains("row-detail"));

        let children = vec![
            node("form", Role::Form, "Profile form").child(
                node("form-field", Role::FormField, "Display name").child(
                    node("form-input", Role::TextInput, "Name").value("Ada"),
                ),
            ),
            node("pagination", Role::Pagination, "Pages")
                .value("2")
                .description("pages=5"),
            node("expansion", Role::ExpansionTile, "Advanced")
                .description("More settings")
                .expanded(true)
                .child(node("expansion-body", Role::Text, "Body")),
            node("breadcrumb", Role::Breadcrumb, "Breadcrumb").children(vec![
                node("crumb1", Role::Button, "Home").action(Action::Click),
                node("crumb2", Role::Text, "Settings"),
            ]),
            node("tree", Role::TreeView, "Tree").child(
                node("tree-node", Role::ListItem, "Root")
                    .description("2 items")
                    .child(node("tree-leaf", Role::ListItem, "Child")),
            ),
            node("stepper", Role::Stepper, "Steps").children(vec![
                node("step1", Role::ListItem, "Details"),
                node("step2", Role::ListItem, "Review").selected(true),
                node("step3", Role::ListItem, "Done"),
            ]),
            node("chip", Role::Chip, "Active")
                .description("filter")
                .selected(true)
                .action(Action::Click),
            node("chip-input", Role::Chip, "Tag").description("input dismissible"),
            node("upload", Role::Upload, "Drop files here")
                .description("or browse")
                .child(node("upload-btn", Role::Button, "Browse").action(Action::Click)),
            node("color", Role::ColorPicker, "Accent").value("#0070F3"),
            node("rating", Role::Rating, "Rating").value("3"),
            node("tag-input", Role::TagInput, "Labels")
                .value("alpha, beta")
                .description("Add label"),
            node("masked", Role::MaskedInput, "Phone").description("(XXX) XXX-XXXX"),
            node("otp", Role::OtpInput, "Code").value("123").description("length=6"),
            node("timeline", Role::Timeline, "Activity")
                .child(node("timeline-item", Role::Text, "Created the task")),
            node("carousel", Role::Carousel, "Slides")
                .value("1")
                .children(vec![node("slide1", Role::Text, "Slide 1"), node("slide2", Role::Text, "Slide 2")]),
            node("calendar", Role::Calendar, "Calendar").value("2026-12-25"),
            node("stat", Role::Statistic, "Tasks").value("128").description("+12 this week"),
            node("chart", Role::Chart, "Trend").value("2,4,6,8"),
            node("heatmap", Role::Heatmap, "Activity").value("0,1,2,3,4").description("cols=5"),
            node("code", Role::CodeViewer, "Code")
                .value("+let x = 1;\n-let y = 2;")
                .description("diff lang=rust"),
            node("rich", Role::RichText, "").value(
                "# Title\n\nHello **world** [link](https://example.com) <script>alert(1)</script>\n- item `code`",
            ),
            node("tab-panel", Role::TabPanel, "Overview")
                .selected(true)
                .child(node("tab-body", Role::Text, "Panel body")),
            node("popover", Role::Popover, "Details").description("Popover body"),
            node("hovercard", Role::HoverCard, "Hover").description("Hover body"),
            node("command", Role::CommandPalette, "Commands")
                .description("Run a command")
                .child(node("command-item", Role::Button, "Create task").action(Action::Click)),
            node("context-menu", Role::ContextMenu, "Actions")
                .child(node("ctx-item", Role::Button, "Rename").action(Action::Click)),
            node("refresh", Role::RefreshIndicator, "Refreshing tasks"),
            node("appbar", Role::AppBar, "Tasks")
                .child(node("appbar-action", Role::IconButton, "Search").value("search")),
            node("navbar", Role::NavigationBar, "Primary").children(vec![
                node("nav-home", Role::Button, "Home").value("home").selected(true),
                node("nav-settings", Role::Button, "Settings").value("sliders"),
            ]),
            node("navrail", Role::NavigationRail, "Rail")
                .child(node("rail-home", Role::Button, "Home").value("home")),
            node("navdrawer", Role::NavigationDrawer, "Navigation")
                .child(node("nav-drawer-item", Role::Button, "Inbox").value("inbox")),
            node("scaffold", Role::Scaffold, "Scaffold").child(node("scaffold-body", Role::Text, "Body")),
            node("map", Role::Map, "Office").value("37.7749, -122.4194"),
            node("webview", Role::WebView, "Unsafe").value("javascript:alert(1)"),
            node("webview-ok", Role::WebView, "Docs").value("https://example.com"),
            node("video", Role::Video, "Unsafe").value("javascript:alert(1)"),
            node("video-ok", Role::Video, "Demo").value("https://example.com/demo.mp4"),
            node("canvas", Role::Canvas, "Chart canvas").description("w=200 h=100"),
            node("circular", Role::Progress, "Done").value("60").description("circular"),
            node("avatar-img", Role::Avatar, "Ada").value("data:image/png;base64,AAAA").description("sm online"),
            node("virtual-list", Role::List, "Virtual").description("virtual max-h=120").child(node("vl-item", Role::ListItem, "Item")),
            node("real-scrollbar", Role::Scrollbar, "Scroll").child(node("sb-body", Role::Text, "Scroll body")),
            node("rich-tip", Role::Tooltip, "Title").value("Rich body"),
        ];
        let tree = SemanticTree::new(
            node("app", Role::Window, "Demo")
                .child(node("screen", Role::Screen, "Demo").children(children)),
        );
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains("trel-form"));
        assert!(html.contains("trel-form-field"));
        assert!(html.contains("trel-pagination"));
        assert!(html.contains("trel-expansion is-open"));
        assert!(html.contains("trel-expansion-body"));
        assert!(html.contains("trel-breadcrumb"));
        assert!(html.contains(r#"class="trel-tree" role="tree""#));
        assert!(html.contains("trel-stepper"));
        assert!(html.contains("is-selected"));
        assert!(html.contains("trel-chip--filter"));
        assert!(html.contains("trel-chip--input"));
        assert!(html.contains("trel-upload"));
        assert!(html.contains(r#"type="color""#));
        assert!(html.contains("trel-rating"));
        assert!(html.contains("trel-tag-item"));
        assert!(html.contains("trel-masked"));
        assert!(html.contains("trel-otp"));
        assert!(html.contains("trel-timeline"));
        assert!(html.contains("trel-carousel"));
        assert!(html.contains("trel-datepicker"));
        assert!(html.contains("trel-stat-value"));
        assert!(html.contains("trel-chart-bar"));
        assert!(html.contains("trel-heatmap"));
        assert!(html.contains("trel-code-line is-add"));
        assert!(html.contains("trel-richtext"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("trel-tabpanel"));
        assert!(html.contains("trel-popover"));
        assert!(html.contains("trel-hovercard"));
        assert!(html.contains("trel-command"));
        assert!(html.contains("trel-menu--context"));
        assert!(html.contains("trel-refresh"));
        assert!(html.contains("trel-appbar"));
        assert!(html.contains("trel-navbar"));
        assert!(html.contains("trel-navrail"));
        assert!(html.contains("trel-navdrawer"));
        assert!(html.contains("trel-scaffold"));
        assert!(html.contains("trel-map"));
        assert!(html.contains("trel-webview--fallback"));
        assert!(html.contains(r#"<iframe src="https://example.com""#));
        assert!(html.contains("trel-video--fallback"));
        assert!(html.contains(r#"<video class="trel-video""#));
        assert!(html.contains("trel-canvas"));
        assert!(html.contains("trel-ring"));
        assert!(html.contains("avatar-img"));
        assert!(html.contains("avatar-status--online"));
        assert!(html.contains("stack--virtual"));
        assert!(html.contains("trel-scrollbar-real"));
        assert!(html.contains("tip-bubble-body"));
        assert!(!html.contains("javascript:alert"));
    }

    #[test]
    fn renders_dark_theme_rtl_and_language_options() {
        let tree = SemanticTree::new(node("app", Role::Window, "Demo").child(node(
            "screen",
            Role::Screen,
            "Demo",
        )));
        let html = render_document(
            &tree,
            &RenderOptions {
                theme: Some("dark".into()),
                direction: Some("rtl".into()),
                lang: Some("zh-CN".into()),
                ..RenderOptions::default()
            },
        );
        assert!(html.contains(r#"<html lang="zh-CN" dir="rtl">"#));
        assert!(html.contains(r#"<body class="trel trel--dark">"#));
        assert!(html.contains("body.trel--dark"));
        assert!(html.contains("--bg-canvas: #0A0A0A"));
    }

    #[test]
    fn interactive_preview_embeds_token_meta_and_header() {
        let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
        let options = RenderOptions {
            interactive: true,
            preview_token: Some("secret-token".into()),
            ..RenderOptions::default()
        };
        let html = render_document(&tree, &options);
        assert!(html.contains("<meta name=\"trel-preview-token\" content=\"secret-token\">"));
        assert!(html.contains("X-Trel-Preview-Token"));
    }

    #[test]
    fn escaping_handles_html_metacharacters() {
        assert_eq!(
            escape_html(r#"<script>alert("x" & 'y')</script>"#),
            "&lt;script&gt;alert(&quot;x&quot; &amp; &#39;y&#39;)&lt;/script&gt;"
        );
    }

    #[test]
    fn renders_buttons_with_primary_secondary_and_disabled_states() {
        let tree = SemanticTree::new(
            node("app", Role::Window, "Demo").child(
                node("screens.Demo", Role::Screen, "Demo")
                    .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                    .child(
                        node("screens.Demo/toolbar", Role::Toolbar, "Demo toolbar")
                            .child(
                                node("screens.Demo/toolbar/new", Role::Button, "Create item")
                                    .action(Action::Click),
                            )
                            .child(
                                node("screens.Demo/toolbar/delete", Role::Button, "Delete items")
                                    .action(Action::Click)
                                    .enabled(false),
                            ),
                    ),
            ),
        );
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains("class=\"btn btn--primary\""));
        assert!(html.contains("Create item</button>"));
        assert!(html.contains("class=\"btn btn--secondary\" type=\"button\" data-node=\"screens.Demo/toolbar/delete\" disabled"));
        assert!(html.contains("<h1 class=\"display\">Demo</h1>"));
        assert!(html.contains("--bg-canvas: #FFFFFF"));
        assert!(html.contains("--accent-dot: #0070F3"));
    }

    #[test]
    fn renders_inputs_combobox_checkbox_and_dialog_error() {
        let mut input = node("dialog.Form/title", Role::TextInput, "Title").value("");
        input.state = NodeState {
            required: true,
            invalid: Some("title cannot be empty".into()),
            ..NodeState::default()
        };
        let select = node("dialog.Form/priority", Role::Combobox, "Priority")
            .value("High")
            .description("Options: Low, Normal, High");
        let mut checkbox = node("dialog.Form/done", Role::Checkbox, "Done");
        checkbox.state.checked = Some(true);
        let dialog = node("dialog.Form", Role::Dialog, "Create item").children(vec![
            input,
            select,
            checkbox,
            node("dialog.Form/primary", Role::Button, "Save").action(Action::Click),
            node("dialog.Form/cancel", Role::Button, "Cancel").action(Action::Click),
        ]);
        let tree = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
            node("screens.Demo", Role::Screen, "Demo").child(node(
                "screens.Demo/heading",
                Role::Heading,
                "Demo",
            )),
            dialog,
        ]));
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains("class=\"input is-invalid\""));
        assert!(html.contains("aria-invalid=\"true\""));
        assert!(html.contains("title cannot be empty"));
        assert!(html.contains("class=\"select\""));
        assert!(html.contains("Options: Low, Normal, High"));
        assert!(html.contains("class=\"checkbox is-checked\""));
        assert!(html.contains("aria-modal=\"true\""));
        assert!(html.contains("class=\"dialog-eyebrow\""));
        // Dialog buttons: secondary (Cancel) comes before primary (Save).
        let cancel_pos = html.find("Cancel</button>").unwrap();
        let save_pos = html.find("Save</button>").unwrap();
        assert!(cancel_pos < save_pos);
    }

    #[test]
    fn renders_icon_button_drawer_tooltip_scrollbar_and_empty_state() {
        let add = node("gallery/add", Role::IconButton, "Create task")
            .value("plus")
            .description("primary lg")
            .action(Action::Click)
            .child(node("gallery/add/tip", Role::Tooltip, "Create task"));
        let busy = node("gallery/refresh", Role::IconButton, "Refresh")
            .value("refresh")
            .busy(true);
        let disabled = node("gallery/locked", Role::IconButton, "Locked")
            .value("trash")
            .enabled(false);

        let drawer = node("drawer.Filters", Role::Drawer, "Filters & view").children(vec![
            node("drawer.Filters/intro", Role::Text, "Refine the table."),
            node("drawer.Filters/status", Role::Combobox, "Status")
                .value("Open")
                .description("Options: All, Open, Done"),
            node("drawer.Filters/cancel", Role::Button, "Cancel").action(Action::Click),
        ]);

        let card = node("gallery/card", Role::Card, "More").children(vec![
            node("gallery/row", Role::Row, "Row").children(vec![add, busy, disabled]),
            node("gallery/tip-bottom", Role::Tooltip, "Click to dismiss").description("bottom"),
            node("gallery/scroll-v", Role::Scrollbar, "Vertical scroll").value("0.5"),
            node("gallery/scroll-h", Role::Scrollbar, "Horizontal scroll")
                .description("horizontal")
                .value("0.25"),
            node("gallery/empty", Role::Empty, "No tasks yet")
                .description("Create your first task.")
                .child(
                    node("gallery/empty/action", Role::Button, "Create task").action(Action::Click),
                ),
        ]);

        let tree = SemanticTree::new(node("app", Role::Window, "Trel").children(vec![
                node("screens.Demo", Role::Screen, "Demo")
                    .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                    .child(card),
                drawer,
            ]));
        let html = render_document(&tree, &RenderOptions::default());

        // IconButton: variants, tooltip anchoring, busy spinner, disabled state.
        assert!(html.contains("class=\"icon-btn icon-btn--primary icon-btn--lg\""));
        assert!(html.contains("aria-label=\"Create task\""));
        assert!(html.contains("aria-describedby=\"n-gallery-add-tip\""));
        assert!(html.contains("class=\"tip-anchor\""));
        assert!(html.contains(
            "class=\"tip-bubble tip-bubble--top\" role=\"tooltip\" id=\"n-gallery-add-tip\""
        ));
        assert!(html.contains("aria-busy=\"true\""));
        assert!(html.contains("class=\"icon-btn is-loading\""));
        assert!(html.contains("data-node=\"gallery/locked\" title=\"Locked\" disabled"));
        // Tooltip specimen.
        assert!(html.contains("class=\"tip-specimen\""));
        assert!(html.contains("tip-bubble--bottom tip-bubble--static"));
        // Scrollbar: thumb position derived from value (36% thumb, offset = ratio * 64%).
        assert!(html.contains("class=\"scrollbar scrollbar--v\""));
        assert!(html.contains("aria-orientation=\"vertical\""));
        assert!(html.contains("aria-valuenow=\"50\""));
        assert!(html.contains("style=\"top:32%;\""));
        assert!(html.contains("class=\"scrollbar scrollbar--h\""));
        assert!(html.contains("style=\"left:16%;\""));
        // Empty state with action child.
        assert!(html.contains("class=\"empty-state\""));
        assert!(html.contains("No tasks yet"));
        assert!(html.contains("Create your first task."));
        assert!(html.contains("class=\"empty-actions\""));
        // Drawer overlay rendered at window level with scrim and labelled dialog.
        assert!(html.contains("class=\"drawer-scrim\""));
        assert!(html.contains("class=\"drawer-wrap\""));
        assert!(html.contains(
            "class=\"drawer\" role=\"dialog\" aria-modal=\"true\" aria-label=\"Filters &amp; view\""
        ));
        assert!(html.contains("FILTERS"));
        assert!(html.contains("Refine the table."));
    }

    #[test]
    fn interactive_mode_embeds_client_script_and_action_hooks() {
        let mut toast = node("screens.Demo/toast", Role::Toast, "Deleted 1 task");
        toast.role = Role::Toast;
        let row = node("screens.Demo/table/row/1", Role::Row, "First item")
            .child(
                node("screens.Demo/table/row/1/title", Role::Cell, "Title")
                    .value("First")
                    .action(Action::SetText),
            )
            .child(
                node(
                    "screens.Demo/table/row/1/priority",
                    Role::Combobox,
                    "Priority",
                )
                .value("High")
                .description("Options: Low, Normal, High"),
            );
        let table = node("screens.Demo/table", Role::Table, "Demo").children(vec![
            node(
                "screens.Demo/table/header/title",
                Role::ColumnHeader,
                "Title",
            )
            .action(Action::Click),
            node(
                "screens.Demo/table/header/priority",
                Role::ColumnHeader,
                "Priority",
            ),
            row,
        ]);
        let tree = SemanticTree::new(
            node("app", Role::Window, "Demo").child(
                node("screens.Demo", Role::Screen, "Demo")
                    .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                    .child(
                        node("screens.Demo/toolbar", Role::Toolbar, "Demo toolbar").child(
                            node("screens.Demo/toolbar/new", Role::Button, "Create item")
                                .action(Action::Click),
                        ),
                    )
                    .child(table)
                    .child(toast),
            ),
        );

        let interactive = RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        };
        let html = render_document(&tree, &interactive);
        assert!(html.contains("<body class=\"trel is-live\">"));
        assert!(html.contains("<script>"));
        assert!(html.contains("fetch('/action'"));
        assert!(html.contains(".inline-edit"));
        assert!(html.contains("data-options=\"Options: Low, Normal, High\""));
        assert!(html.contains("data-value=\"First\""));
        assert!(html.contains("class=\"toast\" role=\"status\" data-node=\"screens.Demo/toast\""));
        assert!(html.contains("class=\"trel is-live\"") || html.contains("trel is-live"));

        let static_html = render_document(&tree, &RenderOptions::default());
        assert!(static_html.contains("<body class=\"trel\">"));
        assert!(!static_html.contains("<script>"));
        assert!(!static_html.contains("fetch('/action'"));
    }

    #[test]
    fn renders_extended_component_set_from_node_state() {
        let mut textarea = node("gallery/desc", Role::Textarea, "Description").value("Hello");
        textarea.state = NodeState {
            invalid: Some("Too short".into()),
            ..NodeState::default()
        };
        let card = node("gallery/card", Role::Card, "Components")
            .description("wide")
            .children(vec![
                node("gallery/btn", Role::Button, "Create task")
                    .action(Action::Click)
                    .busy(true),
                node("gallery/switch", Role::Switch, "Compact density").checked(true),
                node("gallery/radio", Role::Radio, "Normal").checked(true),
                textarea,
                node("gallery/tag", Role::Tag, "All")
                    .selected(true)
                    .description("ink"),
                node("gallery/progress", Role::Progress, "Build").value("64"),
                node("gallery/progress2", Role::Progress, "Sync"),
                node("gallery/spinner", Role::Spinner, "Loading").description("lg"),
                node("gallery/skeleton", Role::Skeleton, "Title")
                    .description("title")
                    .value("46%"),
                node("gallery/avatar", Role::Avatar, "Ada Lovelace"),
                node("gallery/tabs", Role::TabList, "Sections").children(vec![
                    node("gallery/tab1", Role::Tab, "Overview").selected(true),
                    node("gallery/tab2", Role::Tab, "Billing").enabled(false),
                ]),
                node("gallery/banner", Role::Banner, "Syncing")
                    .description("inverse")
                    .busy(true)
                    .value("Timer effects run on the virtual clock."),
            ]);
        let tree = SemanticTree::new(
            node("app", Role::Window, "Trel").child(
                node("screens.Components", Role::Screen, "Components")
                    .child(node(
                        "screens.Components/heading",
                        Role::Heading,
                        "Components",
                    ))
                    .child(card),
            ),
        );
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains("<h1 class=\"display\">Components</h1>"));
        assert!(html.contains("class=\"card card--wide\""));
        assert!(html.contains("class=\"btn btn--primary is-loading\""));
        assert!(html.contains("class=\"btn-spinner\""));
        assert!(html.contains("aria-busy=\"true\""));
        assert!(html.contains("class=\"switch is-on\""));
        assert!(html.contains("role=\"switch\" aria-checked=\"true\""));
        assert!(html.contains("class=\"radio is-checked\""));
        assert!(html.contains("class=\"radio-dot\""));
        assert!(html.contains("class=\"textarea is-invalid\""));
        assert!(html.contains("Too short"));
        assert!(html.contains("class=\"tag is-selected\""));
        assert!(html.contains("aria-valuenow=\"64\""));
        assert!(html.contains("style=\"width:64%\""));
        assert!(html.contains("class=\"progress is-indeterminate\""));
        assert!(html.contains("class=\"spinner spinner--lg\""));
        assert!(html.contains("class=\"skeleton skeleton--title\""));
        assert!(html.contains("style=\"width:46%\""));
        assert!(html.contains("class=\"avatar\""));
        assert!(html.contains(">AL</span>"));
        assert!(html.contains("class=\"tabs\""));
        assert!(html.contains("aria-selected=\"true\""));
        assert!(html.contains("data-node=\"gallery/tab2\" disabled"));
        assert!(html.contains("class=\"banner banner--inverse is-busy\""));
        assert!(html.contains("banner-spinner"));
    }

    #[test]
    fn renders_table_rows_badges_and_empty_state() {
        let header = |label: &str, sortable: bool| {
            let mut h = node(
                &format!("screens.Demo/table/header/{}", label.to_lowercase()),
                Role::ColumnHeader,
                label,
            );
            if sortable {
                h = h
                    .action(Action::Click)
                    .source("/patterns/Demo/table/columns/1");
            }
            h
        };
        let row = node("screens.Demo/table/row/1", Role::Row, "First item")
            .selected(true)
            .origin(Origin::app_data("store:demo"))
            .child({
                let mut c = node("screens.Demo/table/row/1/done", Role::Checkbox, "Done");
                c.state.checked = Some(true);
                c.action(Action::Click)
            })
            .child(
                node("screens.Demo/table/row/1/title", Role::Cell, "Title")
                    .value("First <item>")
                    .action(Action::SetText),
            )
            .child(
                node(
                    "screens.Demo/table/row/1/priority",
                    Role::Combobox,
                    "Priority",
                )
                .value("High")
                .action(Action::SetValue),
            )
            .child(
                node("screens.Demo/table/row/1/due", Role::Cell, "Due")
                    .value("2026-12-25")
                    .action(Action::SetText),
            )
            .child(
                node("screens.Demo/table/row/1/edit", Role::Button, "Edit item")
                    .action(Action::Click),
            );
        let table = node("screens.Demo/table", Role::Table, "Demo").children(vec![
            header("Done", false),
            {
                let mut h = header("Title", true);
                h.value = Some("asc".into());
                h
            },
            header("Priority", true),
            header("Due", false),
            row,
        ]);
        let tree = SemanticTree::new(
            node("app", Role::Window, "Demo").child(
                node("screens.Demo", Role::Screen, "Demo")
                    .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                    .child(table),
            ),
        );
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains("First &lt;item&gt;"));
        assert!(!html.contains("First <item>"));
        assert!(html.contains("class=\"row is-selected\""));
        assert!(html.contains("class=\"badge\""));
        assert!(html.contains("dot--ink"));
        assert!(html.contains("class=\"checkbox is-checked\""));
        assert!(html.contains("cell-mono\""));
        assert!(html.contains("class=\"sort\""));
        assert!(html.contains("class=\"is-active\""));
        assert!(html.contains("1 row · 1 selected"));
        // Extra header cell for the action column keeps header/body column counts aligned.
        assert!(html.contains("<th scope=\"col\" class=\"col-action\" aria-hidden=\"true\"></th>"));

        let empty = SemanticTree::new(
            node("app", Role::Window, "Demo").child(
                node("screens.Demo", Role::Screen, "Demo")
                    .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                    .child(
                        node("screens.Demo/table", Role::Table, "Demo").children(vec![
                            header("Title", false),
                            node("screens.Demo/table/empty", Role::Status, "No items yet."),
                        ]),
                    ),
            ),
        );
        let html = render_document(&empty, &RenderOptions::default());
        assert!(html.contains("class=\"empty-row\""));
        assert!(html.contains("No items yet."));
        assert!(html.contains("0 rows · 0 selected"));
    }
}
