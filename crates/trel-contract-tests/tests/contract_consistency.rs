//! Shared HTML/theme contract consistency tests.
//!
//! These tests guard the parts of the "same semantic tree drives every
//! backend" promise that are observable without a GPU: the role/schema
//! registry, the HTML preview hooks and the theme tokens shared by
//! `trel-theme` and the HTML CSS variables.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use trel_core::props::{all_schemas, schema};
use trel_core::{
    validate_tree_props, Background, ColorRef, GradientStop, Node, NodeStyle, Role, SemanticTree,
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
fn role_matrix_is_consistent_across_schema_and_html() {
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
    let issues = validate_tree_props(&tree);
    assert!(
        issues.is_empty(),
        "baseline matrix tree should be schema-valid: {issues:#?}"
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

fn assert_scheme_consistency(theme: &Theme, scheme: ThemeScheme, label: &str) {
    let (css_block, lookup) = match scheme {
        ThemeScheme::Light => (theme.css_variables(), "light"),
        ThemeScheme::Dark => (theme.css_variables_dark(), "dark"),
    };
    let css = parse_css_variables(&css_block);
    let registry: BTreeSet<&str> = trel_theme::tokens()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    for name in &registry {
        assert!(
            css.contains_key(*name),
            "{label} ({lookup}): CSS variables missing registry token {name}"
        );
    }

    // `Theme::get`/`get_dark` must agree with the CSS blocks emitted into HTML.
    for (name, value) in &css {
        let direct = match scheme {
            ThemeScheme::Light => theme.get(name),
            ThemeScheme::Dark => theme.get_dark(name),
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
            ThemeScheme::Light => "light".to_string(),
            ThemeScheme::Dark => "dark".to_string(),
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
fn builtin_theme_resolves_consistently_in_html_css_and_lookup() {
    let light = Theme::light();
    let dark = Theme::dark();
    assert_scheme_consistency(&light, ThemeScheme::Light, "builtin light");
    assert_scheme_consistency(&light, ThemeScheme::Dark, "builtin light theme dark set");
    assert_scheme_consistency(&dark, ThemeScheme::Light, "builtin dark theme light set");
    assert_scheme_consistency(&dark, ThemeScheme::Dark, "builtin dark");
    let zinc = Theme::builtin("zinc").expect("builtin Trel Zinc theme");
    assert_scheme_consistency(&zinc, ThemeScheme::Light, "builtin zinc light");
    assert_scheme_consistency(&zinc, ThemeScheme::Dark, "builtin zinc dark");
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
fn custom_theme_overrides_resolve_consistently_in_html_css_and_lookup() {
    let theme = Theme::from_toml(CUSTOM_THEME).expect("custom theme should parse");
    assert_scheme_consistency(&theme, ThemeScheme::Light, "custom theme");
    assert_scheme_consistency(&theme, ThemeScheme::Dark, "custom theme dark set");
    assert_eq!(theme.get("--bg-canvas"), Some("#101112"));
    assert_eq!(theme.get("--accent-dot"), Some("#FF5500"));
    assert_eq!(theme.get("--radius-md"), Some("10px"));
    assert_eq!(theme.get("--space-2xl"), Some("28px"));
    assert_eq!(theme.get("--motion-duration-fast"), Some("120ms"));
    assert_eq!(theme.get_dark("--bg-canvas"), Some("#050505"));
    assert_eq!(theme.get_dark("--radius-lg"), Some("16px"));
    assert_eq!(theme.get_dark("--space-lg"), Some("20px"));
    assert_eq!(theme.get_dark("--motion-duration-base"), Some("260ms"));
}

#[test]
fn gradient_angle_shared_convention_matches_compiled_style_and_html() {
    // Core/Trel convention: 0 degrees = left-to-right, 90 = top-to-bottom.
    // CSS uses 0 = toward top, increasing clockwise, so the HTML renderer maps
    // the core convention with `(angle + 90).rem_euclid(360)`.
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
    let theme = Theme::zinc();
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

    let theme = Theme::zinc();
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
