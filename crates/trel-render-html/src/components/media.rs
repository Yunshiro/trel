//! Renderer functions for the `media` component group.

use super::*;
use crate::icons::*;
use crate::util::*;
pub(crate) fn render_icon(node: &Node) -> String {
    let tokens = node.compile_props();
    let size = if tokens.has_flag("sm") {
        14
    } else if tokens.has_flag("lg") {
        22
    } else {
        18
    };
    let name = node.value.as_deref().unwrap_or("plus");
    let mut classes = String::from("trel-icon");
    if tokens.has_flag("muted") {
        classes.push_str(" trel-icon--muted");
    }
    if tokens.has_flag("accent") {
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

pub(crate) fn render_image(node: &Node) -> String {
    let tokens = node.compile_props();
    let mut classes = String::from("trel-image");
    if tokens.has_flag("rounded") {
        classes.push_str(" trel-image--rounded");
    }
    if tokens.has_flag("circle") {
        classes.push_str(" trel-image--circle");
    }
    if tokens.has_flag("contain") {
        classes.push_str(" trel-image--contain");
    }
    let (default_w, default_h) = if tokens.has_flag("sm") {
        (48, 48)
    } else if tokens.has_flag("lg") {
        (180, 120)
    } else if tokens.has_flag("circle") {
        (64, 64)
    } else {
        (120, 80)
    };
    let width = tokens.int("w").unwrap_or(default_w).clamp(16, 640);
    let height = tokens.int("h").unwrap_or(default_h).clamp(16, 640);
    let style = if tokens.has_flag("circle") {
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

pub(crate) fn render_map(node: &Node) -> String {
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

pub(crate) fn render_web_view(node: &Node) -> String {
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

pub(crate) fn render_video(node: &Node) -> String {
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

pub(crate) fn render_canvas(node: &Node) -> String {
    let tokens = node.compile_props();
    let width = tokens.int("w").unwrap_or(240).clamp(16, 1920);
    let height = tokens.int("h").unwrap_or(140).clamp(16, 1080);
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

pub(crate) fn render_carousel(node: &Node) -> String {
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
    let action_attr = preferred_action_attr(node, &[Action::SetValue, Action::Click]);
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
                r#"<button class="{class}" type="button" data-node="{node_id}"{action_attr} data-trel-arg="{i}" aria-label="Go to slide {}"{disabled}></button>"#,
                i + 1
            )
        })
        .collect();
    format!(
        r#"<div class="trel-carousel" role="group" aria-roledescription="carousel"{aria} data-node="{node_id}"><div class="trel-carousel-viewport">{active}</div><div class="trel-carousel-controls"><button class="trel-carousel-nav" type="button" data-node="{node_id}"{action_attr} data-trel-arg="{prev}" aria-label="Previous slide"{disabled}>{prev_icon}</button><div class="trel-carousel-dots">{dots}</div><button class="trel-carousel-nav" type="button" data-node="{node_id}"{action_attr} data-trel-arg="{next}" aria-label="Next slide"{disabled}>{next_icon}</button></div></div>"#,
        aria = aria_label_attr(node),
        prev_icon = icon_svg("chevron-left", 15),
        next_icon = icon_svg("chevron-right", 15)
    )
}
