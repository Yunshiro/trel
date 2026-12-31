//! shadcn/ui parity catalog and coverage contract.
//!
//! The plan in `docs/STYLE_SYSTEM_PLAN.md` tracks the 67 component/composition entries
//! from <https://ui.shadcn.com/docs/components> (2026-12-31). This test is the executable
//! checklist: every entry must map to one or more valid Trel roles, appear in the
//! generated gallery with its primary role, and resolve through the theme-backed
//! style pipeline in both light and dark schemes without diagnostics.

use std::collections::HashSet;

use trel_core::{Border, ColorRef, Dimension, Edges, Node, NodeStyle, Radius, Role};
use trel_render_html::gallery::{gallery_tree, SHADCN_PARITY_ENTRIES};
use trel_theme::{validate_node_style, StyleResolver, Theme, ThemeScheme, SHADCN_COMPONENTS};

struct ParityEntry {
    name: &'static str,
    roles: &'static [Role],
    variant: Option<&'static str>,
    size: Option<&'static str>,
}

/// The canonical 67 shadcn/ui docs entries, grouped in plan order (WP2, WP3, WP4,
/// WP5, WP6). `roles[0]` is the primary Trel role used by the parity gallery node;
/// the remaining roles document the composition surface.
const ENTRIES: &[ParityEntry] = &[
    // WP2: basic controls and form components (20)
    ParityEntry {
        name: "button",
        roles: &[Role::Button],
        variant: Some("default"),
        size: Some("md"),
    },
    ParityEntry {
        name: "button-group",
        roles: &[Role::Row, Role::Button, Role::Stack],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "input",
        roles: &[Role::TextInput],
        variant: None,
        size: Some("md"),
    },
    ParityEntry {
        name: "textarea",
        roles: &[Role::Textarea],
        variant: None,
        size: Some("md"),
    },
    ParityEntry {
        name: "input-group",
        roles: &[Role::Stack, Role::TextInput, Role::IconButton],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "input-otp",
        roles: &[Role::OtpInput],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "label",
        roles: &[Role::Text],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "field",
        roles: &[Role::FormField, Role::Text, Role::TextInput],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "checkbox",
        roles: &[Role::Checkbox],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "radio-group",
        roles: &[Role::List, Role::Radio],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "switch",
        roles: &[Role::Switch],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "slider",
        roles: &[Role::Slider],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "select",
        roles: &[Role::Combobox],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "native-select",
        roles: &[Role::Combobox],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "combobox",
        roles: &[Role::Combobox],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "calendar",
        roles: &[Role::Calendar],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "date-picker",
        roles: &[Role::DatePicker, Role::Calendar, Role::Popover],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "command",
        roles: &[Role::CommandPalette],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "toggle",
        roles: &[Role::Button, Role::Chip],
        variant: Some("outline"),
        size: Some("sm"),
    },
    ParityEntry {
        name: "toggle-group",
        roles: &[Role::SegmentedButton, Role::Button],
        variant: None,
        size: None,
    },
    // WP3: display, feedback and data components (19)
    ParityEntry {
        name: "badge",
        roles: &[Role::Badge],
        variant: Some("secondary"),
        size: Some("sm"),
    },
    ParityEntry {
        name: "avatar",
        roles: &[Role::Avatar],
        variant: None,
        size: Some("sm"),
    },
    ParityEntry {
        name: "alert",
        roles: &[Role::Banner],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "card",
        roles: &[Role::Card],
        variant: Some("outlined"),
        size: None,
    },
    ParityEntry {
        name: "separator",
        roles: &[Role::Separator],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "skeleton",
        roles: &[Role::Skeleton],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "spinner",
        roles: &[Role::Spinner],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "progress",
        roles: &[Role::Progress],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "empty",
        roles: &[Role::Empty],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "kbd",
        roles: &[Role::Tag],
        variant: Some("outline"),
        size: Some("sm"),
    },
    ParityEntry {
        name: "item",
        roles: &[Role::ListItem, Role::Row],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "table",
        roles: &[Role::Table, Role::ColumnHeader, Role::Row, Role::Cell],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "data-table",
        roles: &[
            Role::Table,
            Role::Toolbar,
            Role::Pagination,
            Role::Checkbox,
            Role::ColumnHeader,
            Role::Row,
            Role::Cell,
        ],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "chart",
        roles: &[Role::Chart],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "carousel",
        roles: &[Role::Carousel],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "code-block",
        roles: &[Role::CodeViewer],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "typography",
        roles: &[Role::Heading, Role::Text, Role::RichText],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "direction",
        roles: &[Role::Stack, Role::Row, Role::Text],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "aspect-ratio",
        roles: &[Role::Positioned, Role::Stack, Role::Image],
        variant: None,
        size: None,
    },
    // WP4: navigation and layout components (10)
    ParityEntry {
        name: "accordion",
        roles: &[Role::ExpansionTile],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "collapsible",
        roles: &[Role::ExpansionTile],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "tabs",
        roles: &[Role::TabList, Role::Tab, Role::TabPanel],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "breadcrumb",
        roles: &[Role::Breadcrumb, Role::Row, Role::Button],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "navigation-menu",
        roles: &[Role::NavigationBar, Role::PopupMenu, Role::Button],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "menubar",
        roles: &[Role::NavigationBar, Role::PopupMenu, Role::Button],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "pagination",
        roles: &[Role::Pagination],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "sidebar",
        roles: &[
            Role::NavigationDrawer,
            Role::NavigationBar,
            Role::NavigationRail,
        ],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "resizable",
        roles: &[Role::Row, Role::Separator, Role::Stack],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "scroll-area",
        roles: &[Role::Scroll, Role::Scrollbar],
        variant: None,
        size: None,
    },
    // WP5: overlays, menus and feedback (11)
    ParityEntry {
        name: "dialog",
        roles: &[Role::Dialog],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "alert-dialog",
        roles: &[Role::ConfirmDialog],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "sheet",
        roles: &[Role::BottomSheet, Role::Drawer],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "drawer",
        roles: &[Role::Drawer, Role::BottomSheet],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "popover",
        roles: &[Role::Popover],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "hover-card",
        roles: &[Role::HoverCard],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "dropdown-menu",
        roles: &[Role::PopupMenu, Role::ListItem, Role::Button],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "context-menu",
        roles: &[Role::ContextMenu, Role::Button],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "tooltip",
        roles: &[Role::Tooltip],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "toast",
        roles: &[Role::Toast],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "sonner",
        roles: &[Role::Toast, Role::Stack],
        variant: None,
        size: None,
    },
    // WP6: AI/chat and composite patterns (7)
    ParityEntry {
        name: "attachment",
        roles: &[Role::Upload, Role::ListItem, Role::Tag],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "bubble",
        roles: &[Role::Text, Role::RichText],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "marker",
        roles: &[Role::Timeline, Role::Text],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "message",
        roles: &[Role::Row, Role::Avatar, Role::RichText, Role::Text],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "message-scroller",
        roles: &[Role::Scroll, Role::List, Role::Stack],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "questionnaire",
        roles: &[
            Role::Form,
            Role::FormField,
            Role::Radio,
            Role::Checkbox,
            Role::Stepper,
        ],
        variant: None,
        size: None,
    },
    ParityEntry {
        name: "trace",
        roles: &[Role::Timeline, Role::CodeViewer],
        variant: None,
        size: None,
    },
];

