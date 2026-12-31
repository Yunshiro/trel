//! `trel-render-html`: a self-contained HTML/CSS preview renderer for the semantic tree,
//! styled with the built-in shadcn/ui Zinc design tokens from `trel-theme`.
//!
//! This is the visual preview layer of the MVP: the same semantic tree that agents observe
//! and tests assert on is rendered into a static, interactive (hover/focus/active) page.
//! It is not the GPU renderer — there is no font shaping or layout solver here — but every
//! control, state and disabled/selected/checked flag comes straight from the semantic nodes.

use std::fmt::Write as _;
use trel_core::{validate_tree_props, Action, Node, PropIssue, Role, SemanticTree};

mod components;
mod css;
pub mod gallery;
pub mod highlight;
mod icons;
mod js;
pub mod markdown;
mod shadcn_css;
pub mod showcase;
mod style;
mod util;

#[cfg(test)]
mod tests;

use components::*;
use css::{BASE_CSS, MARKDOWN_CSS};
use js::INTERACTIVE_JS;
use shadcn_css::SHADCN_CSS;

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
    /// Theme mode: `Some("dark")` switches to the dark token set; `Some("auto")` emits
    /// both light and dark token sets with a `prefers-color-scheme: dark` media query;
    /// `None`/`"light"` is the default light mode.
    pub theme: Option<String>,
    /// Parsed custom token set (for example loaded from `app.theme`). When `None` the
    /// built-in shadcn/ui Zinc tokens are used; `body.trel--dark` (or the auto media
    /// query) uses this theme's dark tokens, which default to the built-in dark set.
    pub theme_tokens: Option<trel_theme::Theme>,
    /// Extra CSS appended after the base stylesheet, for callers that need to override
    /// individual rules or variables. `</` sequences are neutralized so the block cannot
    /// terminate the inline `<style>` element.
    pub extra_css: String,
    /// Opt in to remote Google Fonts links. Defaults to `false`: rendered pages stay
    /// self-contained and rely on the font stacks plus installed/system fallbacks.
    pub external_fonts: bool,
    /// Text direction: `Some("rtl")` sets `dir="rtl"` on the document root.
    pub direction: Option<String>,
    /// Document language (`<html lang="...">`); defaults to `en`.
    pub lang: Option<String>,
    /// When true, validates every node against its component schema before rendering.
    /// Invalid trees render a structured diagnostics document instead of page HTML.
    /// Defaults to false so legacy callers keep tolerant rendering. Use
    /// [`render_document_checked`] to receive the `PropIssue` list directly.
    pub strict_props: bool,
    /// When true (and `interactive` is also true), Enter on a focused single-line
    /// editable field submits the node's preferred `press`/`click` action instead of
    /// blurring, and in a textarea plain Enter or Cmd/Ctrl+Enter submits while
    /// Shift+Enter inserts a newline. IME composition is respected. Defaults to false
    /// to preserve the historical interactive-preview Enter behavior.
    pub submit_on_enter: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            status: "Live preview".into(),
            subtitle: "Every control on this page is rendered from the same semantic tree that agents observe and tests assert on, with the shadcn/ui baseline. Hover, focus and click through the states below.".into(),
            footer_left: "Trel · semantic tree → HTML preview".into(),
            footer_right: "shadcn/ui Zinc · deterministic snapshot".into(),
            interactive: false,
            preview_token: None,
            theme: None,
            theme_tokens: None,
            extra_css: String::new(),
            external_fonts: false,
            direction: None,
            lang: None,
            strict_props: false,
            submit_on_enter: false,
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

/// Keeps caller-supplied CSS from terminating the inline `<style>` element or injecting NULs.
fn sanitize_extra_css(input: &str) -> String {
    input.replace('\0', "").replace("</", "<\\/")
}

