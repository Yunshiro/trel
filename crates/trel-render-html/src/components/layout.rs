//! Renderer functions for the `layout` component group.

use super::*;
use crate::util::*;
pub(crate) fn render_toolbar(node: &Node) -> String {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for child in &node.children {
        match child.role {
            Role::Button => left.push(render_component(child)),
            Role::Combobox => right.push(crate::style::apply_node_style(
                child,
                render_select_inline(child),
            )),
            _ => left.push(crate::style::apply_node_style(child, render_generic(child))),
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
    let props = node.compile_props();
    let alignment = props.alignment();
    let (align_items, justify_items) =
        alignment_pair(alignment.as_token()).unwrap_or(("start", "start"));
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-stack" style="align-items:{align_items};justify-items:{justify_items};" role="group"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_positioned(node: &Node) -> String {
    let props = node.compile_props();
    let alignment = props.alignment();
    let (align_self, justify_self) =
        alignment_pair(alignment.as_token()).unwrap_or(("start", "start"));
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-positioned" style="align-self:{align_self};justify-self:{justify_self};" data-node="{}">{body}</div>"#,
        escape_html(&node.id)
    )
}

pub(crate) fn render_grid(node: &Node) -> String {
    let fallback = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let grid = node.compile_props().grid_props(fallback);
    let cols = grid.columns;
    let gap = grid.gap;
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-grid" style="grid-template-columns:repeat({cols},minmax(0,1fr));gap:{gap}px;" role="group"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_wrap(node: &Node) -> String {
    let wrap = node.compile_props().wrap_props();
    let gap = wrap.gap;
    let align = match wrap.alignment {
        WrapAlignment::Start => "flex-start",
        WrapAlignment::End => "flex-end",
        WrapAlignment::Center => "center",
    };
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-wrap" style="gap:{gap}px;align-items:{align};" role="group"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_padding(node: &Node) -> String {
    let fallback = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let padding = node.compile_props().padding(fallback);
    let top = padding.top;
    let right = padding.right;
    let bottom = padding.bottom;
    let left = padding.left;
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
    let fallback = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let scroll = node.compile_props().scroll_props(fallback);
    let horizontal = scroll.horizontal;
    let style = if horizontal {
        match scroll.max_width {
            Some(w) => format!("max-width:{w}px;"),
            None => String::new(),
        }
    } else {
        let max_h = scroll.max_height.unwrap_or(240);
        format!("max-height:{max_h}px;")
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
    if node.compile_props().has_flag("vertical") {
        format!(
            r#"<span class="separator separator--v" role="separator" aria-orientation="vertical" data-node="{id}"></span>"#
        )
    } else {
        format!(r#"<hr class="separator" role="separator" data-node="{id}">"#)
    }
}
