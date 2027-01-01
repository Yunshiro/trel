//! Embedded SVG icon rasterization with per-size/color caching.
//!
//! The icon set is a small Lucide-style 24x24 stroked collection rendered
//! through `usvg`/`resvg`. Results are returned as straight-alpha
//! [`crate::paint::RgbaImage`] values at physical resolution
//! (`logical_size * scale`) and cached in a bounded process-wide map keyed by
//! icon name, logical size, color and scale. Results are shared as
//! `Arc<RgbaImage>` so repeated frames do not clone pixel buffers.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use resvg::tiny_skia::Pixmap;
use resvg::usvg;
use usvg::Tree;

use crate::paint::RgbaImage;
use crate::types::Color;

/// Canonical icon names in the embedded set.
const ICON_NAMES: &[&str] = &[
    "search",
    "inbox",
    "upload",
    "paperclip",
    "x",
    "check",
    "chevron-down",
    "chevron-up",
    "chevron-right",
    "chevron-left",
    "settings",
    "plus",
    "minus",
    "send",
    "arrow-up",
    "more-horizontal",
    "bell",
    "moon",
    "sun",
    "home",
    "folder",
    "file",
    "file-text",
    "file-code",
    "terminal",
    "message-square",
    "user",
    "users",
    "code",
    "git-branch",
    "play",
    "pause",
    "square",
    "circle",
    "circle-dot",
    "loader",
    "alert-circle",
    "alert-triangle",
    "check-circle",
    "info",
    "trash",
    "edit",
    "copy",
    "download",
    "refresh-cw",
    "star",
    "star-filled",
    "heart",
    "external-link",
    "calendar",
    "clock",
    "palette",
    "image",
    "table",
    "list",
    "tree",
    "chart",
    "grid",
    "globe",
    "map-pin",
    "video",
    "sliders",
    "tag",
];

/// Returns the trimmed, lowercase canonical icon name, resolving common
/// aliases to the embedded set.
fn canonical_name(name: &str) -> Option<&'static str> {
    let normalized = name.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return None;
    }
    let canonical: &'static str = match normalized.as_str() {
        "attach" => "paperclip",
        "close" | "cancel" => "x",
        "down" => "chevron-down",
        "up" => "chevron-up",
        "right" => "chevron-right",
        "left" => "chevron-left",
        "gear" => "settings",
        "add" => "plus",
        "more" | "ellipsis" => "more-horizontal",
        "magnifying-glass" => "search",
        "delete" => "trash",
        "pencil" => "edit",
        "reload" => "refresh-cw",
        "alert" => "alert-circle",
        "warning" | "danger" => "alert-triangle",
        "success" => "check-circle",
        "house" => "home",
        "rating-star" | "star-outline" => "star",
        "star-filled" | "star-solid" | "star-active" => "star-filled",
        "photo" | "picture" => "image",
        "date" => "calendar",
        "time" => "clock",
        "color" | "colour" => "palette",
        "pin" | "location" | "map" => "map-pin",
        "web" | "browser" | "world" => "globe",
        "bar-chart" | "chart-bar" | "line-chart" | "trending-up" => "chart",
        "code-file" => "file-code",
        "save" => "download",
        "tree-view" | "hierarchy" => "tree",
        "rows" | "menu" => "list",
        "table-2" => "table",
        other => ICON_NAMES.iter().copied().find(|known| *known == other)?,
    };
    Some(canonical)
}

/// True when `name` resolves to an embedded icon.
pub fn has_icon(name: &str) -> bool {
    canonical_name(name).is_some()
}