/// Renders a full, self-contained HTML document for the given semantic tree.
///
/// With `options.strict_props = true`, the tree is validated with
/// [`trel_core::validate_tree_props`] first; invalid props produce a structured
/// diagnostics document (see [`render_prop_diagnostics_html`]) instead of page HTML.
/// With the default options (`strict_props = false`) rendering stays tolerant and
/// byte-compatible with earlier releases.
pub fn render_document(tree: &SemanticTree, options: &RenderOptions) -> String {
    if options.strict_props {
        let issues = validate_tree_props(tree);
        if !issues.is_empty() {
            return render_prop_diagnostics_html(&issues);
        }
    }
    render_document_unchecked(tree, options)
}

/// Renders a document only when every node passes schema validation.
///
/// Returns the same HTML as [`render_document`] on success, or the ordered list of
/// structured [`PropIssue`] diagnostics on failure. This check runs regardless of
/// `options.strict_props`.
pub fn render_document_checked(
    tree: &SemanticTree,
    options: &RenderOptions,
) -> Result<String, Vec<PropIssue>> {
    let issues = validate_tree_props(tree);
    if issues.is_empty() {
        Ok(render_document_unchecked(tree, options))
    } else {
        Err(issues)
    }
}

/// Renders a self-contained HTML diagnostics page for invalid component props.
///
/// Each issue is emitted as a list item carrying `data-node-id`, `data-role` and
/// `data-code` attributes plus the escaped diagnostic message, so callers and tests can
/// inspect structured failures without parsing page markup.
pub fn render_prop_diagnostics_html(issues: &[PropIssue]) -> String {
    let mut items = String::new();
    for issue in issues {
        let _ = write!(
            items,
            r#"<li data-node-id="{}" data-role="{}" data-code="{}">{}: {}</li>"#,
            escape_html(&issue.node_id),
            escape_html(issue.role.as_str()),
            escape_html(issue.diagnostic.code()),
            escape_html(&issue.node_id),
            escape_html(&issue.diagnostic.to_string())
        );
    }
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>Invalid component props · Trel preview</title>\n<style>body{{font-family:system-ui,sans-serif;margin:2rem;color:#111;background:#fff}}h1{{font-size:1.25rem}}ul{{padding-left:1.25rem}}li{{margin:.35rem 0;font-family:ui-monospace,monospace;font-size:.85rem}}</style>\n</head>\n<body>\n<main class=\"prop-diagnostics\" data-trel-prop-diagnostics=\"true\" role=\"alert\">\n<h1>Invalid component props</h1>\n<p>{} issue(s) found while validating the semantic tree against component schemas.</p>\n<ul>\n{items}</ul>\n</main>\n</body>\n</html>\n",
        issues.len()
    )
}

/// JSON-escapes a string for embedding in an inline script free-form JSON blob.
fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Serializes the opt-in submit actions (`press` preferred over `click`) for editable
/// nodes that the interactive client should submit on Enter. Mirrors the native
/// renderer's `preferred_action(node, &[Action::Press, Action::Click])` plus editable
/// focus eligibility (enabled and not read-only).
fn submit_actions_json(tree: &SemanticTree) -> String {
    let mut out = String::from("{");
    let mut first = true;
    for (node, _) in tree.flatten() {
        if !matches!(
            node.role,
            Role::TextInput
                | Role::Textarea
                | Role::Search
                | Role::NumberInput
                | Role::MaskedInput
                | Role::OtpInput
        ) {
            continue;
        }
        if !node.state.enabled || node.state.read_only {
            continue;
        }
        let Some(action) = [Action::Press, Action::Click]
            .into_iter()
            .find(|action| node.actions.contains(action))
        else {
            continue;
        };
        if !first {
            out.push(',');
        }
        first = false;
        out.push_str(&json_string(&node.id));
        out.push(':');
        out.push_str(&json_string(action.as_str()));
    }
    out.push('}');
    out
}

fn render_document_unchecked(tree: &SemanticTree, options: &RenderOptions) -> String {
    let theme = options
        .theme_tokens
        .clone()
        .unwrap_or_else(trel_theme::Theme::shadcn_zinc);
    let dark_theme = matches!(options.theme.as_deref(), Some("dark"));
    let auto_theme = matches!(options.theme.as_deref(), Some("auto"));
    let scheme = if dark_theme {
        trel_theme::ThemeScheme::Dark
    } else {
        trel_theme::ThemeScheme::Light
    };
    let _style_guard = crate::style::enter_render_context(&theme, scheme);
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
    let bottom_sheet = window
        .children
        .iter()
        .find(|c| c.role == Role::BottomSheet)
        .or_else(|| screen.and_then(|s| s.children.iter().find(|c| c.role == Role::BottomSheet)));
    let confirm_dialog = window
        .children
        .iter()
        .find(|c| c.role == Role::ConfirmDialog)
        .or_else(|| screen.and_then(|s| s.children.iter().find(|c| c.role == Role::ConfirmDialog)));
    let toolbar = screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Toolbar));
    let table = screen.and_then(|s| s.children.iter().find(|c| c.role == Role::Table));
    let mut toasts: Vec<&Node> = screen
        .map(|s| {
            s.children
                .iter()
                .filter(|c| c.role == Role::Toast)
                .collect()
        })
        .unwrap_or_default();
    toasts.extend(window.children.iter().filter(|c| c.role == Role::Toast));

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
            let toolbar_html = toolbar
                .map(|node| crate::style::apply_node_style(node, render_toolbar(node)))
                .unwrap_or_default();
            let table_html = crate::style::apply_node_style(table, render_table(table));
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

    let toast_html = if toasts.is_empty() {
        String::new()
    } else {
        format!(
            r#"<div class="toast-stack" role="region" aria-label="Notifications" aria-live="polite" aria-relevant="additions text">{}</div>"#,
            toasts
                .iter()
                .map(|toast| render_component(toast))
                .collect::<String>()
        )
    };
    let dialog_html = dialog.map(render_component).unwrap_or_default();
    let drawer_html = drawer.map(render_component).unwrap_or_default();
    let sheet_html = bottom_sheet.map(render_component).unwrap_or_default();
    let confirm_html = confirm_dialog.map(render_component).unwrap_or_default();
    let rtl = matches!(options.direction.as_deref(), Some("rtl"));
    let lang = options.lang.as_deref().unwrap_or("en");
    let mut html = String::with_capacity(32 * 1024);
    let _ = writeln!(
        html,
        "<!DOCTYPE html>\n<html lang=\"{}\"{}>\n<head>\n<meta charset=\"utf-8\">",
        escape_html(lang),
        if rtl { " dir=\"rtl\"" } else { "" }
    );
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    if auto_theme {
        html.push_str("<meta name=\"color-scheme\" content=\"light dark\">\n");
    } else if dark_theme {
        html.push_str("<meta name=\"color-scheme\" content=\"dark\">\n");
    } else {
        html.push_str("<meta name=\"color-scheme\" content=\"light\">\n");
    }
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
    if options.external_fonts {
        const FONTS_HREF: &str = "https://fonts.googleapis.com/css2?family=Geist:wght@400;500;600;700&family=Geist+Mono:wght@400;500&family=Noto+Sans+SC:wght@400;500;600;700&display=swap";
        let _ = writeln!(
            html,
            "<link rel=\"preconnect\" href=\"https://fonts.googleapis.com\">"
        );
        let _ = writeln!(
            html,
            "<link rel=\"preconnect\" href=\"https://fonts.gstatic.com\" crossorigin>"
        );
        let _ = writeln!(html, "<link rel=\"stylesheet\" href=\"{FONTS_HREF}\">");
    }
    html.push_str("<style>\n");
    html.push_str(&theme.css_variables());
    html.push_str(&theme.css_variables_dark());
    if auto_theme {
        html.push_str(&theme.css_variables_dark_media());
    }
    html.push_str(BASE_CSS);
    html.push_str(MARKDOWN_CSS);
    html.push_str(SHADCN_CSS);
    let state_light = crate::style::state_rules_css(tree, &theme, trel_theme::ThemeScheme::Light);
    if auto_theme {
        let state_dark = crate::style::state_rules_css(tree, &theme, trel_theme::ThemeScheme::Dark);
        let base_dark = crate::style::auto_dark_base_rules_css(tree, &theme);
        if !state_light.trim().is_empty() {
            html.push('\n');
            html.push_str(&state_light);
        }
        if !state_dark.trim().is_empty() || !base_dark.trim().is_empty() {
            html.push_str("@media (prefers-color-scheme: dark) {\n");
            for line in base_dark.lines().chain(state_dark.lines()) {
                html.push_str("  ");
                html.push_str(line);
                html.push('\n');
            }
            html.push_str("}\n");
        }
    } else {
        let state_css = if dark_theme {
            crate::style::state_rules_css(tree, &theme, trel_theme::ThemeScheme::Dark)
        } else {
            state_light
        };
        if !state_css.trim().is_empty() {
            html.push('\n');
            html.push_str(&state_css);
        }
    }
    for css in [
        theme.css_components(),
        theme.css_components_dark(),
        if auto_theme {
            theme.css_components_dark_media()
        } else {
            String::new()
        },
    ] {
        if !css.trim().is_empty() {
            html.push('\n');
            html.push_str(&sanitize_extra_css(&css));
            html.push('\n');
        }
    }
    if !options.extra_css.trim().is_empty() {
        html.push('\n');
        html.push_str(&sanitize_extra_css(&options.extra_css));
        html.push('\n');
    }
    html.push_str("</style>\n</head>\n");
    let body_class = match (options.interactive, dark_theme) {
        (true, true) => "trel is-live trel--dark",
        (true, false) => "trel is-live",
        (false, true) => "trel trel--dark",
        (false, false) => "trel",
    };
    let submit_attrs = if options.interactive && options.submit_on_enter {
        format!(
            r#" data-trel-submit-on-enter="true" data-trel-submit-actions="{}""#,
            escape_html(&submit_actions_json(tree))
        )
    } else {
        String::new()
    };
    let _ = writeln!(html, "<body class=\"{body_class}\"{submit_attrs}>");
    let _ = writeln!(
        html,
        r#"<main class="page" data-node="{}">"#,
        escape_html(&window.id)
    );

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
    let heading_attr = heading
        .map(|node| format!(r#" data-node="{}""#, escape_html(&node.id)))
        .unwrap_or_default();
    let heading_html = format!(
        "<h1 class=\"display\"{heading_attr}>{}</h1>",
        escape_html(&title)
    );
    let heading_html = match heading {
        Some(node) if node.style.is_some() || node.variant.is_some() || node.size.is_some() => {
            crate::style::apply_node_style(node, heading_html)
        }
        _ => heading_html,
    };
    let _ = writeln!(html, "{heading_html}");
    let _ = writeln!(
        html,
        "<p class=\"lede\">{}</p>",
        escape_html(&options.subtitle)
    );
    html.push_str("<div class=\"hero-meta\"><span>Stable node IDs</span><span class=\"slash\">/</span><span>Origin on every node</span><span class=\"slash\">/</span><span>Deterministic session</span></div>\n");
    html.push_str("</section>\n");

    // Stage
    let screen_attr = screen
        .map(|node| format!(r#" data-node="{}""#, escape_html(&node.id)))
        .unwrap_or_default();
    let _ = writeln!(html, "<section class=\"stage zone\"{screen_attr}>");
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
    if !sheet_html.is_empty() {
        html.push_str(&sheet_html);
        html.push('\n');
    }
    if !confirm_html.is_empty() {
        html.push_str(&confirm_html);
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
