//! Renderer functions for the `controls` component group.

use super::*;
use crate::icons::*;
use crate::util::*;
pub(crate) fn render_button(node: &Node, small: bool) -> String {
    let small = small || node.compile_props().has_flag("small");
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
    let action_attr = declared_action_attr(node, Action::Click);
    let aria_busy = if busy { r#" aria-busy="true""# } else { "" };
    let spinner = if busy {
        r#"<span class="btn-spinner" aria-hidden="true"></span>"#
    } else {
        ""
    };
    format!(
        r#"<button class="{classes}" type="button"{action_attr} data-node="{}"{disabled}{aria_busy}>{spinner}{}</button>"#,
        escape_html(&node.id),
        escape_html(&node.label)
    )
}

/// Square icon-only button. `label` is the accessible name (and native tooltip), `value` is the
/// icon name, `description` accepts space-separated tokens: `primary`, `ghost`, `sm`, `lg`.
/// A `tooltip` child switches from the native tooltip to a styled hover/focus bubble.
pub(crate) fn render_icon_button(node: &Node) -> String {
    let tokens = node.compile_props();
    let mut classes = String::from("icon-btn");
    if tokens.has_flag("primary") {
        classes.push_str(" icon-btn--primary");
    } else if tokens.has_flag("ghost") {
        classes.push_str(" icon-btn--ghost");
    }
    if tokens.has_flag("sm") {
        classes.push_str(" icon-btn--sm");
    } else if tokens.has_flag("lg") {
        classes.push_str(" icon-btn--lg");
    }
    let size = if tokens.has_flag("sm") {
        15
    } else if tokens.has_flag("lg") {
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
    let action_attr = declared_action_attr(node, Action::Click);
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
        r#"<button class="{classes}" type="button"{action_attr} aria-label="{}" data-node="{}"{title}{described}{disabled}{aria_busy}>{glyph}</button>"#,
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
pub(crate) fn render_scrollbar(node: &Node) -> String {
    let horizontal = node.compile_props().has_flag("horizontal");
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

pub(crate) fn render_switch_choice(node: &Node) -> String {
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
        r#"<div class="choice choice--switch"><div class="choice-main"><span class="choice-label">{label}</span>{description}</div><button class="{classes}" type="button" role="switch" aria-checked="{checked}" aria-label="{label}"{action_attr} data-node="{id}"{disabled}><span class="switch-knob" aria-hidden="true"></span></button></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        action_attr = declared_action_attr(node, Action::Click),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_checkbox_choice(node: &Node) -> String {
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
        r#"<div class="choice"><button class="{classes}" type="button" role="checkbox" aria-checked="{checked}" aria-label="{label}"{action_attr} data-node="{id}"{disabled}>{check}</button><div class="choice-main"><span class="choice-label">{label}</span>{description}</div></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        action_attr = declared_action_attr(node, Action::Click),
        disabled = control_disabled(node)
    )
}

pub(crate) fn render_radio_choice(node: &Node) -> String {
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
        r#"<div class="choice"><button class="{classes}" type="button" role="radio" aria-checked="{checked}" aria-label="{label}"{action_attr} data-node="{id}"{disabled}><span class="radio-dot" aria-hidden="true"></span></button><div class="choice-main"><span class="choice-label">{label}</span>{description}</div></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        action_attr = declared_action_attr(node, Action::Click),
        disabled = control_disabled(node)
    )
}