fn icon_body(name: &str) -> Option<&'static str> {
    let body = match name {
        "search" => r#"<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>"#,
        "inbox" => {
            r#"<polyline points="22 12 16 12 14 15 10 15 8 12 2 12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/>"#
        }
        "upload" => {
            r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="17 8 12 3 7 8"/><line x1="12" y1="3" x2="12" y2="15"/>"#
        }
        "paperclip" => {
            r#"<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>"#
        }
        "x" => r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#,
        "check" => r#"<path d="M20 6 9 17l-5-5"/>"#,
        "chevron-down" => r#"<path d="m6 9 6 6 6-6"/>"#,
        "chevron-up" => r#"<path d="m18 15-6-6-6 6"/>"#,
        "chevron-right" => r#"<path d="m9 18 6-6-6-6"/>"#,
        "chevron-left" => r#"<path d="m15 18-6-6 6-6"/>"#,
        "settings" => {
            r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"#
        }
        "plus" => r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#,
        "minus" => r#"<path d="M5 12h14"/>"#,
        "send" => r#"<path d="m22 2-7 20-4-9-9-4Z"/><path d="M22 2 11 13"/>"#,
        "arrow-up" => r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#,
        "more-horizontal" => {
            r#"<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>"#
        }
        "bell" => {
            r#"<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/>"#
        }
        "moon" => r#"<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>"#,
        "sun" => {
            r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>"#
        }
        "home" => {
            r#"<path d="M3 9.5 12 3l9 6.5V20a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1z"/><path d="M9 21v-8h6v8"/>"#
        }
        "folder" => {
            r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
        }
        "file" => {
            r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>"#
        }
        "file-text" => {
            r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>"#
        }
        "terminal" => {
            r#"<polyline points="4 17 10 11 4 5"/><line x1="12" y1="19" x2="20" y2="19"/>"#
        }
        "message-square" => {
            r#"<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>"#
        }
        "user" => {
            r#"<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>"#
        }
        "users" => {
            r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>"#
        }
        "code" => r#"<polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/>"#,
        "git-branch" => {
            r#"<line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>"#
        }
        "play" => r#"<polygon points="6 3 20 12 6 21 6 3"/>"#,
        "pause" => {
            r#"<rect x="14" y="4" width="4" height="16" rx="1"/><rect x="6" y="4" width="4" height="16" rx="1"/>"#
        }
        "square" => r#"<rect width="18" height="18" x="3" y="3" rx="2"/>"#,
        "circle" => r#"<circle cx="12" cy="12" r="10"/>"#,
        "loader" => r#"<path d="M21 12a9 9 0 1 1-6.219-8.56"/>"#,
        "alert-circle" => {
            r#"<circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/>"#
        }
        "info" => r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>"#,
        "trash" => {
            r#"<path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><line x1="10" y1="11" x2="10" y2="17"/><line x1="14" y1="11" x2="14" y2="17"/>"#
        }
        "edit" => {
            r#"<path d="M12 20h9"/><path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4Z"/>"#
        }
        "copy" => {
            r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#
        }
        "refresh-cw" => {
            r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 21H3v-5"/>"#
        }
        "star" => {
            r#"<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>"#
        }
        "heart" => {
            r#"<path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/>"#
        }
        "external-link" => {
            r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
        }
        "star-filled" => {
            r#"<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" fill="currentColor" stroke="none"/>"#
        }
        "calendar" => {
            r#"<rect x="3" y="4" width="18" height="18" rx="2"/><line x1="16" y1="2" x2="16" y2="6"/><line x1="8" y1="2" x2="8" y2="6"/><line x1="3" y1="10" x2="21" y2="10"/>"#
        }
        "clock" => r#"<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>"#,
        "palette" => {
            r#"<circle cx="12" cy="12" r="10"/><circle cx="8.5" cy="10" r="1"/><circle cx="12" cy="7.5" r="1"/><circle cx="15.5" cy="10" r="1"/><circle cx="12" cy="15" r="1"/>"#
        }
        "image" => {
            r#"<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><polyline points="21 15 16 10 5 21"/>"#
        }
        "table" => {
            r#"<rect x="3" y="3" width="18" height="18" rx="2"/><line x1="3" y1="9" x2="21" y2="9"/><line x1="3" y1="15" x2="21" y2="15"/><line x1="9" y1="3" x2="9" y2="21"/>"#
        }
        "list" => {
            r#"<line x1="8" y1="6" x2="21" y2="6"/><line x1="8" y1="12" x2="21" y2="12"/><line x1="8" y1="18" x2="21" y2="18"/><circle cx="3.5" cy="6" r="0.5"/><circle cx="3.5" cy="12" r="0.5"/><circle cx="3.5" cy="18" r="0.5"/>"#
        }
        "tree" => {
            r#"<path d="M4 4h6v4H4z"/><path d="M14 10h6v4h-6z"/><path d="M14 16h6v4h-6z"/><path d="M7 8v8h7"/><path d="M7 13h7"/>"#
        }
        "chart" => {
            r#"<line x1="3" y1="3" x2="3" y2="21"/><line x1="3" y1="21" x2="21" y2="21"/><rect x="7" y="12" width="3" height="6"/><rect x="12" y="8" width="3" height="10"/><rect x="17" y="4" width="3" height="14"/>"#
        }
        "grid" => {
            r#"<rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/>"#
        }
        "globe" => {
            r#"<circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10Z"/>"#
        }
        "map-pin" => {
            r#"<path d="M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0Z"/><circle cx="12" cy="10" r="3"/>"#
        }
        "video" => {
            r#"<path d="m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5"/><rect x="2" y="6" width="14" height="12" rx="2"/>"#
        }
        "file-code" => {
            r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><polyline points="10 13 8 15 10 17"/><polyline points="14 13 16 15 14 17"/>"#
        }
        "alert-triangle" => {
            r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/>"#
        }
        "check-circle" => r#"<circle cx="12" cy="12" r="10"/><path d="m8.5 12.5 2.5 2.5 4.5-5"/>"#,
        "circle-dot" => {
            r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="2" fill="currentColor"/>"#
        }
        "download" => {
            r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/>"#
        }
        "sliders" => {
            r#"<line x1="4" y1="6" x2="20" y2="6"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="18" x2="20" y2="18"/><circle cx="9" cy="6" r="2"/><circle cx="15" cy="12" r="2"/><circle cx="7" cy="18" r="2"/>"#
        }
        "tag" => {
            r#"<path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/><circle cx="7.5" cy="7.5" r=".5" fill="currentColor"/>"#
        }
        _ => return None,
    };
    Some(body)
}

