//! Shared HTML/native contract consistency tests.
//!
//! These tests guard the parts of the "same semantic tree drives every
//! backend" promise that are observable without a GPU: the role/schema/dispatch
//! matrix, and the theme tokens shared by `trel-theme`, the HTML CSS variables
//! and the native GPUI `ResolvedTheme`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use trel_core::props::{all_schemas, schema};
use trel_core::{
    validate_tree_props, Background, ColorRef, GradientStop, Node, NodeStyle, Role, SemanticTree,
};
use trel_render_gpui::{
    fallback_roles, is_supported, supported_roles, Color, ColorScheme, Easing, FontStack, Radii,
    RenderKind, ResolvedTheme, Shadow, Shadows, Spacing, SUPPORTED_ROLES,
};
use trel_render_html::{render_document, RenderOptions};
use trel_theme::{CompiledBackground, StyleResolver, Theme, ThemeScheme};

fn parse_css_variables(css: &str) -> BTreeMap<String, String> {
    let mut variables = BTreeMap::new();
    for line in css.lines() {
        let line = line.trim();
        let Some(declaration) = line.strip_suffix(';') else {
            continue;
        };
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.starts_with("--") {
            variables.insert(name.to_string(), value.trim().to_string());
        }
    }
    variables
}

fn baseline_node(role: Role, id: &str) -> Node {
    let component = schema(role);
    let mut node = Node::new(id, role, format!("{} label", role.as_str()));
    if component.value.required {
        let value = match component.value.kind {
            trel_core::ValueKind::None => Some("ignored".to_string()),
            trel_core::ValueKind::Enum(values) => values.first().map(|v| (*v).to_string()),
            trel_core::ValueKind::Date => Some("2026-12-25".to_string()),
            trel_core::ValueKind::Time => Some("09:30".to_string()),
            trel_core::ValueKind::Integer => Some("3".to_string()),
            trel_core::ValueKind::Number => Some("1.5".to_string()),
            trel_core::ValueKind::Percent => Some("50".to_string()),
            trel_core::ValueKind::CsvNumbers => Some("1,2,3".to_string()),
            trel_core::ValueKind::Color => Some("#0070F3".to_string()),
            trel_core::ValueKind::ImageSource => Some("https://example.com/a.png".to_string()),
            trel_core::ValueKind::FrameSource => Some("https://example.com/".to_string()),
            trel_core::ValueKind::MediaSource => Some("https://example.com/a.mp4".to_string()),
            trel_core::ValueKind::CssLength => Some("120px".to_string()),
            trel_core::ValueKind::IconName => Some("plus".to_string()),
            trel_core::ValueKind::Options => Some("Options: A, B".to_string()),
            trel_core::ValueKind::Markdown => Some("# Title".to_string()),
            trel_core::ValueKind::Code => Some("let x = 1;".to_string()),
            trel_core::ValueKind::Text => Some("Sample text".to_string()),
        };
        node.value = value;
    }
    if role == Role::Carousel {
        node = node.child(Node::new(
            format!("{id}/slide"),
            Role::Text,
            "Slide content",
        ));
    }
    if role == Role::Table {
        node = node
            .child(Node::new(
                format!("{id}/header"),
                Role::ColumnHeader,
                "Name",
            ))
            .child(
                Node::new(format!("{id}/row"), Role::Row, "Row")
                    .child(Node::new(format!("{id}/cell"), Role::Cell, "Cell").value("Alpha")),
            );
    }
    node
}

