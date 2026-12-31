//! Renderer functions for the `display` component group.

use super::*;
use crate::icons::*;
use crate::util::*;
pub(crate) fn initials(label: &str) -> String {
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

/// Standalone empty state: title (`label`), supporting copy (`description`) and optional
/// action children (for example a primary button).
pub(crate) fn render_empty(node: &Node) -> String {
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

pub(crate) fn render_tag(node: &Node) -> String {
    let tokens = node.compile_props();
    let selected = node.state.selected;
    let mut classes = String::from("tag");
    if selected {
        classes.push_str(" is-selected");
    }
    let tone = if tokens.has_flag("ink") {
        "ink"
    } else if tokens.has_flag("slate") {
        "slate"
    } else if tokens.has_flag("low") {
        "low"
    } else if tokens.has_flag("live") {
        "live"
    } else {
        ""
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
    let action_attr = preferred_action_attr(node, &[Action::Click, Action::Select]);
    format!(
        r#"<span class="{classes}{disabled_class}"{action_attr} data-node="{}"{pressed}{aria_disabled}>{dot}{}</span>"#,
        escape_html(&node.id),
        escape_html(&node.label),
        disabled_class = if node.state.enabled {
            ""
        } else {
            " is-disabled"
        },
        aria_disabled = aria_disabled(node)
    )
}

pub(crate) fn render_progress(node: &Node) -> String {
    let label = escape_html(&node.label);
    let parsed = node
        .value
        .as_deref()
        .and_then(|v| v.trim().trim_end_matches('%').trim().parse::<f32>().ok())
        .map(|v| v.clamp(0.0, 100.0));
    if node.compile_props().has_flag("circular") {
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

pub(crate) fn render_spinner(node: &Node) -> String {
    let tokens = node.compile_props();
    let size = if tokens.has_flag("sm") {
        " spinner--sm"
    } else if tokens.has_flag("lg") {
        " spinner--lg"
    } else {
        ""
    };
    format!(
        r#"<span class="spinner{size}" role="progressbar" aria-label="{}" data-node="{}"></span>"#,
        escape_html(&node.label),
        escape_html(&node.id)
    )
}

pub(crate) fn render_skeleton(node: &Node) -> String {
    let tokens = node.compile_props();
    let shape = if tokens.has_flag("title") {
        " skeleton--title"
    } else if tokens.has_flag("circle") {
        " skeleton--circle"
    } else if tokens.has_flag("pill") {
        " skeleton--pill"
    } else if tokens.has_flag("block") {
        " skeleton--block"
    } else {
        " skeleton--line"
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

pub(crate) fn render_avatar(node: &Node) -> String {
    let tokens = node.compile_props();
    let size = if tokens.has_flag("sm") {
        " avatar--sm"
    } else if tokens.has_flag("lg") {
        " avatar--lg"
    } else {
        ""
    };
    let status = tokens
        .flags()
        .iter()
        .map(String::as_str)
        .find(|token| matches!(*token, "online" | "away" | "offline"))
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

pub(crate) fn render_banner(node: &Node) -> String {
    let inverse = node.compile_props().has_flag("inverse");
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

pub(crate) fn render_tab(node: &Node) -> String {
    render_tab_with_tabindex(node, 0)
}

fn render_tab_with_tabindex(node: &Node, tabindex: i32) -> String {
    let selected = node.state.selected;
    let mut classes = String::from("tab");
    if selected {
        classes.push_str(" is-selected");
    }
    format!(
        r#"<button class="{classes}" type="button" role="tab" aria-selected="{selected}" tabindex="{tabindex}" data-node="{}"{action_attr}{disabled}>{}</button>"#,
        escape_html(&node.id),
        escape_html(&node.label),
        action_attr = preferred_action_attr(node, &[Action::Click, Action::Select]),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_tab_list(node: &Node) -> String {
    let active = node
        .children
        .iter()
        .position(|child| child.role == Role::Tab && child.state.selected && child.state.enabled)
        .or_else(|| {
            node.children
                .iter()
                .position(|child| child.role == Role::Tab && child.state.enabled)
        })
        .unwrap_or(0);
    let tabs: String = node
        .children
        .iter()
        .enumerate()
        .map(|(index, child)| {
            if child.role == Role::Tab {
                crate::style::apply_node_style(
                    child,
                    render_tab_with_tabindex(child, if index == active { 0 } else { -1 }),
                )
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

pub(crate) fn render_card(node: &Node) -> String {
    let wide = node.compile_props().has_flag("wide");
    let class = if wide { "card card--wide" } else { "card" };
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<section class="{class}" data-node="{id}"><h3 class="card-title">{title}</h3><div class="card-body">{body}</div></section>"#,
        id = escape_html(&node.id),
        title = escape_html(&node.label)
    )
}

fn text_content(node: &Node) -> String {
    let mut content = escape_html(&node.label);
    if let Some(value) = &node.value {
        if !value.is_empty() {
            content.push(' ');
            content.push_str(&escape_html(value));
        }
    }
    content
}

pub(crate) fn render_text_node(node: &Node) -> String {
    format!(
        r#"<p class="body-text" data-node="{}">{}</p>"#,
        escape_html(&node.id),
        text_content(node)
    )
}

pub(crate) fn render_list(node: &Node) -> String {
    let tokens = node.compile_props();
    let virtual_list = tokens.has_flag("virtual");
    let max_h = tokens.int("max-h");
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

pub(crate) fn render_list_item(node: &Node) -> String {
    let tokens = node.compile_props();
    let mut classes = String::from("stack-item");
    if tokens.has_flag("swipe") {
        classes.push_str(" stack-item--swipe");
    }
    let free_text = tokens.free_text();
    let inner = if node.children.is_empty() {
        let mut html = render_text_node(node);
        if !free_text.is_empty() {
            html.push_str(&format!(
                r#"<p class="stack-item-desc">{}</p>"#,
                escape_html(free_text)
            ));
        }
        html
    } else {
        node.children.iter().map(render_component).collect()
    };
    let disabled_class = if node.state.enabled {
        ""
    } else {
        " is-disabled"
    };
    format!(
        r#"<div class="{classes}{disabled_class}" role="listitem"{action_attr} data-node="{}"{aria_disabled}>{inner}</div>"#,
        escape_html(&node.id),
        action_attr = preferred_action_attr(node, &[Action::Click, Action::Select]),
        aria_disabled = aria_disabled(node)
    )
}

pub(crate) fn render_badge(node: &Node) -> String {
    let tokens = node.compile_props();
    let dot = tokens.has_flag("dot");
    let mut tone = String::new();
    if tokens.has_flag("accent") {
        tone.push_str(" trel-badge--accent");
    } else if tokens.has_flag("muted") {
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

pub(crate) fn render_chip(node: &Node) -> String {
    let tokens = node.compile_props();
    let input = tokens.has_flag("input");
    let mut classes = String::from("trel-chip");
    for variant in ["filter", "choice", "input", "action"] {
        if tokens.has_flag(variant) {
            classes.push_str(&format!(" trel-chip--{variant}"));
        }
    }
    if node.state.selected {
        classes.push_str(" is-selected");
    }
    let interactive =
        !input && (node.actions.contains(&Action::Click) || tokens.has_flag("action"));
    let check = if node.state.selected {
        format!(
            r#"<span class="trel-chip-check" aria-hidden="true">{}</span>"#,
            icon_svg("check", 12)
        )
    } else {
        String::new()
    };
    let dismiss = if input || tokens.has_flag("dismissible") {
        if action_declared(node, Action::SetValue) {
            format!(
                r#"<button class="trel-chip-x" type="button" data-node="{}" data-trel-action="set-value" data-trel-arg="" aria-label="Remove {}">{}</button>"#,
                escape_html(&node.id),
                escape_html(&node.label),
                icon_svg("x", 12)
            )
        } else {
            format!(
                r#"<span class="trel-chip-x" aria-hidden="true">{}</span>"#,
                icon_svg("x", 12)
            )
        }
    } else {
        String::new()
    };
    if interactive {
        format!(
            r#"<button class="{classes}" type="button"{action_attr} data-node="{id}" aria-pressed="{selected}"{disabled}>{check}<span>{label}</span></button>"#,
            id = escape_html(&node.id),
            selected = node.state.selected,
            action_attr = declared_action_attr(node, Action::Click),
            disabled = control_disabled(node),
            label = escape_html(&node.label)
        )
    } else {
        format!(
            r#"<span class="{classes}{disabled_class}" data-node="{id}"{aria_disabled}>{check}<span>{label}</span>{dismiss}</span>"#,
            id = escape_html(&node.id),
            label = escape_html(&node.label),
            disabled_class = if node.state.enabled {
                ""
            } else {
                " is-disabled"
            },
            aria_disabled = aria_disabled(node)
        )
    }
}

pub(crate) fn render_upload(node: &Node) -> String {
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
    // Upload declares Drag and/or Click. Prefer `drag` (its argument carries the selected
    // file summary); fall back to `click`, and emit no action hook when neither is declared
    // or when the node is disabled.
    let upload_action = if !node.state.enabled {
        None
    } else if node.actions.contains(&Action::Drag) {
        Some(Action::Drag)
    } else if node.actions.contains(&Action::Click) {
        Some(Action::Click)
    } else {
        None
    };
    let action_attrs = upload_action
        .map(|action| format!(r#" data-trel-action="{}" tabindex="0""#, action.as_str()))
        .unwrap_or_default();
    let disabled_attr = if node.state.enabled {
        ""
    } else {
        r#" aria-disabled="true""#
    };
    let file_input = if upload_action.is_some() {
        r#"<input class="trel-upload-input" type="file" multiple data-trel-upload-input aria-hidden="true" tabindex="-1">"#
    } else {
        ""
    };
    format!(
        r#"<div class="trel-upload{disabled_class}" role="group"{aria} data-node="{id}" data-trel-upload{disabled_attr}{action_attrs}><span class="trel-upload-icon" aria-hidden="true">{icon}</span><span class="trel-upload-title">{label}</span>{desc}{file_input}{actions_html}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id),
        icon = icon_svg("upload", 22),
        label = escape_html(&node.label),
        disabled_class = if node.state.enabled {
            ""
        } else {
            " is-disabled"
        }
    )
}

pub(crate) fn render_statistic(node: &Node) -> String {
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

pub(crate) fn render_chart(node: &Node) -> String {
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

pub(crate) fn render_heatmap(node: &Node) -> String {
    let tokens = node.compile_props();
    let cols = tokens.int("cols").unwrap_or(7).clamp(1, 52);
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

pub(crate) fn render_code_viewer(node: &Node) -> String {
    let tokens = node.compile_props();
    let diff = tokens.has_flag("diff");
    let lang = tokens.text("lang").unwrap_or("");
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

pub(crate) fn render_timeline(node: &Node) -> String {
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

pub(crate) fn render_expansion_tile(node: &Node) -> String {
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
        r#"<div class="{classes}{disabled_class}" data-node="{id}"><button class="trel-expansion-head" type="button"{action_attr} data-node="{id}" aria-expanded="{expanded}"{disabled}><span class="trel-expansion-title">{label}</span>{subtitle}<span class="trel-expansion-chevron" aria-hidden="true">{chevron}</span></button>{body}</div>"#,
        id = escape_html(&node.id),
        label = escape_html(&node.label),
        action_attr = declared_action_attr(node, Action::Click),
        disabled = control_disabled(node),
        disabled_class = if node.state.enabled {
            ""
        } else {
            " is-disabled"
        },
        chevron = icon_svg("chevron-down", 16)
    )
}

pub(crate) fn render_tab_panel(node: &Node) -> String {
    let hidden = if node.state.selected { "" } else { " hidden" };
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-tabpanel" role="tabpanel"{aria} data-node="{id}"{hidden}>{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}