fn entry_node(entry: &ParityEntry, role: Role) -> Node {
    let mut node = Node::new(format!("parity/{}", entry.name), role, entry.name);
    if let Some(variant) = entry.variant {
        node = node.variant(variant);
    }
    if let Some(size) = entry.size {
        node = node.size(size);
    }
    node
}

fn representative_style() -> NodeStyle {
    NodeStyle::new()
        .background(ColorRef::token("surface.raised"))
        .foreground(ColorRef::token("text.primary"))
        .border(Border::all(1.0, ColorRef::token("border.default")))
        .radius(Radius::Token("radius.md".into()))
        .padding(Edges::all(Dimension::Token("space.md".into())))
        .gap(Dimension::Token("space.sm".into()))
}

#[test]
fn shadcn_catalog_covers_all_67_docs_entries() {
    let all_roles: HashSet<Role> = Role::ALL.into_iter().collect();
    assert_eq!(
        Role::ALL.len(),
        94,
        "Role::ALL count changed; update shadcn mappings"
    );

    assert_eq!(
        ENTRIES.len(),
        67,
        "shadcn/ui parity catalog must list 67 entries"
    );
    let mut seen = HashSet::new();
    for entry in ENTRIES {
        assert!(!entry.name.is_empty(), "empty shadcn entry name");
        assert!(
            seen.insert(entry.name),
            "duplicate shadcn entry `{}`",
            entry.name
        );
        assert!(
            !entry.roles.is_empty(),
            "shadcn entry `{}` has no Trel role mapping",
            entry.name
        );
        for role in entry.roles {
            assert!(
                all_roles.contains(role),
                "shadcn entry `{}` maps to `{role:?}` which is not in Role::ALL",
                entry.name
            );
        }
    }
    assert_eq!(seen.len(), 67);

    let expected = [
        // WP2
        "button",
        "button-group",
        "input",
        "textarea",
        "input-group",
        "input-otp",
        "label",
        "field",
        "checkbox",
        "radio-group",
        "switch",
        "slider",
        "select",
        "native-select",
        "combobox",
        "calendar",
        "date-picker",
        "command",
        "toggle",
        "toggle-group",
        // WP3
        "badge",
        "avatar",
        "alert",
        "card",
        "separator",
        "skeleton",
        "spinner",
        "progress",
        "empty",
        "kbd",
        "item",
        "table",
        "data-table",
        "chart",
        "carousel",
        "code-block",
        "typography",
        "direction",
        "aspect-ratio",
        // WP4
        "accordion",
        "collapsible",
        "tabs",
        "breadcrumb",
        "navigation-menu",
        "menubar",
        "pagination",
        "sidebar",
        "resizable",
        "scroll-area",
        // WP5
        "dialog",
        "alert-dialog",
        "sheet",
        "drawer",
        "popover",
        "hover-card",
        "dropdown-menu",
        "context-menu",
        "tooltip",
        "toast",
        "sonner",
        // WP6
        "attachment",
        "bubble",
        "marker",
        "message",
        "message-scroller",
        "questionnaire",
        "trace",
    ];
    let catalog_names: Vec<&str> = ENTRIES.iter().map(|entry| entry.name).collect();
    assert_eq!(catalog_names, expected);

    // The checked-in registry snapshot is the versioned shadcn parity fixture:
    // keep it in sync with the executable catalog so missing/extra entries fail.
    let fixture = include_str!("fixtures/shadcn_components.txt");
    let fixture_names: Vec<&str> = fixture
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(
        fixture_names, expected,
        "tests/fixtures/shadcn_components.txt drifted from the 67-entry shadcn catalog"
    );

    // The public trel-theme mapping must agree with the executable parity catalog.
    let theme_names: Vec<&str> = SHADCN_COMPONENTS.iter().map(|(name, _)| *name).collect();
    let theme_roles: Vec<Role> = SHADCN_COMPONENTS.iter().map(|(_, role)| *role).collect();
    assert_eq!(theme_names, catalog_names);
    assert_eq!(
        theme_roles,
        ENTRIES.iter().map(|e| e.roles[0]).collect::<Vec<_>>()
    );
}