#[test]
fn role_matrix_is_consistent_across_schema_html_and_native_dispatch() {
    let all_roles: HashSet<Role> = Role::ALL.into_iter().collect();
    assert_eq!(all_roles.len(), Role::ALL.len(), "duplicate Role in ALL");
    assert_eq!(
        all_roles.len(),
        94,
        "Role::ALL count changed; update shared contract tests and docs"
    );

    // Schema list matches Role::ALL exactly.
    let schema_roles: Vec<Role> = all_schemas()
        .iter()
        .map(|component| component.role)
        .collect();
    let schema_set: HashSet<Role> = schema_roles.iter().copied().collect();
    assert_eq!(
        schema_set, all_roles,
        "ComponentSchema registry must cover Role::ALL"
    );
    assert_eq!(
        schema_roles.len(),
        all_roles.len(),
        "duplicate schema entry"
    );
    for role in Role::ALL {
        assert_eq!(schema(role).role, role, "schema({role:?}) mismatch");
    }

    // Native dispatch must cover every role exactly once: either a dedicated
    // renderer or the documented generic fallback.
    let advertised: HashSet<Role> = SUPPORTED_ROLES.iter().copied().collect();
    assert_eq!(
        advertised.len(),
        SUPPORTED_ROLES.len(),
        "SUPPORTED_ROLES contains duplicates"
    );
    let from_helper: Vec<Role> = supported_roles();
    assert_eq!(
        from_helper,
        Role::ALL
            .into_iter()
            .filter(|role| advertised.contains(role))
            .collect::<Vec<_>>(),
        "supported_roles() must follow Role::ALL order and SUPPORTED_ROLES"
    );
    let fallback = fallback_roles();
    assert_eq!(
        supported_roles().len() + fallback.len(),
        Role::ALL.len(),
        "supported + fallback must partition Role::ALL"
    );
    assert_eq!(fallback.iter().copied().collect::<HashSet<_>>(), {
        let supported: HashSet<Role> = supported_roles().into_iter().collect();
        all_roles
            .iter()
            .copied()
            .filter(|role| !supported.contains(role))
            .collect::<HashSet<_>>()
    });

    let mut supported_kinds: HashMap<&str, Role> = HashMap::new();
    for role in Role::ALL {
        let kind = RenderKind::for_role(role);
        let supported = kind.is_supported();
        assert_eq!(
            supported,
            kind != RenderKind::Fallback,
            "{role:?}: RenderKind::is_supported disagrees with Fallback"
        );
        assert_eq!(
            supported,
            is_supported(role),
            "{role:?}: is_supported disagrees with RenderKind::for_role"
        );
        assert_eq!(
            supported,
            advertised.contains(&role),
            "{role:?}: SUPPORTED_ROLES disagrees with RenderKind::for_role"
        );
        assert!(
            schema_set.contains(&role),
            "{role:?}: every native role (supported or fallback) needs an HTML schema"
        );
        if supported {
            let name = kind.name();
            assert!(
                name != "fallback" && !name.is_empty(),
                "{role:?}: supported render kind needs a stable non-fallback name"
            );
            if let Some(previous) = supported_kinds.insert(name, role) {
                assert_eq!(
                    previous, role,
                    "two supported roles share RenderKind::name `{name}`"
                );
            }
        } else {
            assert_eq!(
                kind.name(),
                "fallback",
                "{role:?}: unexpected fallback name"
            );
        }
    }

    // HTML preview renders every role in Role::ALL (dedicated renderer or
    // generic component fallback) and emits its `data-node` hook.
    let mut card = Node::new("matrix/card", Role::Card, "Role matrix");
    for role in Role::ALL {
        if matches!(role, Role::Window | Role::Screen) {
            continue;
        }
        card = card.child(baseline_node(role, &format!("matrix/{}", role.as_str())));
    }
    let tree = SemanticTree::new(
        Node::new("matrix/window", Role::Window, "Matrix")
            .child(Node::new("matrix/screen", Role::Screen, "Matrix").child(card)),
    );
    let html = render_document(&tree, &RenderOptions::default());
    for role in Role::ALL {
        let id = match role {
            Role::Window => "matrix/window".to_string(),
            Role::Screen => "matrix/screen".to_string(),
            other => format!("matrix/{}", other.as_str()),
        };
        assert!(
            html.contains(&format!("data-node=\"{id}\"")),
            "HTML preview missing data-node hook for role {}",
            role.as_str()
        );
    }
}

fn color_in(css: &BTreeMap<String, String>, var: &str) -> Color {
    let raw = css
        .get(var)
        .unwrap_or_else(|| panic!("missing CSS variable {var}"));
    Color::parse(raw).unwrap_or_else(|| panic!("cannot parse color {var}: {raw}"))
}

fn px_in(css: &BTreeMap<String, String>, var: &str) -> f32 {
    let raw = css
        .get(var)
        .unwrap_or_else(|| panic!("missing CSS variable {var}"));
    trel_render_gpui::theme::parse_px(raw)
        .unwrap_or_else(|| panic!("cannot parse pixel length {var}: {raw}"))
}

fn shadow_in(css: &BTreeMap<String, String>, var: &str) -> Shadow {
    let raw = css
        .get(var)
        .unwrap_or_else(|| panic!("missing CSS variable {var}"));
    Shadow::parse(raw).unwrap_or_else(|| panic!("cannot parse shadow {var}: {raw}"))
}

fn font_in(css: &BTreeMap<String, String>, var: &str) -> FontStack {
    let raw = css
        .get(var)
        .unwrap_or_else(|| panic!("missing CSS variable {var}"));
    FontStack::parse(raw)
}

