//! Renderer functions for the `navigation` component group.

use super::*;
use crate::icons::*;
use crate::util::*;
pub(crate) fn render_breadcrumb(node: &Node) -> String {
    let total = node.children.len();
    let mut items = String::new();
    for (index, child) in node.children.iter().enumerate() {
        let last = index + 1 == total;
        let label = escape_html(&child.label);
        let current_attr = if last { r#" aria-current="page""# } else { "" };
        let content = if last {
            format!(r#"<span class="trel-crumb is-current"{current_attr}>{label}</span>"#)
        } else if action_declared(child, Action::Click) {
            format!(
                r#"<button class="trel-crumb" type="button" data-trel-action="click" data-node="{}"{current_attr}>{label}</button>"#,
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

fn render_tree_node_at(node: &Node, level: u32, first: &mut bool) -> String {
    let has_children = !node.children.is_empty();
    let expanded = node.state.expanded != Some(false);
    let tabindex = if *first && node.state.enabled {
        *first = false;
        "0"
    } else {
        "-1"
    };
    let children = if !has_children {
        String::new()
    } else {
        let nested: String = node
            .children
            .iter()
            .map(|child| render_tree_node_at(child, level + 1, first))
            .collect();
        if expanded {
            format!(r#"<ul class="trel-tree-group" role="group">{nested}</ul>"#)
        } else {
            format!(r#"<ul class="trel-tree-group" role="group" hidden>{nested}</ul>"#)
        }
    };
    let expanded_attr = if has_children {
        format!(r#" aria-expanded="{expanded}""#)
    } else {
        String::new()
    };
    let action_attr = preferred_action_attr(node, &[Action::Click, Action::Select]);
    let disabled_class = if node.state.enabled {
        ""
    } else {
        " is-disabled"
    };
    let tree_props = node.compile_props();
    let free_text = tree_props.free_text();
    let desc = if free_text.is_empty() {
        String::new()
    } else {
        format!(
            r#"<span class="trel-tree-desc">{}</span>"#,
            escape_html(free_text)
        )
    };
    let item = format!(
        r#"<li class="trel-tree-item{disabled_class}" role="treeitem" id="{dom_id}" tabindex="{tabindex}" aria-level="{level}"{action_attr} data-node="{id}" data-trel-tree-item{aria_disabled}{expanded_attr}><span class="trel-tree-label">{label}</span>{desc}{children}</li>"#,
        dom_id = dom_id(node),
        id = escape_html(&node.id),
        label = escape_html(&node.label),
        action_attr = action_attr,
        disabled_class = disabled_class,
        aria_disabled = aria_disabled(node)
    );
    crate::style::apply_node_style(node, item)
}

pub(crate) fn render_tree_view(node: &Node) -> String {
    let mut first = true;
    let items: String = node
        .children
        .iter()
        .map(|child| render_tree_node_at(child, 1, &mut first))
        .collect();
    format!(
        r#"<ul class="trel-tree" role="tree"{aria} data-node="{id}" data-trel-tree>{items}</ul>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_stepper(node: &Node) -> String {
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
        let step_props = child.compile_props();
        let free_text = step_props.free_text();
        let desc = if free_text.is_empty() {
            String::new()
        } else {
            format!(
                r#"<span class="trel-step-desc">{}</span>"#,
                escape_html(free_text)
            )
        };
        let marker = if index < current {
            icon_svg("check", 13)
        } else {
            format!("{}", index + 1)
        };
        let item = format!(
            r#"<li class="trel-step{state}" data-node="{}"><span class="trel-step-marker" aria-hidden="true">{marker}</span><span class="trel-step-text"><span class="trel-step-title">{}</span>{desc}</span></li>"#,
            escape_html(&child.id),
            escape_html(&child.label)
        );
        items.push_str(&crate::style::apply_node_style(child, item));
    }
    format!(
        r#"<ol class="trel-stepper"{aria} data-node="{id}">{items}</ol>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_refresh_indicator(node: &Node) -> String {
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

pub(crate) fn render_app_bar(node: &Node) -> String {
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

pub(crate) fn render_nav_item(child: &Node) -> String {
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
    let item = format!(
        r#"<button class="{class}" type="button"{action_attr} data-node="{id}"{current}{disabled}>{icon}<span>{label}</span></button>"#,
        id = escape_html(&child.id),
        action_attr = declared_action_attr(child, Action::Click),
        disabled = control_disabled(child),
        label = escape_html(&child.label)
    );
    crate::style::apply_node_style(child, item)
}

pub(crate) fn render_navigation_bar(node: &Node, vertical: bool) -> String {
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

pub(crate) fn render_navigation_drawer(node: &Node) -> String {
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

pub(crate) fn render_scaffold(node: &Node) -> String {
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-scaffold" data-node="{id}">{body}</div>"#,
        id = escape_html(&node.id)
    )
}
