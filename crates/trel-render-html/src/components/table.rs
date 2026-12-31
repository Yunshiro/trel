//! Renderer functions for the `table` component group.

use super::*;
use crate::icons::*;
use crate::util::*;
pub(crate) fn render_cell(node: &Node) -> String {
    let html = match node.role {
        Role::Checkbox => {
            let checked = node.state.checked.unwrap_or(false);
            let disabled = if node.state.enabled { "" } else { " disabled" };
            let check = if checked { CHECK_SVG } else { "" };
            let mut classes = String::from("checkbox");
            if checked {
                classes.push_str(" is-checked");
            }
            format!(
                r#"<td class="col-check"><button class="{classes}" type="button" role="checkbox" aria-checked="{checked}" aria-label="{}"{action_attr} data-node="{}"{disabled}>{check}</button></td>"#,
                escape_html(&node.label),
                escape_html(&node.id),
                action_attr = declared_action_attr(node, Action::Click)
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
            let action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]);
            let disabled_class = if node.state.enabled {
                ""
            } else {
                " is-disabled"
            };
            format!(
                r#"<td class="col-badge"><span class="badge{disabled_class}"{action_attr} data-node="{}"{aria_disabled}{title}><span class="dot dot--{tone}" aria-hidden="true"></span>{}</span></td>"#,
                escape_html(&node.id),
                escape_html(&value),
                aria_disabled = aria_disabled(node)
            )
        }
        Role::Button => format!(
            r#"<td class="col-action">{}</td>"#,
            render_button(node, true)
        ),
        Role::Cell => {
            let kind = column_kind(node);
            let edit_action = if action_declared(node, Action::SetText) {
                Some(Action::SetText)
            } else if action_declared(node, Action::SetValue) {
                Some(Action::SetValue)
            } else {
                None
            };
            let value = node.value.clone().unwrap_or_default();
            let edit_attr = match edit_action {
                Some(action) => format!(
                    r#" data-editable="true" data-trel-action="{}""#,
                    action.as_str()
                ),
                None => String::new(),
            };
            let disabled_class = if node.state.enabled {
                ""
            } else {
                " is-disabled"
            };
            let aria_disabled = aria_disabled(node);
            if kind == "col-mono" {
                let (display, extra_class) = if value.trim().is_empty() {
                    ("—".to_string(), " is-empty")
                } else {
                    (value.clone(), "")
                };
                format!(
                    r#"<td class="col-mono"><span class="cell-mono{extra_class}{disabled_class}" data-node="{id}" data-value="{raw}"{edit_attr}{aria_disabled}>{display}</span></td>"#,
                    id = escape_html(&node.id),
                    raw = escape_html(&value),
                    display = escape_html(&display)
                )
            } else {
                format!(
                    r#"<td class="col-text"><span class="cell-title{disabled_class}" data-node="{id}" data-value="{raw}"{edit_attr}{aria_disabled}>{value}</span></td>"#,
                    id = escape_html(&node.id),
                    raw = escape_html(&value),
                    value = escape_html(&value)
                )
            }
        }
        _ => format!(r#"<td>{}</td>"#, render_generic(node)),
    };
    crate::style::apply_node_style(node, html)
}

pub(crate) fn sort_svg(direction: Option<&str>) -> String {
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

pub(crate) fn render_table(node: &Node) -> String {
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

    let table_props = node.compile_props().table_props();
    if let Some(page_size) = table_props.page_size {
        let page_size = page_size as usize;
        let page = table_props.page as usize;
        rows = rows
            .into_iter()
            .skip((page - 1).saturating_mul(page_size))
            .take(page_size)
            .collect();
    }
    let mut table_classes = String::from("table");
    for (enabled, token) in [
        (table_props.sticky, "sticky"),
        (table_props.virtualized, "virtual"),
        (table_props.dense, "dense"),
        (table_props.striped, "striped"),
    ] {
        if enabled {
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
        let header_props = header.compile_props().column_header_props();
        hidden[i] = header_props.hidden;
        widths[i] = header_props.width;
        pins[i] = header_props.pin.map(|side| side.as_str());
    }
    let visible: Vec<usize> = (0..column_count).filter(|i| !hidden[*i]).collect();
    let visible_count = visible.len().max(1);
    let has_column_meta = hidden.iter().any(|h| *h)
        || widths.iter().any(|w| w.is_some())
        || pins.iter().any(|p| p.is_some());

    let mut out = String::new();
    let _ = write!(
        out,
        r#"<table class="{table_classes}" role="grid" data-node="{}">"#,
        escape_html(&node.id)
    );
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
                    let action_attr = declared_action_attr(header, Action::Click);
                    format!(
                        r#"<button class="th-btn" type="button"{action_attr} data-node="{}"{disabled}><span>{}</span>{}</button>"#,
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
                let node_attr = if sortable {
                    String::new()
                } else {
                    format!(r#" data-node="{}""#, escape_html(&header.id))
                };
                let th_html = format!(
                    r#"<th scope="col" class="{th_class}"{style_attr}{node_attr}>{content}</th>"#
                );
                out.push_str(&crate::style::apply_node_style(header, th_html));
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
            let depth = row.compile_props().row_props().depth;
            if depth > 0 {
                classes.push_str(" row--tree");
            }
            let style = if depth > 0 {
                format!("--i:{index};--depth:{depth}")
            } else {
                format!("--i:{index}")
            };
            let row_action = preferred_action_attr(row, &[Action::Select, Action::Click]);
            let mut row_html = format!(
                r#"<tr class="{classes}" style="{style}"{row_action} data-node="{}"{aria_disabled}>"#,
                escape_html(&row.id),
                aria_disabled = aria_disabled(row)
            );
            for &col in &visible {
                if let Some(cell) = row.children.get(col) {
                    row_html.push_str(&render_cell(cell));
                }
            }
            row_html.push_str("</tr>");
            out.push_str(&crate::style::apply_node_style(row, row_html));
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

pub(crate) fn render_pagination(node: &Node) -> String {
    let pages = node.compile_props().int("pages").unwrap_or(1).max(1) as usize;
    let current = node
        .value
        .as_deref()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, pages);
    let disabled = control_disabled(node);
    let action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]);
    let node_id = escape_html(&node.id);
    let mut buttons = String::new();
    let prev = current.saturating_sub(1).max(1);
    let next = (current + 1).min(pages);
    let _ = write!(
        buttons,
        r#"<button class="trel-page-btn" type="button"{action_attr} data-node="{node_id}" data-trel-arg="{prev}" aria-label="Previous page"{disabled}>{}</button>"#,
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
            r#"<button class="{classes}" type="button"{action_attr} data-node="{node_id}" data-trel-arg="{page}" aria-label="Page {page}"{current_attr}{disabled}>{page}</button>"#
        );
    }
    let _ = write!(
        buttons,
        r#"<button class="trel-page-btn" type="button"{action_attr} data-node="{node_id}" data-trel-arg="{next}" aria-label="Next page"{disabled}>{}</button>"#,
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

pub(crate) fn render_form(node: &Node) -> String {
    let body: String = node.children.iter().map(render_component).collect();
    format!(
        r#"<div class="trel-form" role="form"{aria} data-node="{id}">{body}</div>"#,
        aria = aria_label_attr(node),
        id = escape_html(&node.id)
    )
}

pub(crate) fn render_form_field(node: &Node) -> String {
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