/// Asserts that `ResolvedTheme` matches every mapped token in `css` and that
/// the mapping covers exactly the public `trel_theme::tokens()` list.
fn assert_theme_matches_css(theme: &ResolvedTheme, css: &BTreeMap<String, String>, label: &str) {
    let colors = &theme.colors;
    assert_eq!(
        colors.canvas,
        color_in(css, "--bg-canvas"),
        "{label}: canvas"
    );
    assert_eq!(
        colors.subtle,
        color_in(css, "--bg-subtle"),
        "{label}: subtle"
    );
    assert_eq!(colors.hover, color_in(css, "--bg-hover"), "{label}: hover");
    assert_eq!(colors.ink, color_in(css, "--ink-primary"), "{label}: ink");
    assert_eq!(
        colors.ink_secondary,
        color_in(css, "--ink-secondary"),
        "{label}: ink_secondary"
    );
    assert_eq!(
        colors.ink_muted,
        color_in(css, "--ink-muted"),
        "{label}: ink_muted"
    );
    assert_eq!(
        colors.hairline,
        color_in(css, "--border-hairline"),
        "{label}: hairline"
    );
    assert_eq!(
        colors.strong,
        color_in(css, "--border-strong"),
        "{label}: strong"
    );
    assert_eq!(colors.btn_bg, color_in(css, "--btn-bg"), "{label}: btn_bg");
    assert_eq!(
        colors.btn_ink,
        color_in(css, "--btn-ink"),
        "{label}: btn_ink"
    );
    assert_eq!(
        colors.btn_hover,
        color_in(css, "--btn-hover"),
        "{label}: btn_hover"
    );
    assert_eq!(
        colors.accent_dot,
        color_in(css, "--accent-dot"),
        "{label}: accent_dot"
    );
    assert_eq!(
        colors.accent_ink,
        color_in(css, "--accent-ink"),
        "{label}: accent_ink"
    );
    assert_eq!(
        colors.video_canvas,
        color_in(css, "--video-canvas"),
        "{label}: video_canvas"
    );
    assert_eq!(
        colors.accent_halo,
        color_in(css, "--accent-halo"),
        "{label}: accent_halo"
    );
    assert_eq!(
        colors.accent_soft,
        color_in(css, "--accent-soft"),
        "{label}: accent_soft"
    );
    assert_eq!(
        colors.focus_ring,
        color_in(css, "--focus-ring"),
        "{label}: focus_ring"
    );
    assert_eq!(colors.scrim, color_in(css, "--scrim"), "{label}: scrim");
    assert_eq!(
        colors.inverse_muted,
        color_in(css, "--inverse-muted"),
        "{label}: inverse_muted"
    );
    assert_eq!(
        colors.spinner_track,
        color_in(css, "--spinner-track"),
        "{label}: spinner_track"
    );
    assert_eq!(
        colors.spinner_inverse,
        color_in(css, "--spinner-inverse"),
        "{label}: spinner_inverse"
    );
    assert_eq!(
        colors.ink_soft,
        color_in(css, "--ink-soft"),
        "{label}: ink_soft"
    );
    let sem = &colors.semantic;
    let color = |var: &str| color_in(css, var);
    for (actual, var, name) in [
        (sem.surface.canvas, "--surface-canvas", "surface.canvas"),
        (sem.surface.subtle, "--surface-subtle", "surface.subtle"),
        (sem.surface.sunken, "--surface-sunken", "surface.sunken"),
        (sem.surface.raised, "--surface-raised", "surface.raised"),
        (sem.surface.overlay, "--surface-overlay", "surface.overlay"),
        (sem.surface.hover, "--surface-hover", "surface.hover"),
        (sem.surface.active, "--surface-active", "surface.active"),
        (
            sem.surface.selected,
            "--surface-selected",
            "surface.selected",
        ),
        (sem.text.primary, "--text-primary", "text.primary"),
        (sem.text.secondary, "--text-secondary", "text.secondary"),
        (sem.text.tertiary, "--text-tertiary", "text.tertiary"),
        (sem.text.muted, "--text-muted", "text.muted"),
        (sem.text.inverse, "--text-inverse", "text.inverse"),
        (sem.text.accent, "--text-accent", "text.accent"),
        (sem.text.link, "--text-link", "text.link"),
        (sem.border.default, "--border-default", "border.default"),
        (sem.border.focus, "--border-focus", "border.focus"),
        (sem.accent.default, "--accent-default", "accent.default"),
        (sem.accent.soft, "--accent-soft-color", "accent.soft"),
        (sem.accent.hover, "--accent-hover", "accent.hover"),
        (sem.accent.ink, "--accent-ink-color", "accent.ink"),
        (sem.chart[0], "--chart-1", "chart.1"),
        (sem.chart[1], "--chart-2", "chart.2"),
        (sem.chart[2], "--chart-3", "chart.3"),
        (sem.chart[3], "--chart-4", "chart.4"),
        (sem.chart[4], "--chart-5", "chart.5"),
        (sem.sidebar.bg, "--sidebar-bg", "sidebar.bg"),
        (sem.sidebar.fg, "--sidebar-fg", "sidebar.fg"),
        (sem.sidebar.primary, "--sidebar-primary", "sidebar.primary"),
        (
            sem.sidebar.primary_fg,
            "--sidebar-primary-fg",
            "sidebar.primary_fg",
        ),
        (sem.sidebar.accent, "--sidebar-accent", "sidebar.accent"),
        (
            sem.sidebar.accent_fg,
            "--sidebar-accent-fg",
            "sidebar.accent_fg",
        ),
        (sem.sidebar.border, "--sidebar-border", "sidebar.border"),
        (sem.sidebar.ring, "--sidebar-ring", "sidebar.ring"),
        (sem.syntax.bg, "--syntax-bg", "syntax.bg"),
        (
            sem.syntax.line_number,
            "--syntax-line-number",
            "syntax.line_number",
        ),
        (sem.syntax.keyword, "--syntax-keyword", "syntax.keyword"),
        (sem.syntax.string, "--syntax-string", "syntax.string"),
        (sem.syntax.comment, "--syntax-comment", "syntax.comment"),
        (sem.syntax.diff_add, "--syntax-diff-add", "syntax.diff_add"),
        (sem.syntax.diff_del, "--syntax-diff-del", "syntax.diff_del"),
        (
            sem.chat.user_bubble_bg,
            "--chat-user-bubble-bg",
            "chat.user_bubble_bg",
        ),
        (
            sem.chat.user_bubble_fg,
            "--chat-user-bubble-fg",
            "chat.user_bubble_fg",
        ),
        (
            sem.chat.assistant_surface,
            "--chat-assistant-surface",
            "chat.assistant_surface",
        ),
        (
            sem.chat.reasoning_bg,
            "--chat-reasoning-bg",
            "chat.reasoning_bg",
        ),
        (
            sem.chat.tool_card_bg,
            "--chat-tool-card-bg",
            "chat.tool_card_bg",
        ),
        (
            sem.chat.status_running,
            "--chat-status-running",
            "chat.status_running",
        ),
        (
            sem.chat.status_done,
            "--chat-status-done",
            "chat.status_done",
        ),
        (
            sem.chat.status_error,
            "--chat-status-error",
            "chat.status_error",
        ),
    ] {
        assert_eq!(actual, color(var), "{label}: {name}");
    }
    for (palette, prefix) in [
        (&sem.status.info, "info"),
        (&sem.status.success, "success"),
        (&sem.status.warning, "warning"),
        (&sem.status.danger, "danger"),
    ] {
        assert_eq!(
            palette.bg,
            color(&format!("--status-{prefix}-bg")),
            "{label}: status.{prefix}.bg"
        );
        assert_eq!(
            palette.fg,
            color(&format!("--status-{prefix}-fg")),
            "{label}: status.{prefix}.fg"
        );
        assert_eq!(
            palette.border,
            color(&format!("--status-{prefix}-border")),
            "{label}: status.{prefix}.border"
        );
        assert_eq!(
            palette.solid,
            color(&format!("--status-{prefix}-solid")),
            "{label}: status.{prefix}.solid"
        );
        assert_eq!(
            palette.on_solid,
            color(&format!("--status-{prefix}-on-solid")),
            "{label}: status.{prefix}.on_solid"
        );
    }
    assert_eq!(
        theme.font_sizes.xs,
        px_in(css, "--font-size-xs"),
        "{label}: font-size xs"
    );
    assert_eq!(
        theme.font_sizes.sm,
        px_in(css, "--font-size-sm"),
        "{label}: font-size sm"
    );
    assert_eq!(
        theme.font_sizes.base,
        px_in(css, "--font-size-base"),
        "{label}: font-size base"
    );
    assert_eq!(
        theme.font_sizes.lg,
        px_in(css, "--font-size-lg"),
        "{label}: font-size lg"
    );
    assert_eq!(
        theme.font_sizes.xl,
        px_in(css, "--font-size-xl"),
        "{label}: font-size xl"
    );
    assert_eq!(
        theme.font_sizes.xxl,
        px_in(css, "--font-size-2xl"),
        "{label}: font-size 2xl"
    );
    let number_f32 = |var: &str| -> f32 {
        css.get(var)
            .unwrap_or_else(|| panic!("{label}: missing {var}"))
            .trim()
            .parse::<f32>()
            .unwrap_or_else(|_| panic!("{label}: cannot parse {var}"))
    };
    assert_eq!(
        theme.font_weights.regular,
        number_f32("--font-weight-regular") as u16
    );
    assert_eq!(
        theme.font_weights.medium,
        number_f32("--font-weight-medium") as u16
    );
    assert_eq!(
        theme.font_weights.semibold,
        number_f32("--font-weight-semibold") as u16
    );
    assert_eq!(
        theme.font_weights.bold,
        number_f32("--font-weight-bold") as u16
    );
    assert_eq!(theme.line_heights.tight, number_f32("--line-height-tight"));
    assert_eq!(
        theme.line_heights.normal,
        number_f32("--line-height-normal")
    );
    assert_eq!(
        theme.line_heights.relaxed,
        number_f32("--line-height-relaxed")
    );

    assert_eq!(
        theme.fonts.display,
        font_in(css, "--font-display"),
        "{label}: display font"
    );
    assert_eq!(
        theme.fonts.body,
        font_in(css, "--font-body"),
        "{label}: body font"
    );
    assert_eq!(
        theme.fonts.mono,
        font_in(css, "--font-mono"),
        "{label}: mono font"
    );

    let Radii {
        sm,
        md,
        lg,
        base,
        xl,
    } = theme.radii;
    assert_eq!(sm, px_in(css, "--radius-sm"), "{label}: radius sm");
    assert_eq!(md, px_in(css, "--radius-md"), "{label}: radius md");
    assert_eq!(lg, px_in(css, "--radius-lg"), "{label}: radius lg");
    assert_eq!(base, px_in(css, "--radius-base"), "{label}: radius base");
    assert_eq!(xl, px_in(css, "--radius-xl"), "{label}: radius xl");

    let Spacing {
        xxs,
        xs,
        sm,
        md,
        lg,
        xl,
        xxl,
        xxxl,
    } = theme.spacing;
    assert_eq!(xxs, px_in(css, "--space-xxs"), "{label}: space xxs");
    assert_eq!(xs, px_in(css, "--space-xs"), "{label}: space xs");
    assert_eq!(sm, px_in(css, "--space-sm"), "{label}: space sm");
    assert_eq!(md, px_in(css, "--space-md"), "{label}: space md");
    assert_eq!(lg, px_in(css, "--space-lg"), "{label}: space lg");
    assert_eq!(xl, px_in(css, "--space-xl"), "{label}: space xl");
    assert_eq!(xxl, px_in(css, "--space-2xl"), "{label}: space 2xl");
    assert_eq!(xxxl, px_in(css, "--space-3xl"), "{label}: space 3xl");

    let Shadows {
        whisper,
        dialog,
        focus_halo,
        toast,
        tooltip,
        float,
        drawer,
        drawer_left,
        sheet,
        knob,
        elevation,
    } = &theme.shadows;
    assert_eq!(
        *whisper,
        shadow_in(css, "--shadow-whisper"),
        "{label}: whisper"
    );
    assert_eq!(
        *dialog,
        shadow_in(css, "--shadow-dialog"),
        "{label}: dialog"
    );
    assert_eq!(
        *focus_halo,
        shadow_in(css, "--focus-halo"),
        "{label}: focus halo"
    );
    assert_eq!(*toast, shadow_in(css, "--shadow-toast"), "{label}: toast");
    assert_eq!(
        *tooltip,
        shadow_in(css, "--shadow-tooltip"),
        "{label}: tooltip"
    );
    assert_eq!(*float, shadow_in(css, "--shadow-float"), "{label}: float");
    assert_eq!(
        *drawer,
        shadow_in(css, "--shadow-drawer"),
        "{label}: drawer"
    );
    assert_eq!(
        *drawer_left,
        shadow_in(css, "--shadow-drawer-left"),
        "{label}: drawer left"
    );
    assert_eq!(*sheet, shadow_in(css, "--shadow-sheet"), "{label}: sheet");
    assert_eq!(*knob, shadow_in(css, "--shadow-knob"), "{label}: knob");
    for (index, shadow) in elevation.iter().enumerate() {
        assert_eq!(
            *shadow,
            shadow_in(css, &format!("--elevation-{index}")),
            "{label}: elevation {index}"
        );
    }

    assert_eq!(
        theme.motion.duration_fast,
        trel_render_gpui::theme::parse_duration(css.get("--motion-duration-fast").unwrap())
            .unwrap(),
        "{label}: duration fast"
    );
    assert_eq!(
        theme.motion.duration_base,
        trel_render_gpui::theme::parse_duration(css.get("--motion-duration-base").unwrap())
            .unwrap(),
        "{label}: duration base"
    );
    let number = |var: &str| -> f32 {
        css.get(var)
            .unwrap_or_else(|| panic!("{label}: missing {var}"))
            .trim()
            .parse::<f32>()
            .unwrap_or_else(|_| panic!("{label}: cannot parse {var}"))
    };
    assert_eq!(
        theme.motion.spring_stiffness,
        number("--motion-spring-stiffness"),
        "{label}: spring stiffness"
    );
    assert_eq!(
        theme.motion.spring_damping,
        number("--motion-spring-damping"),
        "{label}: spring damping"
    );
    assert_eq!(
        theme.motion.ease,
        Easing::parse(css.get("--ease").unwrap()).unwrap(),
        "{label}: ease"
    );

    // The mapped variable set must be exactly the token registry; adding a new
    // token to trel-theme requires wiring it into the GPUI bridge test.
    let mapped = [
        "--bg-canvas",
        "--bg-subtle",
        "--bg-hover",
        "--ink-primary",
        "--ink-secondary",
        "--ink-muted",
        "--border-hairline",
        "--border-strong",
        "--btn-bg",
        "--btn-ink",
        "--btn-hover",
        "--accent-dot",
        "--accent-ink",
        "--video-canvas",
        "--accent-halo",
        "--accent-soft",
        "--focus-ring",
        "--scrim",
        "--inverse-muted",
        "--spinner-track",
        "--spinner-inverse",
        "--ink-soft",
        "--font-display",
        "--font-body",
        "--font-mono",
        "--radius-sm",
        "--radius-md",
        "--radius-lg",
        "--space-xxs",
        "--space-xs",
        "--space-sm",
        "--space-md",
        "--space-lg",
        "--space-xl",
        "--space-2xl",
        "--space-3xl",
        "--shadow-whisper",
        "--shadow-dialog",
        "--focus-halo",
        "--shadow-toast",
        "--shadow-tooltip",
        "--shadow-float",
        "--shadow-drawer",
        "--shadow-drawer-left",
        "--shadow-sheet",
        "--shadow-knob",
        "--motion-duration-fast",
        "--motion-duration-base",
        "--motion-spring-stiffness",
        "--motion-spring-damping",
        "--ease",
        "--surface-canvas",
        "--surface-subtle",
        "--surface-sunken",
        "--surface-raised",
        "--surface-overlay",
        "--surface-hover",
        "--surface-active",
        "--surface-selected",
        "--text-primary",
        "--text-secondary",
        "--text-tertiary",
        "--text-muted",
        "--text-inverse",
        "--text-accent",
        "--text-link",
        "--border-default",
        "--border-focus",
        "--status-info-bg",
        "--status-info-fg",
        "--status-info-border",
        "--status-info-solid",
        "--status-info-on-solid",
        "--status-success-bg",
        "--status-success-fg",
        "--status-success-border",
        "--status-success-solid",
        "--status-success-on-solid",
        "--status-warning-bg",
        "--status-warning-fg",
        "--status-warning-border",
        "--status-warning-solid",
        "--status-warning-on-solid",
        "--status-danger-bg",
        "--status-danger-fg",
        "--status-danger-border",
        "--status-danger-solid",
        "--status-danger-on-solid",
        "--accent-default",
        "--accent-soft-color",
        "--accent-hover",
        "--accent-ink-color",
        "--chart-1",
        "--chart-2",
        "--chart-3",
        "--chart-4",
        "--chart-5",
        "--sidebar-bg",
        "--sidebar-fg",
        "--sidebar-primary",
        "--sidebar-primary-fg",
        "--sidebar-accent",
        "--sidebar-accent-fg",
        "--sidebar-border",
        "--sidebar-ring",
        "--elevation-0",
        "--elevation-1",
        "--elevation-2",
        "--elevation-3",
        "--syntax-bg",
        "--syntax-line-number",
        "--syntax-keyword",
        "--syntax-string",
        "--syntax-comment",
        "--syntax-diff-add",
        "--syntax-diff-del",
        "--chat-user-bubble-bg",
        "--chat-user-bubble-fg",
        "--chat-assistant-surface",
        "--chat-reasoning-bg",
        "--chat-tool-card-bg",
        "--chat-status-running",
        "--chat-status-done",
        "--chat-status-error",
        "--font-size-xs",
        "--font-size-sm",
        "--font-size-base",
        "--font-size-lg",
        "--font-size-xl",
        "--font-size-2xl",
        "--font-weight-regular",
        "--font-weight-medium",
        "--font-weight-semibold",
        "--font-weight-bold",
        "--line-height-tight",
        "--line-height-normal",
        "--line-height-relaxed",
        "--radius-base",
        "--radius-xl",
    ];
    let mapped_set: BTreeSet<&str> = mapped.into_iter().collect();
    let registry: BTreeSet<&str> = trel_theme::tokens()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        mapped_set, registry,
        "{label}: GPUI theme bridge must map exactly the trel-theme token registry"
    );
    for name in &mapped {
        assert!(
            css.contains_key(*name),
            "{label}: CSS variables missing mapped token {name}"
        );
    }
}

