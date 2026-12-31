//! Renderer functions for the `overlays` component group.

use super::*;
use crate::icons::*;
use crate::util::*;
pub(crate) fn tooltip_placement(node: &Node) -> &'static str {
    node.compile_props().tooltip_placement().as_str()
}

pub(crate) fn render_tooltip_bubble(node: &Node, static_specimen: bool) -> String {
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

pub(crate) fn render_tooltip(node: &Node) -> String {
    format!(
        r#"<div class="tip-specimen">{}</div>"#,
        render_tooltip_bubble(node, true)
    )
}

/// Side sheet overlay. `description = "left"` anchors it to the left; default is right.
pub(crate) fn render_drawer(node: &Node) -> String {
    let left = node.compile_props().has_flag("left");
    let wrap_class = if left {
        "drawer-wrap drawer-wrap--left"
    } else {
        "drawer-wrap"
    };
    let body: String = node.children.iter().map(render_component).collect();
    let eyebrow = escape_html(
        &node
            .id
            .strip_prefix("drawer.")
            .unwrap_or("drawer")
            .to_ascii_uppercase(),
    );
    format!(
        r#"<div class="drawer-scrim" aria-hidden="true"></div><div class="{wrap_class}"><aside class="drawer" role="dialog" aria-modal="true" aria-label="{label}" data-node="{id}"><header class="drawer-head"><div class="drawer-eyebrow"><span class="square-mark" aria-hidden="true"></span>{eyebrow}</div><h2 class="drawer-title">{label}</h2></header><div class="drawer-body">{body}</div></aside></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_dialog(node: &Node) -> String {
    let mut fields = String::new();
    let mut secondary = Vec::new();
    let mut primary = Vec::new();
    for child in &node.children {
        match child.role {
            Role::Button => {
                if is_primary(child) {
                    primary.push(render_component(child));
                } else {
                    secondary.push(render_component(child));
                }
            }
            Role::TextInput => fields.push_str(&render_component(child)),
            Role::Textarea => fields.push_str(&render_component(child)),
            Role::Combobox => fields.push_str(&render_component(child)),
            Role::Checkbox | Role::Switch => fields.push_str(&crate::style::apply_node_style(
                child,
                render_dialog_checkbox(child),
            )),
            Role::Heading => {}
            _ => fields.push_str(&render_component(child)),
        }
    }
    let eyebrow = escape_html(
        &node
            .id
            .strip_prefix("dialog.")
            .unwrap_or("dialog")
            .to_ascii_uppercase(),
    );
    let mut buttons = secondary;
    buttons.extend(primary);
    format!(
        r#"<div class="dialog-scrim" aria-hidden="true"></div><div class="dialog-wrap"><div class="dialog" role="dialog" aria-modal="true" aria-label="{label}" data-node="{id}"><div class="dialog-eyebrow"><span class="square-mark" aria-hidden="true"></span>{eyebrow}</div><h2 class="dialog-title">{label}</h2><div class="dialog-body">{fields}</div><div class="dialog-foot">{buttons}</div></div></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        buttons = buttons.join("")
    )
}

pub(crate) fn render_toast(node: &Node) -> String {
    let actions: String = node.children.iter().map(render_component).collect();
    let action_attr = declared_action_attr(node, Action::Click);
    let disabled_class = if node.state.enabled {
        ""
    } else {
        " is-disabled"
    };
    format!(
        r#"<div class="toast{disabled_class}" role="status"{action_attr} data-node="{}" aria-live="polite" aria-atomic="true"{aria_disabled}><span class="dot dot--live" aria-hidden="true"></span><span class="toast-text">{}</span>{actions}<span class="toast-hint">click to dismiss</span></div>"#,
        escape_html(&node.id),
        escape_html(&node.label),
        aria_disabled = aria_disabled(node)
    )
}

pub(crate) fn render_popup_menu(node: &Node) -> String {
    if node.state.expanded == Some(false) {
        return String::new();
    }
    let mut items = String::new();
    let first_enabled = node
        .children
        .iter()
        .find(|child| child.role == Role::Button && child.state.enabled)
        .map(|child| child.id.as_str());
    for child in &node.children {
        match child.role {
            Role::Button => {
                let meta_props = child.compile_props();
                let meta_text = meta_props.free_text();
                let meta = if meta_text.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<span class="trel-menu-meta">{}</span>"#,
                        escape_html(meta_text)
                    )
                };
                let tabindex = if first_enabled == Some(child.id.as_str()) {
                    "0"
                } else {
                    "-1"
                };
                let item = format!(
                    r#"<button class="trel-menu-item" type="button" role="menuitem" tabindex="{tabindex}"{action_attr} data-node="{}"{}><span>{}</span>{meta}</button>"#,
                    escape_html(&child.id),
                    control_disabled(child),
                    escape_html(&child.label),
                    action_attr = declared_action_attr(child, Action::Click)
                );
                items.push_str(&crate::style::apply_node_style(child, item));
            }
            Role::ListItem => {
                let meta_props = child.compile_props();
                let meta_text = meta_props.free_text();
                let meta = if meta_text.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<span class="trel-menu-meta">{}</span>"#,
                        escape_html(meta_text)
                    )
                };
                let item = format!(
                    r#"<div class="trel-menu-item trel-menu-item--static" role="menuitem"><span>{}</span>{meta}</div>"#,
                    escape_html(&child.label)
                );
                items.push_str(&crate::style::apply_node_style(child, item));
            }
            _ => items.push_str(&render_component(child)),
        }
    }
    format!(
        r#"<div class="trel-menu" role="menu" aria-orientation="vertical"{aria} data-node="{id}">{items}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_bottom_sheet(node: &Node) -> String {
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

pub(crate) fn render_loading_overlay(node: &Node) -> String {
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

pub(crate) fn render_confirm_dialog(node: &Node) -> String {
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

pub(crate) fn render_popover(node: &Node, hover_card: bool) -> String {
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
    let popover_mode = if hover_card { "hover" } else { "click" };
    format!(
        r#"<div class="{class}" role="dialog" tabindex="0" data-trel-popover="{popover_mode}" data-trel-popover-open="false"{aria} data-node="{id}">{title}{body}{children}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_command_palette(node: &Node) -> String {
    let palette_props = node.compile_props();
    let palette_text = palette_props.free_text();
    let placeholder = if palette_text.is_empty() {
        "Type a command…"
    } else {
        palette_text
    };
    let label = escape_html(if node.label.trim().is_empty() {
        "Command palette"
    } else {
        &node.label
    });
    let mut list = String::new();
    for child in &node.children {
        if child.role == Role::Button {
            let meta_props = child.compile_props();
            let meta_text = meta_props.free_text();
            let meta = if meta_text.is_empty() {
                String::new()
            } else {
                format!(
                    r#"<span class="trel-menu-meta">{}</span>"#,
                    escape_html(meta_text)
                )
            };
            let item = format!(
                r#"<button class="trel-menu-item" id="{item_id}" type="button" role="menuitem" tabindex="-1" data-trel-command-item data-node="{}"{action_attr}{}><span>{}</span>{meta}</button>"#,
                escape_html(&child.id),
                control_disabled(child),
                escape_html(&child.label),
                item_id = dom_id(child),
                action_attr = declared_action_attr(child, Action::Click)
            );
            list.push_str(&crate::style::apply_node_style(child, item));
        } else {
            list.push_str(&render_component(child));
        }
    }
    format!(
        r#"<div class="trel-command" role="dialog" aria-modal="true" aria-label="{label}" data-node="{id}" data-trel-command><div class="trel-command-input-wrap"><span class="trel-search-icon" aria-hidden="true">{icon}</span><input class="input trel-command-input" type="search" placeholder="{placeholder}" aria-label="{label}" role="combobox" aria-expanded="true" aria-autocomplete="list" aria-controls="{dom_id}-list" aria-activedescendant="" autocomplete="off" spellcheck="false" data-trel-command-input data-node="{id}"></div><div class="trel-command-list" id="{dom_id}-list" role="menu" aria-label="{label}" data-trel-command-list>{list}</div></div>"#,
        id = escape_html(&node.id),
        dom_id = dom_id(node),
        icon = icon_svg("search", 16),
        placeholder = escape_html(placeholder)
    )
}

pub(crate) fn render_context_menu(node: &Node) -> String {
    render_popup_menu(node).replacen(
        r#"class="trel-menu""#,
        r#"class="trel-menu trel-menu--context" data-trel-context-menu"#,
        1,
    )
}
