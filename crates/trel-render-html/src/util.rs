//! Shared rendering helpers: numeric formatting, safe URL allowlists and date math.

use crate::escape_html;
use trel_core::*;

pub(crate) fn fmt_num(value: f64) -> String {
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

pub(crate) fn field_error_html(node: &Node) -> String {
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

pub(crate) const MONTH_NAMES: [&str; 12] = [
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

pub(crate) fn calendar_days_in_month(year: i32, month: u32) -> u32 {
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
pub(crate) fn calendar_weekday_monday(year: i32, month: u32, day: u32) -> u32 {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = year;
    let m = month.clamp(1, 12) as usize;
    if m < 3 {
        y -= 1;
    }
    let sunday_based = (y + y / 4 - y / 100 + y / 400 + OFFSETS[m - 1] + day as i32).rem_euclid(7);
    ((sunday_based + 6) % 7) as u32
}

pub(crate) fn parse_year_month(raw: &str) -> Option<(i32, u32)> {
    let (year_part, month_part) = raw.split_once('-')?;
    let year = year_part.parse::<i32>().ok()?;
    let month = month_part.parse::<u32>().ok()?;
    if (1..=9999).contains(&year) && (1..=12).contains(&month) {
        Some((year, month))
    } else {
        None
    }
}

pub(crate) fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    let next_year = total.div_euclid(12).clamp(1, 9999);
    let next_month = (total.rem_euclid(12) + 1) as u32;
    (next_year, next_month)
}

pub(crate) fn alignment_pair(token: &str) -> Option<(&'static str, &'static str)> {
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

pub(crate) fn aria_label_attr(node: &Node) -> String {
    if node.label.trim().is_empty() {
        String::new()
    } else {
        format!(r#" aria-label="{}""#, escape_html(&node.label))
    }
}

/// Only allow image sources that cannot execute script. Relative paths are allowed for
/// local preview assets; `javascript:`, `data:text/html`, protocol-relative URLs and other
/// schemes are rejected and render the fallback placeholder instead.
pub(crate) fn safe_image_src(raw: &str) -> Option<&str> {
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
pub(crate) fn safe_frame_src(raw: &str) -> Option<&str> {
    let src = raw.trim();
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(src)
    } else {
        None
    }
}

/// URL allowlist for video/audio media: http(s), relative paths and safe data:video.
pub(crate) fn safe_media_src(raw: &str) -> Option<&str> {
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

pub(crate) fn safe_link_href(raw: &str) -> Option<&str> {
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

pub(crate) fn parse_csv_numbers(value: Option<&str>) -> Vec<f64> {
    value
        .unwrap_or("")
        .split(',')
        .filter_map(|part| part.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .collect()
}

pub(crate) fn dom_id(node: &Node) -> String {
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

pub(crate) fn is_primary(node: &Node) -> bool {
    let label = node.label.to_ascii_lowercase();
    node.id.ends_with("/primary")
        || node.id.ends_with("/new")
        || label.starts_with("save")
        || label.starts_with("create")
        || label.starts_with("new ")
}

pub(crate) fn looks_like_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

pub(crate) fn column_kind(cell: &Node) -> &'static str {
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

pub(crate) fn badge_tone(value: &str) -> &'static str {
    match value.to_ascii_lowercase().as_str() {
        "high" => "ink",
        "normal" | "medium" => "slate",
        "low" => "low",
        _ => "slate",
    }
}

pub(crate) fn control_disabled(node: &Node) -> &'static str {
    if node.state.enabled {
        ""
    } else {
        " disabled"
    }
}

/// Whether a node declares `action` and is enabled to perform it.
pub(crate) fn action_declared(node: &Node, action: Action) -> bool {
    node.state.enabled && node.actions.contains(&action)
}

/// `data-trel-action="<action>"` when the node declares that action and is enabled,
/// otherwise empty. Interactive widgets only emit request hooks for declared actions.
pub(crate) fn declared_action_attr(node: &Node, action: Action) -> String {
    if action_declared(node, action) {
        format!(r#" data-trel-action="{}""#, action.as_str())
    } else {
        String::new()
    }
}

/// First declared, enabled action from `preferred` as a `data-trel-action` attribute.
pub(crate) fn preferred_action_attr(node: &Node, preferred: &[Action]) -> String {
    for action in preferred {
        if action_declared(node, *action) {
            return format!(r#" data-trel-action="{}""#, action.as_str());
        }
    }
    String::new()
}

/// `aria-disabled="true"` for custom (non-button/input) controls that cannot use `disabled`.
pub(crate) fn aria_disabled(node: &Node) -> &'static str {
    if node.state.enabled {
        ""
    } else {
        r#" aria-disabled="true""#
    }
}