fn assert_scheme_consistency(theme: &Theme, scheme: ColorScheme, label: &str) {
    let (css_block, lookup) = match scheme {
        ColorScheme::Light => (theme.css_variables(), "light"),
        ColorScheme::Dark => (theme.css_variables_dark(), "dark"),
    };
    let css = parse_css_variables(&css_block);
    let resolved = ResolvedTheme::new(theme, scheme);
    assert!(
        resolved.warnings.is_empty(),
        "{label} ({lookup}): unexpected native parse warnings: {:?}",
        resolved.warnings
    );
    assert_eq!(resolved.scheme, scheme);
    assert_theme_matches_css(&resolved, &css, &format!("{label} ({lookup})"));

    // `Theme::get`/`get_dark` must agree with the CSS blocks emitted into HTML.
    for (name, value) in &css {
        let direct = match scheme {
            ColorScheme::Light => theme.get(name),
            ColorScheme::Dark => theme.get_dark(name),
        };
        assert_eq!(
            direct,
            Some(value.as_str()),
            "{label} ({lookup}): CSS block and Theme lookup disagree for {name}"
        );
    }

    // HTML document output embeds the same token blocks.
    let tree = SemanticTree::new(Node::new("app", Role::Window, "Theme").child(
        Node::new("screen", Role::Screen, "Theme").child(Node::new(
            "title",
            Role::Heading,
            "Theme",
        )),
    ));
    let options = RenderOptions {
        theme_tokens: Some(theme.clone()),
        theme: Some(match scheme {
            ColorScheme::Light => "light".to_string(),
            ColorScheme::Dark => "dark".to_string(),
        }),
        ..RenderOptions::default()
    };
    let html = render_document(&tree, &options);
    assert!(
        html.contains(&theme.css_variables()),
        "{label} ({lookup}): HTML preview does not embed theme light CSS variables"
    );
    assert!(
        html.contains(&theme.css_variables_dark()),
        "{label} ({lookup}): HTML preview does not embed theme dark CSS variables"
    );
}