#[test]
fn shadcn_gallery_marks_every_entry_with_its_primary_role() {
    let gallery_names: Vec<&str> = SHADCN_PARITY_ENTRIES.to_vec();
    let catalog_names: Vec<&str> = ENTRIES.iter().map(|entry| entry.name).collect();
    assert_eq!(
        gallery_names, catalog_names,
        "gallery parity section and parity catalog must list the same 67 entries"
    );

    let tree = gallery_tree();
    let nodes: Vec<&Node> = tree
        .root
        .flatten()
        .into_iter()
        .map(|(node, _)| node)
        .collect();
    for entry in ENTRIES {
        let id = format!("gallery/shadcn/{}", entry.name);
        let node = nodes
            .iter()
            .find(|node| node.id == id)
            .unwrap_or_else(|| panic!("gallery is missing shadcn entry `{}` ({id})", entry.name));
        assert_eq!(
            node.role, entry.roles[0],
            "gallery shadcn entry `{}` should use its primary mapped role",
            entry.name
        );
    }
}

#[test]
fn shadcn_representative_styles_resolve_through_resolver_without_diagnostics() {
    for theme in [Theme::shadcn_zinc(), Theme::light(), Theme::dark()] {
        for entry in ENTRIES {
            for &role in entry.roles {
                let node = entry_node(entry, role);
                let diagnostics = validate_node_style(&node, &theme);
                assert!(
                    diagnostics.is_empty(),
                    "unexpected style diagnostics for `{}`/{role:?}: {diagnostics:?}",
                    entry.name
                );

                for (_scheme, resolver) in [
                    (
                        ThemeScheme::Light,
                        StyleResolver::new(&theme, ThemeScheme::Light),
                    ),
                    (
                        ThemeScheme::Dark,
                        StyleResolver::new(&theme, ThemeScheme::Dark),
                    ),
                ] {
                    let _default_compiled = resolver.resolve_node(&node);

                    let styled = node.clone().style(representative_style());
                    let diagnostics = validate_node_style(&styled, &theme);
                    assert!(
                        diagnostics.is_empty(),
                        "unexpected explicit-style diagnostics for `{}`/{role:?}: {diagnostics:?}",
                        entry.name
                    );
                    let compiled = resolver.resolve_node(&styled);
                    assert!(
                        compiled.background.is_some(),
                        "explicit background did not resolve for `{}`/{role:?}",
                        entry.name
                    );
                    assert!(
                        compiled.foreground.is_some(),
                        "explicit foreground did not resolve for `{}`/{role:?}",
                        entry.name
                    );
                    assert!(
                        compiled.border.is_some(),
                        "explicit border did not resolve for `{}`/{role:?}",
                        entry.name
                    );
                    assert_eq!(
                        compiled.radius,
                        Some(trel_theme::CompiledRadius::uniform(8.0)),
                        "radius token did not resolve for `{}`/{role:?}",
                        entry.name
                    );
                    assert!(
                        compiled.padding.is_some(),
                        "spacing token did not resolve for `{}`/{role:?}",
                        entry.name
                    );
                    assert!(
                        compiled.gap.is_some(),
                        "gap token did not resolve for `{}`/{role:?}",
                        entry.name
                    );
                }
            }
        }
    }
}