fn svg_document(body: &str, color: Color) -> String {
    let [r, g, b, a] = color.to_rgba8();
    let stroke = format!("#{r:02X}{g:02X}{b:02X}");
    let opacity_attr = if a < 255 {
        format!(" stroke-opacity=\"{:.4}\"", f32::from(a) / 255.0)
    } else {
        String::new()
    };
    // The embedded bodies use `currentColor` semantics via this outer stroke;
    // replacing the placeholder keeps the SVG template color-agnostic.
    let template = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"{opacity_attr}>{body}</svg>"##
    );
    template.replace("currentColor", &stroke)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct IconCacheKey {
    name: &'static str,
    logical_size_bits: u32,
    physical_size: u32,
    color: [u8; 4],
    scale_bits: u32,
}

type IconCache = Mutex<HashMap<IconCacheKey, Arc<RgbaImage>>>;

/// Upper bound on cached rasterized icon entries before the cache is cleared.
const ICON_CACHE_LIMIT: usize = 512;
/// Upper bound on cached rasterized icon pixels before the cache is cleared.
const ICON_CACHE_BYTE_LIMIT: usize = 16 * 1024 * 1024;

fn cache() -> &'static IconCache {
    static CACHE: OnceLock<IconCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(test)]
fn cache_hits() -> usize {
    CACHE_HITS.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
static CACHE_HITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn cache_key(
    name: &'static str,
    logical_size: f32,
    physical_size: u32,
    color: Color,
    scale: f32,
) -> IconCacheKey {
    IconCacheKey {
        name,
        logical_size_bits: logical_size.to_bits(),
        physical_size,
        color: color.to_rgba8(),
        scale_bits: scale.to_bits(),
    }
}

/// Rasterizes a named icon at `logical_size * scale` physical pixels,
/// tinted with `color`. Returns `None` for unknown names or invalid sizes.
///
/// Physical pixel dimensions are rounded to at least 1; colors are encoded as
/// 6-digit hex plus `stroke-opacity` for alpha. Rendered results are cached by
/// name, logical size, color and scale.
pub fn render_icon(
    name: &str,
    logical_size: f32,
    color: Color,
    scale: f32,
) -> Option<Arc<RgbaImage>> {
    let canonical = canonical_name(name)?;
    let body = icon_body(canonical)?;
    if !logical_size.is_finite() || logical_size <= 0.0 {
        return None;
    }
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let physical = (logical_size * scale).round().max(1.0);
    if !physical.is_finite() || physical > 8192.0 {
        return None;
    }
    let physical_size = physical as u32;
    let key = cache_key(canonical, logical_size, physical_size, color, scale);
    {
        let guard = cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(image) = guard.get(&key) {
            #[cfg(test)]
            CACHE_HITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Some(Arc::clone(image));
        }
    }

    let image = Arc::new(rasterize_svg(&svg_document(body, color), physical_size)?);
    let image_bytes = image.pixels.len();
    let mut guard = cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let cached_bytes: usize = guard.values().map(|entry| entry.pixels.len()).sum();
    if guard.len() >= ICON_CACHE_LIMIT
        || cached_bytes.saturating_add(image_bytes) > ICON_CACHE_BYTE_LIMIT
    {
        guard.clear();
    }
    if image_bytes <= ICON_CACHE_BYTE_LIMIT && guard.len() < ICON_CACHE_LIMIT {
        guard.insert(key, Arc::clone(&image));
    }
    Some(image)
}

fn rasterize_svg(svg: &str, physical_size: u32) -> Option<RgbaImage> {
    let tree = Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let width = size.width();
    let height = size.height();
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }

    let mut pixmap = Pixmap::new(physical_size, physical_size)?;
    let sx = physical_size as f32 / width;
    let sy = physical_size as f32 / height;
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut pixels = Vec::with_capacity(
        (physical_size as usize)
            .saturating_mul(physical_size as usize)
            .saturating_mul(4),
    );
    for chunk in pixmap.data().as_chunks::<4>().0 {
        let alpha = chunk[3];
        if alpha == 0 {
            pixels.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let unpremultiply = |channel: u8| -> u8 {
            ((f32::from(channel) * 255.0 / f32::from(alpha)).round()).clamp(0.0, 255.0) as u8
        };
        pixels.push(unpremultiply(chunk[0]));
        pixels.push(unpremultiply(chunk[1]));
        pixels.push(unpremultiply(chunk[2]));
        pixels.push(alpha);
    }
    if pixels.len() != (physical_size as usize) * (physical_size as usize) * 4 {
        return None;
    }
    Some(RgbaImage::new(physical_size, physical_size, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_ink(image: &RgbaImage) -> bool {
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0)
    }

    #[test]
    fn known_and_unknown_icons() {
        assert!(has_icon("search"));
        assert!(has_icon("chevron-down"));
        assert!(has_icon("refresh-cw"));
        // Aliases resolve to embedded names.
        assert!(has_icon("close"));
        assert!(!has_icon("definitely-not-an-icon"));
        assert!(!has_icon(""));
        assert!(render_icon("definitely-not-an-icon", 16.0, Color::BLACK, 1.0).is_none());
        assert!(render_icon("search", 0.0, Color::BLACK, 1.0).is_none());
    }

    #[test]
    fn renders_all_embedded_icons_with_ink() {
        for name in ICON_NAMES {
            let image = render_icon(name, 24.0, Color::BLACK, 1.0)
                .unwrap_or_else(|| panic!("icon {name} should render"));
            assert_eq!(image.width, 24, "icon {name} width");
            assert_eq!(image.height, 24, "icon {name} height");
            assert_eq!(image.pixels.len(), 24 * 24 * 4, "icon {name} pixel len");
            assert!(has_ink(&image), "icon {name} should contain ink");
        }
    }

    #[test]
    fn physical_size_and_color_are_applied() {
        let color = Color::new(0.8, 0.1, 0.2, 1.0);
        let image = render_icon("check", 12.0, color, 2.0).expect("check icon");
        assert_eq!(image.width, 24);
        assert_eq!(image.height, 24);
        assert_eq!(image.pixels.len(), 24 * 24 * 4);
        let mut max_alpha = 0u8;
        let mut colored_pixels = 0usize;
        for pixel in image.pixels.as_chunks::<4>().0 {
            max_alpha = max_alpha.max(pixel[3]);
            if pixel[3] > 200 && pixel[0] > pixel[1] {
                colored_pixels += 1;
            }
        }
        assert!(max_alpha > 200, "anti-aliased stroke should be near opaque");
        assert!(colored_pixels > 0, "stroke should use requested color");
    }

    #[test]
    fn cache_reuses_rendered_images() {
        // Unique color/size so other tests sharing the process cache do not
        // affect this key.
        let color = Color::new(0.13, 0.37, 0.71, 1.0);
        let first = render_icon("star", 17.0, color, 1.5).expect("star icon");
        let hits_after_first = cache_hits();
        let second = render_icon("star", 17.0, color, 1.5).expect("star icon");
        let hits_after_second = cache_hits();
        assert_eq!(first, second);
        assert!(
            Arc::ptr_eq(&first, &second),
            "cached icon should share the same Arc allocation"
        );
        assert!(
            hits_after_second > hits_after_first,
            "second render should hit the icon cache"
        );
    }
}
