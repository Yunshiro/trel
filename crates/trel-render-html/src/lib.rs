//! `trel-render-html`: a self-contained HTML/CSS preview renderer for the semantic tree,
//! styled with the built-in Geist Light design tokens from `trel-theme`.
//!
//! This is the visual preview layer of the MVP: the same semantic tree that agents observe
//! and tests assert on is rendered into a static, interactive (hover/focus/active) page.
//! It is not the GPU renderer — there is no font shaping or layout solver here — but every
//! control, state and disabled/selected/checked flag comes straight from the semantic nodes.

use std::fmt::Write as _;
use trel_core::{Action, Node, Role, SemanticTree};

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
        "refresh" => r#"<path d="M20 12a8 8 0 1 1-2.3-5.6M20 4v5h-5"/>"#,
        "external" => {
            r#"<path d="M14 4h6v6M20 4l-9 9M10 6H5a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-5"/>"#
        }
        "menu" => r#"<path d="M4 7h16M4 12h16M4 17h16"/>"#,
        "inbox" => {
            r#"<path d="M4 13l2.2-7h11.6L20 13v6H4v-6z"/><path d="M4 13h4.6l1.2 2.2h4.4L15.4 13H20"/>"#
        }
        _ => r#"<path d="M5 12h14M12 5v14"/>"#,
    };
    format!(
        r#"<svg width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{body}</svg>"#
    )
}

fn tooltip_placement(node: &Node) -> &'static str {
    match node.description.as_deref() {
        Some("bottom") => "bottom",
        Some("left") => "left",
        Some("right") => "right",
        _ => "top",
    }
}

fn render_tooltip_bubble(node: &Node, static_specimen: bool) -> String {
    let placement = tooltip_placement(node);
    let anchor = if static_specimen {
        " tip-bubble--static"
    } else {
        ""
    };
    format!(
        r#"<span class="tip-bubble tip-bubble--{placement}{anchor}" role="tooltip" id="{}" data-node="{}">{}</span>"#,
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
    format!(
        r#"<div class="{track_class}" role="scrollbar" aria-label="{label}" aria-orientation="{orientation}" aria-valuenow="{pct:.0}" aria-valuemin="0" aria-valuemax="100" data-node="{id}"><div class="{thumb_class}" style="{position}"></div></div>"#,
        label = escape_html(&node.label),
        pct = ratio * 100.0,
        id = escape_html(&node.id)
    )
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
    let rows: Vec<&Node> = node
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

    let mut out = String::new();
    out.push_str(r#"<table class="table" role="grid">"#);
    out.push_str("<thead><tr>");
    for i in 0..column_count {
        let kind = kinds.get(i).copied().unwrap_or("");
        match headers.get(i) {
            Some(header) => {
                let sortable = header.actions.contains(&Action::Click);
                let mut th_class = kind.to_string();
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
                let _ = write!(out, r#"<th scope="col" class="{th_class}">{content}</th>"#);
            }
            None => {
                let _ = write!(
                    out,
                    r#"<th scope="col" class="{kind}" aria-hidden="true"></th>"#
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
            r#"<tr class="empty-row"><td colspan="{column_count}"><div class="empty"><span class="empty-mark" aria-hidden="true"></span>{}</div></td></tr>"#,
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
            let _ = write!(
                out,
                r#"<tr class="{classes}" style="--i:{index}" data-node="{}">"#,
                escape_html(&row.id)
            );
            for cell in &row.children {
                out.push_str(&render_cell(cell));
            }
            out.push_str("</tr>");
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
    let error = invalid
        .map(|message| {
            format!(
                r#"<div class="field-error" role="alert"><span class="err-mark" aria-hidden="true"></span><span>{}</span></div>"#,
                escape_html(&message)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<div class="field"><div class="field-row"><label class="field-label" for="{id}">{label}{required_mark}</label>{hint}</div><input class="input{invalid_class}" id="{id}" type="text" value="{value}"{placeholder}{required}{aria_invalid} autocomplete="off" spellcheck="false" data-node="{node_id}">{error}</div>"#,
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
    format!(
        r#"<div class="toast" role="status" data-node="{}"><span class="dot dot--live" aria-hidden="true"></span><span class="toast-text">{}</span><span class="toast-hint">click to dismiss</span></div>"#,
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
    let size = match node.description.as_deref() {
        Some("sm") => " avatar--sm",
        Some("lg") => " avatar--lg",
        _ => "",
    };
    format!(
        r#"<span class="avatar{size}" role="img" aria-label="{label}" title="{label}" data-node="{id}">{initials}</span>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        initials = escape_html(&initials(&node.label))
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
    let items: String = node.children.iter().map(render_component).collect();
    format!(r#"<div class="stack" role="list">{items}</div>"#)
}

fn render_list_item(node: &Node) -> String {
    let inner = if node.children.is_empty() {
        render_text_node(node)
    } else {
        node.children.iter().map(render_component).collect()
    };
    format!(r#"<div class="stack-item" role="listitem">{inner}</div>"#)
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
        Role::Separator => r#"<hr class="separator">"#.to_string(),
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
                Role::Heading | Role::Dialog | Role::Drawer | Role::Toast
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
    let toolbar = screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Toolbar));
    let table = screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Table));
    let toast = screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Toast));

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

    let toast_html = toast.map(render_toast).unwrap_or_default();
    let dialog_html = dialog.map(render_dialog).unwrap_or_default();
    let drawer_html = drawer.map(render_drawer).unwrap_or_default();
    let fonts = "https://fonts.googleapis.com/css2?family=Geist:wght@400;500;600;700&family=Geist+Mono:wght@400;500&family=Noto+Sans+SC:wght@400;500;600;700&display=swap";

    let mut html = String::with_capacity(32 * 1024);
    html.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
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
    html.push_str(BASE_CSS);
    html.push_str("</style>\n</head>\n");
    if options.interactive {
        html.push_str("<body class=\"trel is-live\">\n");
    } else {
        html.push_str("<body class=\"trel\">\n");
    }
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
.toast {
  position: fixed;
  left: 50%;
  bottom: 28px;
  transform: translateX(-50%);
  z-index: 60;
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
    if (!target && !hadDialog) target = document.querySelector('.dialog .input, .dialog .textarea, .drawer .input, .drawer .textarea');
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
    if (target.matches('.btn, .icon-btn')) {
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
  document.addEventListener('change', (event) => {
    const target = event.target;
    if (target && target.matches && target.matches('input.input[data-node], textarea.textarea[data-node]')) {
      const node = target.getAttribute('data-node');
      const value = target.value;
      enqueue(() => postAction(node, 'set-text', value));
    }
  });
  document.addEventListener('keydown', (event) => {
    const target = event.target;
    if (event.key === 'Enter' && target && target.matches && target.matches('input.input[data-node]')) {
      event.preventDefault();
      target.blur();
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