#[test]
fn builtin_theme_resolves_consistently_in_html_and_gpui() {
    let light = Theme::light();
    let dark = Theme::dark();
    assert_scheme_consistency(&light, ColorScheme::Light, "builtin light");
    assert_scheme_consistency(&light, ColorScheme::Dark, "builtin light theme dark set");
    assert_scheme_consistency(&dark, ColorScheme::Light, "builtin dark theme light set");
    assert_scheme_consistency(&dark, ColorScheme::Dark, "builtin dark");
    let shadcn = Theme::builtin("shadcn-zinc").expect("builtin shadcn theme");
    assert_scheme_consistency(&shadcn, ColorScheme::Light, "builtin shadcn-zinc light");
    assert_scheme_consistency(&shadcn, ColorScheme::Dark, "builtin shadcn-zinc dark");
}

const CUSTOM_THEME: &str = r##"
[color]
canvas = "#101112"
subtle = "#18191A"
hover = "#202122"
ink = "#F0F1F2"
secondary = "#A0A1A2"
muted = "#707172"
hairline = "#303132"
strong = "#505152"
btn_bg = "#F0F1F2"
btn_ink = "#101112"
btn_hover = "#D0D1D2"
accent_dot = "#FF5500"
accent_ink = "#000000"
video = "#010203"
[font]
display = "'Display Sans', sans-serif"
body = "'Body Sans', sans-serif"
mono = "'JetBrains Mono', monospace"
[radius]
sm = 4
md = 10
lg = 14
[space]
xxs = 3
xs = 5
sm = 9
md = 13
lg = 17
xl = 25
2xl = 28
3xl = 52
[shadow]
whisper = "0 1px 2px rgba(0, 0, 0, 0.05)"
dialog = "0 1px 2px rgba(0, 0, 0, 0.05), 0 16px 40px rgba(0, 0, 0, 0.6)"
focus_halo = "0 0 0 2px rgba(255, 0, 0, 0.25)"
toast = "0 8px 24px rgba(0, 0, 0, 0.4)"
tooltip = "0 4px 12px rgba(0, 0, 0, 0.4)"
float = "0 8px 24px rgba(0, 0, 0, 0.4)"
drawer = "-16px 0 40px rgba(0, 0, 0, 0.4)"
drawer_left = "16px 0 40px rgba(0, 0, 0, 0.4)"
sheet = "0 -16px 40px rgba(0, 0, 0, 0.4)"
knob = "0 1px 2px rgba(0, 0, 0, 0.3)"
[motion]
duration_fast = 120
duration_base = 300
spring_stiffness = 300
spring_damping = 30
ease = "cubic-bezier(0.1, 0.2, 0.3, 0.4)"
[effect]
accent_halo = "rgba(255, 85, 0, 0.2)"
accent_soft = "rgba(255, 85, 0, 0.1)"
focus_ring = "rgba(255, 85, 0, 0.5)"
scrim = "rgba(0, 0, 0, 0.5)"
inverse_muted = "rgba(255, 255, 255, 0.7)"
spinner_track = "rgba(255, 255, 255, 0.2)"
spinner_inverse = "rgba(0, 0, 0, 0.2)"
ink_soft = "rgba(255, 255, 255, 0.08)"
[dark.color]
canvas = "#050505"
ink = "#FAFAFA"
accent_dot = "#3B9EFF"
[dark.font]
body = "'Dark Body', serif"
[dark.radius]
lg = 16
[dark.space]
lg = 20
[dark.shadow]
dialog = "0 12px 32px rgba(0, 0, 0, 0.7)"
[dark.motion]
duration_base = 260
ease = "cubic-bezier(0.4, 0.0, 0.2, 1)"
[dark.effect]
focus_ring = "rgba(10, 200, 100, 0.6)"
"##;