#[test]
fn shadcn_variant_and_size_defaults_use_theme_tokens() {
    let theme = Theme::shadcn_zinc();
    for (scheme, dark) in [(ThemeScheme::Light, false), (ThemeScheme::Dark, true)] {
        let resolver = StyleResolver::new(&theme, scheme);

        let token_color = |name: &str| {
            ResolvedColorMatcher::new(
                theme
                    .resolve_token(name, dark)
                    .unwrap_or_else(|| panic!("missing theme token `{name}`")),
            )
        };

        // Button variants: default, secondary, destructive, outline, ghost, link.
        let button_default = Node::new("b", Role::Button, "Button").variant("default");
        let compiled = resolver.resolve_node(&button_default);
        assert!(
            token_color("accent.default").matches(compiled.background),
            "button default background must use accent.default ({scheme:?})"
        );
        assert!(validate_node_style(&button_default, &theme).is_empty());

        let destructive = Node::new("b", Role::Button, "Delete").variant("destructive");
        let compiled = resolver.resolve_node(&destructive);
        assert!(
            token_color("status.danger.solid").matches(compiled.background),
            "button destructive background must use status.danger.solid ({scheme:?})"
        );
        assert!(validate_node_style(&destructive, &theme).is_empty());

        let secondary = Node::new("b", Role::Button, "Secondary").variant("secondary");
        assert!(token_color("surface.subtle").matches(resolver.resolve_node(&secondary).background));

        let outline = Node::new("b", Role::Button, "Outline").variant("outline");
        assert!(token_color("surface.canvas").matches(resolver.resolve_node(&outline).background));

        let ghost = Node::new("b", Role::Button, "Ghost").variant("ghost");
        let compiled = resolver.resolve_node(&ghost);
        assert!(compiled.state(trel_core::StyleState::Hover).is_some());

        let link = Node::new("b", Role::Button, "Link").variant("link");
        let compiled = resolver.resolve_node(&link);
        assert_eq!(
            compiled.text.as_ref().and_then(|text| text.underline),
            Some(true)
        );

        // Button sizes: sm/default/lg/icon heights.
        for (size, height) in [
            ("sm", 32.0),
            ("default", 36.0),
            ("lg", 40.0),
            ("icon", 36.0),
        ] {
            let node = Node::new("b", Role::Button, "Button").size(size);
            assert!(validate_node_style(&node, &theme).is_empty());
            let compiled = resolver.resolve_node(&node);
            assert_eq!(
                compiled.height,
                Some(trel_theme::ResolvedDimension::Px(height)),
                "button size `{size}` height mismatch ({scheme:?})"
            );
        }

        // Card variants and sizes.
        let card_outlined = Node::new("c", Role::Card, "Card").variant("outlined");
        assert_eq!(
            resolver.resolve_node(&card_outlined).shadow,
            Some(trel_theme::ResolvedShadow { css: "none".into() })
        );
        let card_elevated = Node::new("c", Role::Card, "Card").variant("elevated");
        assert!(resolver.resolve_node(&card_elevated).shadow.is_some());
        let card_small = Node::new("c", Role::Card, "Card").size("sm");
        let compiled = resolver.resolve_node(&card_small);
        assert_eq!(
            compiled.padding.map(|edges| edges.top),
            Some(Some(trel_theme::ResolvedDimension::Px(16.0)))
        );

        // Badge variants and sizes.
        let badge_secondary = Node::new("g", Role::Badge, "Badge").variant("secondary");
        assert!(token_color("surface.subtle")
            .matches(resolver.resolve_node(&badge_secondary).background));
        let badge_destructive = Node::new("g", Role::Badge, "Badge").variant("destructive");
        assert!(token_color("status.danger.solid")
            .matches(resolver.resolve_node(&badge_destructive).background));
        let badge_outline = Node::new("g", Role::Badge, "Badge").variant("outline");
        assert!(resolver.resolve_node(&badge_outline).border.is_some());
        let badge_large = Node::new("g", Role::Badge, "Badge").size("lg");
        assert_eq!(
            resolver.resolve_node(&badge_large).radius,
            Some(trel_theme::CompiledRadius::uniform(8.0))
        );

        // Inputs: default style and sizes.
        let input = Node::new("i", Role::TextInput, "Email");
        let compiled = resolver.resolve_node(&input);
        assert!(token_color("surface.canvas").matches(compiled.background));
        assert_eq!(
            compiled.height,
            Some(trel_theme::ResolvedDimension::Px(36.0))
        );
        for (size, height) in [("sm", 32.0), ("lg", 40.0)] {
            let node = Node::new("i", Role::TextInput, "Email").size(size);
            assert!(validate_node_style(&node, &theme).is_empty());
            assert_eq!(
                resolver.resolve_node(&node).height,
                Some(trel_theme::ResolvedDimension::Px(height))
            );
        }
    }
}

/// Small helper comparing a resolved background color with a theme token color.
struct ResolvedColorMatcher(Option<trel_theme::ResolvedColor>);

impl ResolvedColorMatcher {
    fn new(raw: &str) -> Self {
        Self(trel_theme::ResolvedColor::parse(raw))
    }

    fn matches(&self, background: Option<trel_theme::CompiledBackground>) -> bool {
        matches!(
            (background, self.0),
            (
                Some(trel_theme::CompiledBackground::Color(actual)),
                Some(expected),
            ) if (actual.r, actual.g, actual.b) == (expected.r, expected.g, expected.b)
                && (actual.a - expected.a).abs() < 1e-4
        )
    }
}
