//! Renderer functions for the `layout` component group.

use super::*;
use crate::util::*;
pub(crate) fn render_toolbar(node: &Node) -> String {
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
        r#"<div class="toolbar" role="toolbar" aria-label="{label}" data-node="{id}"><div class="toolbar-group">{left}</div><div class="toolbar-group toolbar-group--end">{right}</div></div>"#,
        label = escape_html(&node.label),
        id = escape_html(&node.id),
        left = left.join(""),
        right = right.join("")
    )
}

pub(crate) fn render_stack(node: &Node) -> String {
    let tokens = node.parse_props();
    let (align_items, justify_items) = tokens
        .raw_tokens()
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

pub(crate) fn render_positioned(node: &Node) -> String {
    let tokens = node.parse_props();
    let (align_self, justify_self) = tokens
        .raw_tokens()
        .iter()
        .find_map(|token| alignment_pair(token))
        .unwrap_or(("start", "start"));
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-positioned" style="align-self:{align_self};justify-self:{justify_self};" data-node="{}">{body}</div>"#,
        escape_html(&node.id)
    )
}

pub(crate) fn render_grid(node: &Node) -> String {
    let tokens = node.parse_props();
    let cols = tokens
        .u32("cols")
        .or_else(|| {
            node.value
                .as_deref()
                .and_then(|v| v.trim().parse::<u32>().ok())
        })
        .unwrap_or(2)
        .clamp(1, 12);
    let gap = tokens.u32("gap").unwrap_or(12).clamp(0, 96);
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-grid" style="grid-template-columns:repeat({cols},minmax(0,1fr));gap:{gap}px;" role="group"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_wrap(node: &Node) -> String {
    let tokens = node.parse_props();
    let gap = tokens.u32("gap").unwrap_or(12).clamp(0, 96);
    let align = if tokens.has_flag("start") {
        "flex-start"
    } else if tokens.has_flag("end") {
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

pub(crate) fn render_padding(node: &Node) -> String {
    let tokens = node.parse_props();
    let base = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .or_else(|| tokens.u32("p"))
        .unwrap_or(12)
        .clamp(0, 256);
    let px = tokens.u32("px").unwrap_or(base).clamp(0, 256);
    let py = tokens.u32("py").unwrap_or(base).clamp(0, 256);
    let top = tokens.u32("pt").unwrap_or(py).clamp(0, 256);
    let right = tokens.u32("pr").unwrap_or(px).clamp(0, 256);
    let bottom = tokens.u32("pb").unwrap_or(py).clamp(0, 256);
    let left = tokens.u32("pl").unwrap_or(px).clamp(0, 256);
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-padding" style="padding:{top}px {right}px {bottom}px {left}px;" data-node="{}">{body}</div>"#,
        escape_html(&node.id)
    )
}

pub(crate) fn render_spacer(node: &Node) -> String {
    format!(
        r#"<div class="trel-spacer" aria-hidden="true" data-node="{}"></div>"#,
        escape_html(&node.id)
    )
}

pub(crate) fn render_scroll(node: &Node) -> String {
    let tokens = node.parse_props();
    let horizontal = tokens.has_flag("horizontal");
    let fallback = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let style = if horizontal {
        let max_w = tokens.u32("max-w").or(fallback);
        match max_w {
            Some(w) => format!("max-width:{}px;", w.clamp(32, 4096)),
            None => String::new(),
        }
    } else {
        let max_h = tokens.u32("max-h").or(fallback).unwrap_or(240);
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

pub(crate) fn render_separator(node: &Node) -> String {
    let id = escape_html(&node.id);
    if node.parse_props().has_flag("vertical") {
        format!(
            r#"<span class="separator separator--v" role="separator" aria-orientation="vertical" data-node="{id}"></span>"#
        )
    } else {
        format!(r#"<hr class="separator" role="separator" data-node="{id}">"#)
    }
}