#[test]
fn custom_theme_overrides_resolve_consistently_in_html_and_gpui() {
    let theme = Theme::from_toml(CUSTOM_THEME).expect("custom theme should parse");
    assert_scheme_consistency(&theme, ColorScheme::Light, "custom theme");
    assert_scheme_consistency(&theme, ColorScheme::Dark, "custom theme dark set");

    let resolved_light = ResolvedTheme::new(&theme, ColorScheme::Light);
    assert_eq!(
        resolved_light.colors.canvas,
        Color::parse("#101112").unwrap()
    );
    assert_eq!(
        resolved_light.colors.accent_dot,
        Color::parse("#FF5500").unwrap()
    );
    assert_eq!(resolved_light.radii.md, 10.0);
    assert_eq!(resolved_light.spacing.xxl, 28.0);
    assert_eq!(resolved_light.motion.duration_fast.as_millis(), 120);

    let resolved_dark = ResolvedTheme::new(&theme, ColorScheme::Dark);
    assert_eq!(
        resolved_dark.colors.canvas,
        Color::parse("#050505").unwrap()
    );
    assert_eq!(resolved_dark.radii.lg, 16.0);
    assert_eq!(resolved_dark.spacing.lg, 20.0);
    assert_eq!(resolved_dark.motion.duration_base.as_millis(), 260);
}

#[test]
fn gradient_angle_shared_convention_matches_compiled_style_and_html() {
    // Core/Trel convention: 0 degrees = left-to-right, 90 = top-to-bottom.
    // CSS and GPUI both use 0 = toward top, increasing clockwise, so renderers
    // map core -> CSS/GPUI with `(angle + 90).rem_euclid(360)`.
    // `trel-render-gpui` performs the same mapping in `gradient_angle`.
    let cases = [
        (0.0_f32, 90.0_f32),
        (90.0, 180.0),
        (180.0, 270.0),
        (270.0, 0.0),
        (-90.0, 0.0),
        (360.0, 90.0),
        (-450.0, 0.0),
        (450.0, 180.0),
    ];
    let theme = Theme::shadcn_zinc();
    let resolver = StyleResolver::new(&theme, ThemeScheme::Light);
    for (core_angle, expected_css) in cases {
        let node = Node::new("gradient", Role::Row, "Gradient").style(NodeStyle {
            background: Some(Background::LinearGradient {
                angle: core_angle,
                stops: vec![
                    GradientStop {
                        color: ColorRef::hex("#FF0000"),
                        position: 0.0,
                    },
                    GradientStop {
                        color: ColorRef::hex("#0000FF"),
                        position: 100.0,
                    },
                ],
            }),
            ..NodeStyle::new()
        });
        let compiled = resolver.resolve_node(&node);
        match compiled.background {
            Some(CompiledBackground::LinearGradient { angle, stops }) => {
                assert_eq!(angle, core_angle, "compiled style preserves core angle");
                assert_eq!(stops.len(), 2);
                assert_eq!(stops[0].position, 0.0);
                assert_eq!(stops[1].position, 100.0);
            }
            other => panic!("expected compiled gradient, got {other:?}"),
        }

        let tree = SemanticTree::new(
            Node::new("app", Role::Window, "Demo")
                .child(Node::new("screen", Role::Screen, "Demo").child(node)),
        );
        let html = render_document(&tree, &RenderOptions::default());
        let expected = format!(
            "linear-gradient({}deg, #FF0000 0%, #0000FF 100%)",
            if expected_css.fract() == 0.0 {
                format!("{}", expected_css as i32)
            } else {
                expected_css.to_string()
            }
        );
        assert!(
            html.contains(&expected),
            "core {core_angle}deg should emit `{expected}` in HTML"
        );
    }
}

#[test]
fn positioned_offsets_and_z_index_are_consistent_across_schema_compiled_style_and_html() {
    let overlay = Node::new("overlay", Role::Positioned, "Overlay")
        .description("top=20 left=30")
        .style(NodeStyle::new().z_index(40))
        .child(Node::new("overlay/content", Role::Text, "Overlay content"));
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "Demo")
            .child(Node::new("screen", Role::Screen, "Demo").child(overlay)),
    );
    let issues = validate_tree_props(&tree);
    assert!(
        issues.is_empty(),
        "positioned offsets must pass strict schema validation: {issues:#?}"
    );

    let theme = Theme::shadcn_zinc();
    let compiled = StyleResolver::new(&theme, ThemeScheme::Light)
        .resolve_node(tree.root.find("overlay").expect("overlay"));
    assert_eq!(compiled.z_index, Some(40));
    assert_eq!(compiled.background, None);

    let html = render_document(&tree, &RenderOptions::default());
    assert!(
        html.contains("position:absolute;top:20px;left:30px;"),
        "HTML should emit absolute positioned offsets"
    );
    assert!(
        html.contains("z-index:40;"),
        "HTML should serialize compiled z_index"
    );
}
