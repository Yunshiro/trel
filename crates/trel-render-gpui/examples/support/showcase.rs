//! Shared building blocks for the native GPUI showcase examples.
//!
//! The module is included by each standalone example via
//! `#[path = "support/showcase.rs"] mod showcase_support;` (examples compile as
//! independent crates, so they cannot share a module through the crate root).
//!
//! Every tree is deterministic, uses `trel_theme` semantic tokens via
//! `NodeStyle`, and renders as a full-window `Scaffold` rooted at `Role::Window`.
//! All examples default to the shadcn/ui Zinc light scheme and honor
//! `TREL_COLOR_SCHEME=dark`.

#![allow(dead_code)]

use trel_core::recipes::chat;
use trel_core::{
    Action, Align, Border, BorderSides, ColorRef, Dimension, Edges, FontSize, Justify, LineHeight,
    Node, NodeStyle, Radius, Role, SemanticTree, StyleState, TextStyle,
};
use trel_render_gpui::{run, ColorScheme, RenderOptions};
use trel_theme::Theme;

// ---------------------------------------------------------------------------
// Style primitives
// ---------------------------------------------------------------------------

fn token(name: &str) -> ColorRef {
    ColorRef::token(name)
}

fn dim(name: &str) -> Dimension {
    Dimension::Token(name.to_string())
}

fn clear_color() -> ColorRef {
    token("surface.canvas").with_alpha(0.0)
}

fn clear_border() -> Border {
    Border::all(0.0, clear_color())
}

fn edge_border(color: &str, top: bool, right: bool, bottom: bool, left: bool) -> Border {
    Border {
        width: Some(1.0),
        color: Some(token(color)),
        style: None,
        sides: Some(BorderSides {
            top,
            right,
            bottom,
            left,
        }),
    }
}

fn text_style(size: &str, weight: u16, line_height: f32) -> TextStyle {
    TextStyle {
        font_size: Some(FontSize::Scale(size.to_string())),
        font_weight: Some(weight),
        line_height: Some(LineHeight::Multiple(line_height)),
        ..TextStyle::default()
    }
}

/// Resets a container's inherited box styling before applying specific values.
fn plain_box() -> NodeStyle {
    NodeStyle::new()
        .background(clear_color())
        .border(clear_border())
        .padding(Edges::all(Dimension::Px(0.0)))
        .gap(Dimension::Px(0.0))
}

// ---------------------------------------------------------------------------
// Reusable leaf helpers
// ---------------------------------------------------------------------------

fn label(id: &str, text: &str, size: &str, weight: u16, color: &str) -> Node {
    Node::new(id, Role::Text, text).style(
        NodeStyle::new()
            .foreground(token(color))
            .text(text_style(size, weight, 1.45)),
    )
}

fn heading(id: &str, text: &str, size: &str) -> Node {
    Node::new(id, Role::Heading, text).style(
        NodeStyle::new()
            .foreground(token("text.primary"))
            .text(text_style(size, 600, 1.2)),
    )
}

fn button(id: &str, text: &str, variant: &str) -> Node {
    Node::new(id, Role::Button, text)
        .variant(variant)
        .action(Action::Click)
}

fn small_button(id: &str, text: &str, variant: &str) -> Node {
    Node::new(id, Role::Button, text)
        .variant(variant)
        .description("small")
        .action(Action::Click)
}

fn icon_button(id: &str, text: &str, icon: &str, ghost: bool, tooltip: &str) -> Node {
    let mut node = Node::new(id, Role::IconButton, text)
        .value(icon)
        .action(Action::Click)
        .child(Node::new(format!("{id}/tooltip"), Role::Tooltip, tooltip));
    if ghost {
        node = node.variant("ghost").description("ghost");
    }
    node
}

fn badge(id: &str, text: &str, bg: &str, fg: &str, border: &str) -> Node {
    Node::new(id, Role::Badge, text).style(
        NodeStyle::new()
            .background(token(bg))
            .foreground(token(fg))
            .border(Border::all(1.0, token(border)))
            .text(text_style("xs", 600, 1.2)),
    )
}

fn priority_badge(id: &str, priority: &str) -> Node {
    let (bg, fg, border) = match priority {
        "High" => (
            "status.danger.bg",
            "status.danger.fg",
            "status.danger.border",
        ),
        "Normal" => ("accent.soft", "text.accent", "border.default"),
        _ => ("surface.subtle", "text.secondary", "border.hairline"),
    };
    badge(id, priority, bg, fg, border)
}

fn tag(id: &str, text: &str, description: &str, selected: bool) -> Node {
    Node::new(id, Role::Tag, text)
        .description(description)
        .selected(selected)
}

fn card(id: &str, title: &str, children: Vec<Node>) -> Node {
    Node::new(id, Role::Card, title)
        .description("wide")
        .style(NodeStyle::new().padding(Edges::all(dim("space.md"))))
        .children(children)
}

fn grid(id: &str, label_text: &str, cols: u8, gap: u8, children: Vec<Node>) -> Node {
    Node::new(id, Role::Grid, label_text)
        .description(format!("cols={cols} gap={gap}"))
        .children(children)
}

fn tabs(id: &str, labels: &[(&str, &str, bool)]) -> Node {
    Node::new(id, Role::TabList, "Sections").children(
        labels
            .iter()
            .map(|(slug, text, selected)| {
                Node::new(format!("{id}/{slug}"), Role::Tab, *text)
                    .selected(*selected)
                    .action(Action::Select)
            })
            .collect::<Vec<_>>(),
    )
}

// ---------------------------------------------------------------------------
// App shell
// ---------------------------------------------------------------------------

fn app_bar(title: &str) -> Node {
    Node::new("app/appbar", Role::AppBar, title).children(vec![
        Node::new("app/appbar/status", Role::Status, "All changes saved").description("live"),
        icon_button("app/appbar/search", "Search", "search", true, "Search"),
        icon_button("app/appbar/inbox", "Inbox", "inbox", true, "Inbox"),
        Node::new("app/appbar/avatar", Role::Avatar, "Ada Lovelace").description("sm online"),
    ])
}

fn main_stack(id: &str, children: Vec<Node>) -> Node {
    Node::new(id, Role::Stack, "Main content")
        .style(
            plain_box()
                .background(token("surface.canvas"))
                .foreground(token("text.primary"))
                .padding(Edges::xy(dim("space.xl"), dim("space.lg")))
                .gap(dim("space.md"))
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0))
                .flex_1(true)
                .min_width(Dimension::Px(0.0))
                .min_height(Dimension::Px(0.0))
                .align(Align::Stretch)
                .justify(Justify::Start),
        )
        .children(children)
}

fn body_row(sidebar: Node, main: Node) -> Node {
    Node::new("app/body", Role::Row, "Workspace")
        .style(
            plain_box()
                .background(token("surface.canvas"))
                .with_width(Dimension::Percent(100.0))
                .flex_1(true)
                .min_width(Dimension::Px(0.0))
                .min_height(Dimension::Px(0.0))
                .align(Align::Stretch)
                .justify(Justify::Start),
        )
        .child(sidebar)
        .child(main)
}

fn scaffold(window_title: &str, body_children: Vec<Node>) -> SemanticTree {
    let mut children = vec![app_bar("Northstar")];
    children.extend(body_children);
    let scaffold = Node::new("app", Role::Scaffold, window_title)
        .style(
            plain_box()
                .background(token("surface.canvas"))
                .foreground(token("text.primary"))
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0))
                .flex_1(true)
                .min_width(Dimension::Px(0.0))
                .min_height(Dimension::Px(0.0))
                .align(Align::Stretch)
                .justify(Justify::Start),
        )
        .children(children);
    SemanticTree::new(Node::new("app/window", Role::Window, window_title).child(scaffold))
}

fn page_header(id: &str, title: &str, subtitle: &str, actions: Vec<Node>) -> Node {
    let copy = Node::new(format!("{id}/copy"), Role::Stack, "Page heading")
        .style(
            plain_box()
                .gap(dim("space.xs"))
                .flex_1(true)
                .min_width(Dimension::Px(0.0))
                .align(Align::Start)
                .justify(Justify::Start),
        )
        .child(heading(&format!("{id}/title"), title, "2xl"))
        .child(label(
            &format!("{id}/subtitle"),
            subtitle,
            "sm",
            400,
            "text.secondary",
        ));
    let mut children = vec![copy];
    if !actions.is_empty() {
        // `Row` always expands to the parent width, so an action cluster nested
        // inside the header row uses `Wrap` to keep its intrinsic width.
        children.push(
            Node::new(format!("{id}/actions"), Role::Wrap, "Page actions")
                .style(
                    plain_box()
                        .gap(dim("space.sm"))
                        .align(Align::Center)
                        .justify(Justify::End),
                )
                .children(actions),
        );
    }
    Node::new(id, Role::Row, "Page header")
        .style(
            plain_box()
                .gap(dim("space.md"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center)
                .justify(Justify::SpaceBetween),
        )
        .children(children)
}

fn scroll_content(id: &str, children: Vec<Node>) -> Node {
    Node::new(id, Role::Scroll, "Page content")
        .style(
            plain_box()
                .with_width(Dimension::Percent(100.0))
                .flex_1(true)
                .min_height(Dimension::Px(0.0))
                .align(Align::Stretch)
                .justify(Justify::Start),
        )
        .child(
            Node::new(format!("{id}/inner"), Role::Stack, "Sections")
                .style(
                    plain_box()
                        .gap(dim("space.md"))
                        .with_width(Dimension::Percent(100.0))
                        .align(Align::Stretch)
                        .justify(Justify::Start),
                )
                .children(children),
        )
}

fn brand() -> Node {
    let logo = Node::new("app/sidebar/logo", Role::Stack, "Logo")
        .style(
            plain_box()
                .background(token("accent.default"))
                .foreground(token("accent.ink"))
                .radius(Radius::Token("radius.md".into()))
                .with_width(Dimension::Px(32.0))
                .with_height(Dimension::Px(32.0))
                .align(Align::Center)
                .justify(Justify::Center),
        )
        .child(
            Node::new("app/sidebar/logo-letter", Role::Text, "N").style(
                NodeStyle::new()
                    .foreground(token("accent.ink"))
                    .text(text_style("sm", 700, 1.0)),
            ),
        );
    let copy = Node::new("app/sidebar/brand-copy", Role::Stack, "Workspace name")
        .style(
            plain_box()
                .gap(Dimension::Px(0.0))
                .flex_1(true)
                .min_width(Dimension::Px(0.0))
                .align(Align::Start)
                .justify(Justify::Start),
        )
        .child(label(
            "app/sidebar/brand-name",
            "Northstar",
            "base",
            600,
            "text.primary",
        ))
        .child(label(
            "app/sidebar/brand-meta",
            "Pro workspace",
            "xs",
            400,
            "text.muted",
        ));
    Node::new("app/sidebar/brand", Role::Row, "Brand")
        .style(
            plain_box()
                .gap(dim("space.sm"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center)
                .justify(Justify::Start),
        )
        .child(logo)
        .child(copy)
}

fn sidebar_nav_item(id: &str, text: &str, selected: bool) -> Node {
    let base = plain_box()
        .foreground(token(if selected {
            "text.primary"
        } else {
            "text.secondary"
        }))
        .radius(Radius::Token("radius.md".into()))
        .padding(Edges::xy(dim("space.sm"), Dimension::Px(7.0)))
        .gap(dim("space.sm"))
        .with_width(Dimension::Percent(100.0))
        .align(Align::Center)
        .justify(Justify::Start)
        .text(text_style("sm", if selected { 600 } else { 500 }, 1.3))
        .state(
            StyleState::Hover,
            NodeStyle::new()
                .background(token("surface.hover"))
                .foreground(token("text.primary")),
        );
    let style = if selected {
        base.background(token("accent.soft"))
    } else {
        base.background(clear_color())
    };
    Node::new(id, Role::Button, text)
        .variant("ghost")
        .selected(selected)
        .action(Action::Click)
        .style(style)
}

fn sidebar(active: &str) -> Node {
    let items = [
        ("overview", "Overview"),
        ("analytics", "Analytics"),
        ("projects", "Projects"),
        ("tasks", "Tasks"),
        ("calendar", "Calendar"),
        ("settings", "Settings"),
    ];
    let mut nav_children = vec![label(
        "app/sidebar/nav-label",
        "Workspace",
        "xs",
        600,
        "text.muted",
    )];
    for (key, text) in items {
        nav_children.push(sidebar_nav_item(
            &format!("app/sidebar/nav/{key}"),
            text,
            key == active,
        ));
    }
    let nav = Node::new("app/sidebar/nav", Role::Stack, "Navigation")
        .style(
            plain_box()
                .gap(dim("space.xs"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Stretch)
                .justify(Justify::Start),
        )
        .children(nav_children);

    let plan = card(
        "app/sidebar/plan",
        "Plan usage",
        vec![
            label(
                "app/sidebar/plan-copy",
                "4 of 10 seats used on the Pro plan.",
                "xs",
                400,
                "text.secondary",
            ),
            Node::new("app/sidebar/plan-progress", Role::Progress, "Seats").value("40"),
        ],
    );
    let user = Node::new("app/sidebar/user", Role::Row, "Account")
        .style(
            plain_box()
                .gap(dim("space.sm"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center)
                .justify(Justify::Start),
        )
        .child(
            Node::new("app/sidebar/avatar", Role::Avatar, "Ada Lovelace").description("md online"),
        )
        .child(
            Node::new("app/sidebar/user-copy", Role::Stack, "Account copy")
                .style(
                    plain_box()
                        .gap(Dimension::Px(0.0))
                        .flex_1(true)
                        .min_width(Dimension::Px(0.0))
                        .align(Align::Start)
                        .justify(Justify::Start),
                )
                .child(label(
                    "app/sidebar/user-name",
                    "Ada Lovelace",
                    "sm",
                    500,
                    "text.primary",
                ))
                .child(label(
                    "app/sidebar/user-email",
                    "ada@northstar.dev",
                    "xs",
                    400,
                    "text.muted",
                )),
        );
    let spacer = Node::new("app/sidebar/spacer", Role::Spacer, "")
        .style(NodeStyle::new().flex_1(true).min_height(Dimension::Px(0.0)));

    Node::new("app/sidebar", Role::Stack, "Sidebar")
        .style(
            plain_box()
                .background(token("sidebar.bg"))
                .foreground(token("sidebar.fg"))
                .border(edge_border("sidebar.border", false, true, false, false))
                .padding(Edges::all(dim("space.lg")))
                .gap(dim("space.md"))
                .with_width(Dimension::Px(248.0))
                .with_height(Dimension::Percent(100.0))
                .shrink(0.0)
                .align(Align::Stretch)
                .justify(Justify::Start),
        )
        .child(brand())
        .child(nav)
        .child(spacer)
        .child(plan)
        .child(user)
}

fn rail_item(id: &str, text: &str, selected: bool) -> Node {
    let style = plain_box()
        .background(clear_color())
        .foreground(token(if selected {
            "text.primary"
        } else {
            "text.secondary"
        }))
        .radius(Radius::Token("radius.md".into()))
        .padding(Edges::xy(Dimension::Px(6.0), Dimension::Px(4.0)))
        .align(Align::Center)
        .justify(Justify::Center)
        .text(text_style("xs", if selected { 600 } else { 500 }, 1.25))
        .state(
            StyleState::Hover,
            NodeStyle::new()
                .background(token("surface.hover"))
                .foreground(token("text.primary")),
        );
    Node::new(id, Role::Button, text)
        .variant("ghost")
        .selected(selected)
        .action(Action::Click)
        .style(style)
}

fn navigation_rail(active: &str) -> Node {
    let items = [
        ("overview", "Overview"),
        ("explore", "Explore"),
        ("tasks", "Tasks"),
        ("inbox", "Inbox"),
        ("settings", "Settings"),
        ("profile", "Profile"),
    ];
    let rail = Node::new("app/rail/nav", Role::NavigationRail, "Primary navigation").children(
        items
            .iter()
            .map(|(key, text)| rail_item(&format!("app/rail/{key}"), text, *key == active))
            .collect::<Vec<_>>(),
    );
    // The NavigationRail role sizes to its items; wrap it in a full-height
    // column so the rail surface and right border span the whole shell.
    Node::new("app/rail", Role::Stack, "Navigation rail")
        .style(
            plain_box()
                .background(token("surface.canvas"))
                .border(edge_border("border.hairline", false, true, false, false))
                .with_width(Dimension::Px(72.0))
                .with_height(Dimension::Percent(100.0))
                .shrink(0.0)
                .align(Align::Stretch)
                .justify(Justify::Start),
        )
        .child(rail)
}

fn wide_shell(window_title: &str, active: &str, main_children: Vec<Node>) -> SemanticTree {
    let body = body_row(sidebar(active), main_stack("app/main", main_children));
    scaffold(window_title, vec![body])
}

fn rail_shell(window_title: &str, active: &str, main_children: Vec<Node>) -> SemanticTree {
    let body = body_row(
        navigation_rail(active),
        main_stack("app/main", main_children),
    );
    scaffold(window_title, vec![body])
}

// ---------------------------------------------------------------------------
// Dashboard
// ---------------------------------------------------------------------------

fn statistic(id: &str, title: &str, value: &str, delta: &str) -> Node {
    Node::new(id, Role::Statistic, title)
        .value(value)
        .description(delta)
        .style(NodeStyle::new().with_width(Dimension::Percent(100.0)))
}

pub fn dashboard_tree() -> SemanticTree {
    let header = page_header(
        "dashboard/header",
        "Overview",
        "Welcome back, Ada. Here is what changed across Northstar this month.",
        vec![
            button("dashboard/export", "Export", "outline"),
            button("dashboard/new-report", "New report", "default"),
        ],
    );
    let tabs = tabs(
        "dashboard/tabs",
        &[
            ("overview", "Overview", true),
            ("activity", "Activity", false),
            ("reports", "Reports", false),
            ("customers", "Customers", false),
        ],
    );

    let stats = grid(
        "dashboard/stats",
        "Key metrics",
        4,
        16,
        vec![
            statistic(
                "dashboard/stat-revenue",
                "Revenue",
                "$48,290",
                "+12.5% vs last month",
            ),
            statistic(
                "dashboard/stat-users",
                "Active users",
                "2,481",
                "+8.2% this week",
            ),
            statistic(
                "dashboard/stat-conversion",
                "Conversion",
                "3.42%",
                "+0.4pt from campaign",
            ),
            statistic(
                "dashboard/stat-churn",
                "Churn",
                "1.8%",
                "-0.2pt improvement",
            ),
        ],
    );

    let revenue_card = card(
        "dashboard/revenue-card",
        "Revenue overview",
        vec![
            label(
                "dashboard/revenue-copy",
                "Monthly recurring revenue across the last eight months.",
                "sm",
                400,
                "text.secondary",
            ),
            Node::new("dashboard/revenue-chart", Role::Chart, "Revenue by month")
                .value("4,8,6,12,9,14,11,16"),
            Node::new("dashboard/revenue-legend", Role::Row, "Legend")
                .style(
                    plain_box()
                        .gap(dim("space.xs"))
                        .align(Align::Center)
                        .justify(Justify::Start),
                )
                .children(vec![
                    tag("dashboard/revenue-tag-1", "MRR", "live", false),
                    tag("dashboard/revenue-tag-2", "Expansion", "slate", false),
                    tag("dashboard/revenue-tag-3", "Renewals", "low", false),
                ]),
        ],
    );
    let sessions_card = card(
        "dashboard/sessions-card",
        "Sessions trend",
        vec![
            label(
                "dashboard/sessions-copy",
                "Daily active sessions across web and mobile over two weeks.",
                "sm",
                400,
                "text.secondary",
            ),
            Node::new("dashboard/sessions-chart", Role::Chart, "Active sessions")
                .value("12,14,13,18,17,21,19,24,22,27,25,30")
                .description("line"),
            Node::new("dashboard/sessions-legend", Role::Row, "Legend")
                .style(
                    plain_box()
                        .gap(dim("space.xs"))
                        .align(Align::Center)
                        .justify(Justify::Start),
                )
                .children(vec![
                    tag("dashboard/sessions-tag-1", "Web", "live", true),
                    tag("dashboard/sessions-tag-2", "Mobile", "slate", false),
                ]),
        ],
    );
    let charts = grid(
        "dashboard/charts",
        "Insights",
        2,
        16,
        vec![revenue_card, sessions_card],
    );

    let activity_card = card(
        "dashboard/activity-card",
        "Weekly activity",
        vec![
            label(
                "dashboard/activity-copy",
                "Team contributions by day, Monday to Sunday.",
                "sm",
                400,
                "text.secondary",
            ),
            Node::new("dashboard/heatmap", Role::Heatmap, "Contribution heatmap")
                .value("0,1,2,3,4,2,1,3,0,4,2,1,4,3,2,0,1,4,3,2,1,0,4,2,3,1,2,4,0,3,1,2,4,3,2,0")
                .description("cols=9"),
            Node::new("dashboard/goal", Role::Progress, "Quarterly goal").value("72"),
        ],
    );
    let timeline_card = card(
        "dashboard/timeline-card",
        "Recent activity",
        vec![
            Node::new("dashboard/timeline", Role::Timeline, "Activity").children(vec![
                label(
                    "dashboard/timeline/1",
                    "Ada deployed the billing service",
                    "sm",
                    400,
                    "text.primary",
                ),
                label(
                    "dashboard/timeline/2",
                    "Grace closed 4 support tickets",
                    "sm",
                    400,
                    "text.primary",
                ),
                label(
                    "dashboard/timeline/3",
                    "Alan merged the design-system update",
                    "sm",
                    400,
                    "text.primary",
                ),
                label(
                    "dashboard/timeline/4",
                    "Katherine published the weekly report",
                    "sm",
                    400,
                    "text.primary",
                ),
            ]),
        ],
    );
    let task_item = |id: &str, title: &str, detail: &str| {
        Node::new(id, Role::ListItem, title)
            .description(detail)
            .style(
                NodeStyle::new()
                    .padding(Edges::xy(dim("space.md"), dim("space.xs")))
                    .gap(Dimension::Px(0.0)),
            )
    };
    let tasks_card = card(
        "dashboard/tasks-card",
        "Open tasks",
        vec![
            Node::new("dashboard/tasks-list", Role::List, "Tasks").children(vec![
                task_item(
                    "dashboard/task-1",
                    "Design review notes",
                    "High priority · due today",
                ),
                task_item(
                    "dashboard/task-2",
                    "Ship component gallery",
                    "Normal · due Friday",
                ),
                task_item(
                    "dashboard/task-3",
                    "Write announcement",
                    "Low · next sprint",
                ),
            ]),
            Node::new("dashboard/tasks-actions", Role::Row, "Task actions")
                .style(
                    plain_box()
                        .gap(dim("space.sm"))
                        .align(Align::Center)
                        .justify(Justify::Start),
                )
                .children(vec![
                    button("dashboard/tasks-new", "New task", "default"),
                    button("dashboard/tasks-view", "View all", "outline"),
                ]),
        ],
    );
    let lower = grid(
        "dashboard/lower",
        "Activity and tasks",
        3,
        16,
        vec![activity_card, timeline_card, tasks_card],
    );

    rail_shell(
        "Northstar — Overview",
        "overview",
        vec![
            header,
            tabs,
            scroll_content("dashboard/scroll", vec![stats, charts, lower]),
        ],
    )
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

fn form_field(id: &str, label_text: &str, hint: &str, control: Node) -> Node {
    let mut node = Node::new(id, Role::FormField, label_text).child(control);
    if !hint.is_empty() {
        node = node.description(hint);
    }
    node
}

pub fn settings_tree() -> SemanticTree {
    let header = page_header(
        "settings/header",
        "Settings",
        "Manage your profile, workspace preferences and notification channels.",
        vec![
            button("settings/cancel", "Cancel", "outline"),
            button("settings/save", "Save changes", "default"),
        ],
    );
    let tab_list = tabs(
        "settings/tabs",
        &[
            ("profile", "Profile", true),
            ("account", "Account", false),
            ("billing", "Billing", false),
            ("team", "Team", false),
        ],
    );

    let profile_form =
        Node::new("settings/profile-form", Role::Form, "Profile details").child(grid(
            "settings/profile-fields",
            "Profile fields",
            2,
            12,
            vec![
                form_field(
                    "settings/field-name",
                    "",
                    "",
                    Node::new("settings/name", Role::TextInput, "Display name")
                        .description("Shown to teammates")
                        .value("Ada Lovelace")
                        .action(Action::SetText),
                ),
                form_field(
                    "settings/field-email",
                    "",
                    "",
                    Node::new("settings/email", Role::TextInput, "Email")
                        .description("Used for notifications")
                        .value("ada@northstar.dev")
                        .required(true)
                        .action(Action::SetText),
                ),
                form_field(
                    "settings/field-role",
                    "",
                    "",
                    Node::new("settings/role", Role::Combobox, "Role")
                        .value("Owner")
                        .action(Action::SetValue),
                ),
                form_field(
                    "settings/field-bio",
                    "",
                    "",
                    Node::new("settings/bio", Role::Textarea, "Bio")
                        .description("A short introduction")
                        .value("Building tools that make interfaces easier to ship.")
                        .action(Action::SetText),
                ),
            ],
        ));
    let profile = card(
        "settings/profile",
        "Profile",
        vec![
            label(
                "settings/profile-copy",
                "Manage how your name and contact details appear across the workspace.",
                "sm",
                400,
                "text.secondary",
            ),
            profile_form,
            Node::new("settings/profile-actions", Role::Row, "Profile actions")
                .style(
                    plain_box()
                        .gap(dim("space.sm"))
                        .align(Align::Center)
                        .justify(Justify::Start),
                )
                .children(vec![
                    button("settings/reset", "Reset", "outline"),
                    button("settings/profile-save/primary", "Update profile", "default"),
                ]),
        ],
    );

    let theme_label = label(
        "settings/theme-label",
        "Appearance",
        "sm",
        500,
        "text.primary",
    );
    let theme_radios = Node::new("settings/theme", Role::Row, "Theme")
        .style(
            plain_box()
                .gap(dim("space.lg"))
                .align(Align::Center)
                .justify(Justify::Start),
        )
        .children(vec![
            Node::new("settings/theme-light", Role::Radio, "Light")
                .checked(true)
                .action(Action::Click),
            Node::new("settings/theme-dark", Role::Radio, "Dark").action(Action::Click),
            Node::new("settings/theme-system", Role::Radio, "System").action(Action::Click),
        ]);
    let preferences = card(
        "settings/preferences",
        "Preferences",
        vec![
            Node::new("settings/public-profile", Role::Switch, "Public profile")
                .checked(true)
                .action(Action::Click),
            Node::new("settings/weekly-digest", Role::Switch, "Weekly digest")
                .action(Action::Click),
            Node::new(
                "settings/email-notify",
                Role::Checkbox,
                "Email notifications",
            )
            .description("Mentions and assignments")
            .checked(true)
            .action(Action::Click),
            Node::new("settings/push-notify", Role::Checkbox, "Push notifications")
                .description("Desktop alerts for direct messages")
                .action(Action::Click),
            Node::new("settings/theme-group", Role::Stack, "Theme")
                .style(
                    plain_box()
                        .gap(dim("space.xs"))
                        .align(Align::Start)
                        .justify(Justify::Start),
                )
                .child(theme_label)
                .child(theme_radios),
            Node::new("settings/sidebar-width", Role::Slider, "Sidebar width")
                .value("280")
                .description("min=200 max=360 step=10 suffix=px")
                .action(Action::SetValue),
        ],
    );
    let upper = grid(
        "settings/profile-grid",
        "Profile and preferences",
        2,
        16,
        vec![profile, preferences],
    );

    let notifications = card(
        "settings/notifications",
        "Notification channels",
        vec![
            grid(
                "settings/notify-row",
                "Channels",
                3,
                12,
                vec![
                    Node::new("settings/channel-email", Role::Checkbox, "Email")
                        .checked(true)
                        .action(Action::Click),
                    Node::new("settings/channel-slack", Role::Checkbox, "Slack")
                        .checked(true)
                        .action(Action::Click),
                    Node::new("settings/channel-sms", Role::Checkbox, "SMS").action(Action::Click),
                ],
            ),
            Node::new(
                "settings/notify-banner",
                Role::Banner,
                "All changes are synced",
            )
            .variant("info")
            .value("Preferences are applied to every device in this workspace."),
        ],
    );
    let danger = card(
        "settings/danger",
        "Danger zone",
        vec![
            label(
                "settings/danger-copy",
                "Deleting this workspace removes all projects, tasks and member access.",
                "sm",
                400,
                "text.secondary",
            ),
            Node::new("settings/danger-row", Role::Row, "Danger actions")
                .style(
                    plain_box()
                        .gap(dim("space.sm"))
                        .align(Align::Center)
                        .justify(Justify::Start),
                )
                .children(vec![
                    button("settings/export", "Export data", "outline"),
                    button("settings/delete", "Delete workspace", "destructive"),
                ]),
        ],
    );
    let lower = grid(
        "settings/secondary-grid",
        "Notifications and danger zone",
        2,
        16,
        vec![notifications, danger],
    );

    wide_shell(
        "Northstar — Settings",
        "settings",
        vec![
            header,
            tab_list,
            scroll_content("settings/scroll", vec![upper, lower]),
        ],
    )
}

// ---------------------------------------------------------------------------
// Tasks
// ---------------------------------------------------------------------------

fn task_row(id: &str, done: bool, title: &str, priority: &str, due: &str) -> Node {
    let row_style = plain_box()
        .gap(Dimension::Px(0.0))
        .with_width(Dimension::Percent(100.0))
        .align(Align::Center)
        .justify(Justify::Start);
    Node::new(id, Role::Row, "").style(row_style).children(vec![
        Node::new(format!("{id}/done-cell"), Role::Cell, "Done").child(
            Node::new(format!("{id}/done"), Role::Checkbox, "Done")
                .checked(done)
                .action(Action::Click),
        ),
        Node::new(format!("{id}/title"), Role::Cell, "Task").value(title),
        Node::new(format!("{id}/priority"), Role::Cell, "Priority")
            .child(priority_badge(&format!("{id}/priority-badge"), priority)),
        Node::new(format!("{id}/due"), Role::Cell, "Due").value(due),
        Node::new(format!("{id}/actions"), Role::Cell, "Actions").child(small_button(
            &format!("{id}/edit"),
            "Edit",
            "outline",
        )),
    ])
}

pub fn tasks_tree() -> SemanticTree {
    let header = page_header(
        "tasks/header",
        "Tasks",
        "Track delivery across the Northstar workspace and keep priorities visible.",
        vec![
            button("tasks/export", "Export", "outline"),
            button("tasks/new-task", "New task", "default"),
        ],
    );

    let toolbar = Node::new("tasks/toolbar", Role::Toolbar, "Tasks toolbar").children(vec![
        Node::new("tasks/filter-status", Role::Combobox, "Status").value("All statuses"),
        Node::new("tasks/filter-priority", Role::Combobox, "Priority").value("Any priority"),
        button("tasks/filter-clear", "Clear", "outline"),
        Node::new("tasks/toolbar-spacer", Role::Spacer, "").style(NodeStyle::new().flex_1(true)),
        button("tasks/filter-apply/primary", "Apply filters", "default"),
    ]);

    let header_cell = |id: &str, text: &str| Node::new(id, Role::ColumnHeader, text);
    let table = Node::new("tasks/table", Role::Table, "Tasks")
        .description("dense")
        .children(vec![
            header_cell("tasks/table/header/done", "Done"),
            Node::new("tasks/table/header/title", Role::ColumnHeader, "Task")
                .value("asc")
                .action(Action::Click),
            header_cell("tasks/table/header/priority", "Priority").action(Action::Click),
            header_cell("tasks/table/header/due", "Due").action(Action::Click),
            header_cell("tasks/table/header/actions", "Actions"),
            task_row(
                "tasks/table/row/1",
                true,
                "Design review notes",
                "High",
                "2026-12-28",
            ),
            task_row(
                "tasks/table/row/2",
                false,
                "Ship component gallery",
                "Normal",
                "2027-01-04",
            ),
            task_row(
                "tasks/table/row/3",
                false,
                "Write announcement",
                "Low",
                "2027-01-08",
            ),
            task_row(
                "tasks/table/row/4",
                false,
                "Audit dark theme contrast",
                "Normal",
                "2027-01-12",
            ),
            task_row(
                "tasks/table/row/5",
                true,
                "Refine empty states",
                "Low",
                "2027-01-15",
            ),
            task_row(
                "tasks/table/row/6",
                false,
                "Document theme tokens",
                "High",
                "2027-01-19",
            ),
        ]);

    let table_footer = Node::new("tasks/table-footer", Role::Row, "Table footer")
        .style(
            plain_box()
                .gap(dim("space.md"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center)
                .justify(Justify::SpaceBetween),
        )
        .child(Node::new(
            "tasks/table-status",
            Role::Status,
            "Showing 6 of 24 tasks",
        ))
        .child(
            Node::new("tasks/pagination", Role::Pagination, "Pages")
                .description("pages=6")
                .value("2")
                .action(Action::SetValue),
        );

    wide_shell(
        "Northstar — Tasks",
        "tasks",
        vec![
            header,
            toolbar,
            scroll_content("tasks/scroll", vec![table, table_footer]),
        ],
    )
}

// ---------------------------------------------------------------------------
// Assistant and chat recipes
// ---------------------------------------------------------------------------

const ASSISTANT_PLAN: &str = r#"### Plan

1. Extract `BillingSummary` and `InvoiceTable`
2. Replace ad-hoc spacing with theme tokens
3. Add a story for the empty state

```rust
let plan = resolve_styles(&tree, &theme);
```"#;

const ASSISTANT_UPDATE: &str = r#"```reasoning title="Tracing billing state" status=done
The billing summary reads from the same invoice query; the refactor can stay incremental.
```

```tool_call name=read_file id=call-1 status=done
{"path":"crates/trel-core/src/recipes.rs"}
```

I split the extraction into three commits so the route table stays untouched, then moved the summary and invoice table into shared components. The empty state now has coverage in the task tests."#;

const CHAT_IMPLEMENTATION: &str = r#"```reasoning title="Planning the workspace" status=done
The semantic tree already models the chat primitives; the workspace only needs a Scaffold shell, a sidebar and a bottom composer that fill the native window.
```

```tool_call name=read_file id=call-1 status=done
{"path":"crates/trel-core/src/recipes.rs"}
```

```file_patch path="crates/trel-render-gpui/examples/chat_workspace.rs" status=done
--- a/crates/trel-render-gpui/examples/chat_workspace.rs
+++ b/crates/trel-render-gpui/examples/chat_workspace.rs
@@ -1 +1 @@
-old placeholder
+full-window chat workspace
```

## Workspace shell

The window renders a **Scaffold** with an explicit full-width, full-height style and a horizontal layout row:

- **Sidebar** — recent conversations with selected state
- **Thread** — virtualized message list with markdown chat fences
- **Composer** — textarea, model picker, attach / stop / send actions

```rust
let shell = Node::new("workspace", Role::Scaffold, "Workspace")
    .style(NodeStyle::new().with_width(Dimension::Percent(100.0)));
```"#;

const CHAT_STREAMING: &str = r#"```reasoning title="Validating the composer" status=running
Checking the composer toolbar ordering and token contrast in both schemes.
```

Streaming the final polish — the composer now pins its toolbar under the textarea and keeps the send action aligned to the trailing edge."#;

fn conversation_item(id: &str, title: &str, detail: &str, selected: bool) -> Node {
    let base = plain_box()
        .foreground(token("sidebar.fg"))
        .radius(Radius::Token("radius.md".into()))
        .padding(Edges::xy(dim("space.sm"), dim("space.xs")))
        .gap(Dimension::Px(2.0))
        .with_width(Dimension::Percent(100.0))
        .align(Align::Start)
        .justify(Justify::Start)
        .text(text_style("sm", if selected { 600 } else { 400 }, 1.35))
        .state(
            StyleState::Hover,
            NodeStyle::new().background(token("sidebar.accent")),
        );
    let style = if selected {
        base.background(token("sidebar.accent"))
            .foreground(token("sidebar.accent_fg"))
    } else {
        base.background(clear_color())
    };
    Node::new(id, Role::ListItem, title)
        .description(detail)
        .selected(selected)
        .action(Action::Click)
        .style(style)
}

fn assistant_sidebar() -> Node {
    let conversations = vec![
        conversation_item(
            "assistant/conversation-1",
            "Refactor billing page",
            "Active now · 12 messages",
            true,
        ),
        conversation_item(
            "assistant/conversation-2",
            "Draft launch checklist",
            "Yesterday · 8 messages",
            false,
        ),
        conversation_item(
            "assistant/conversation-3",
            "Explain the theme pipeline",
            "Monday · 5 messages",
            false,
        ),
        conversation_item(
            "assistant/conversation-4",
            "Generate empty states",
            "Last week · 3 messages",
            false,
        ),
    ];
    chat::sidebar("assistant/sidebar", "Conversations", conversations)
}

fn assistant_messages() -> Vec<Node> {
    vec![
        chat::user_message(
            "assistant/message-user",
            "Can you outline the **billing page** refactor?\n\n- Keep the existing routes\n- Move cards to shared components\n- Add tests for the empty state",
        ),
        chat::assistant_message("assistant/message-assistant", ASSISTANT_PLAN),
        chat::user_message(
            "assistant/message-user-2",
            "Go ahead and start with the summary extraction.",
        ),
        chat::assistant_message("assistant/message-assistant-2", ASSISTANT_UPDATE),
    ]
}

pub fn assistant_tree() -> SemanticTree {
    let header = Node::new("assistant/header", Role::Row, "Thread header")
        .style(
            plain_box()
                .gap(dim("space.md"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center)
                .justify(Justify::SpaceBetween),
        )
        .children(vec![
            Node::new("assistant/header-copy", Role::Stack, "Thread heading")
                .style(
                    plain_box()
                        .gap(dim("space.xs"))
                        .flex_1(true)
                        .min_width(Dimension::Px(0.0))
                        .align(Align::Start)
                        .justify(Justify::Start),
                )
                .child(heading(
                    "assistant/thread-title",
                    "Refactor billing page",
                    "xl",
                ))
                .child(label(
                    "assistant/thread-meta",
                    "12 messages · streaming enabled · model Claude",
                    "sm",
                    400,
                    "text.secondary",
                )),
            Node::new("assistant/header-actions", Role::Wrap, "Thread actions")
                .style(
                    plain_box()
                        .gap(dim("space.sm"))
                        .align(Align::Center)
                        .justify(Justify::End),
                )
                .children(vec![
                    badge(
                        "assistant/thread-badge",
                        "Shipped",
                        "accent.soft",
                        "text.accent",
                        "border.default",
                    ),
                    icon_button(
                        "assistant/more",
                        "More actions",
                        "more",
                        true,
                        "More actions",
                    ),
                ]),
        ]);

    let attachments = card(
        "assistant/attachments",
        "Attachments",
        vec![
            Node::new("assistant/attachment-row", Role::Row, "Attachments")
                .style(
                    plain_box()
                        .gap(dim("space.xs"))
                        .with_width(Dimension::Percent(100.0))
                        .align(Align::Center)
                        .justify(Justify::Start),
                )
                .children(vec![
                    tag(
                        "assistant/attachment-1",
                        "billing-summary.png",
                        "slate",
                        false,
                    ),
                    tag("assistant/attachment-2", "invoice.csv", "slate", false),
                    tag("assistant/attachment-3", "billing, refactor", "low", false),
                    Node::new("assistant/attachment-spacer", Role::Spacer, "")
                        .style(NodeStyle::new().flex_1(true)),
                    small_button("assistant/browse", "Browse files", "outline"),
                ]),
        ],
    );

    let main = main_stack(
        "assistant/main",
        vec![
            header,
            chat::message_list("assistant/messages", assistant_messages()),
            attachments,
            chat::composer("assistant/composer", "Add a test for the empty state..."),
        ],
    );
    let body = body_row(assistant_sidebar(), main);
    scaffold("Northstar — AI Assistant", vec![body])
}

pub fn chat_tree() -> SemanticTree {
    let conversations = vec![
        conversation_item(
            "conversation-1",
            "Chat workspace shell",
            "Streaming · 2m",
            true,
        ),
        conversation_item(
            "conversation-2",
            "Composer toolbar polish",
            "Model picker · 1h",
            false,
        ),
        conversation_item(
            "conversation-3",
            "Markdown fences review",
            "Reasoning · yesterday",
            false,
        ),
        conversation_item(
            "conversation-4",
            "Theme token audit",
            "Dark mode · yesterday",
            false,
        ),
    ];
    let sidebar = chat::sidebar("sidebar", "T3 Code", conversations);

    let thread_header = Node::new("thread/header", Role::Row, "Thread header")
        .style(
            plain_box()
                .gap(dim("space.sm"))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center)
                .justify(Justify::SpaceBetween),
        )
        .child(
            Node::new("thread/title", Role::Heading, "Chat workspace shell").style(
                NodeStyle::new()
                    .foreground(token("text.primary"))
                    .text(text_style("lg", 600, 1.25)),
            ),
        )
        .child(
            Node::new(
                "thread/status",
                Role::Status,
                "Connected · streaming response",
            )
            .description("live"),
        );

    let messages = vec![
        chat::user_message(
            "message-1",
            "Turn the streaming chat demo into a reusable full-window workspace.",
        ),
        chat::assistant_message("message-2", CHAT_IMPLEMENTATION),
        chat::user_message(
            "message-3",
            "Add a composer with a model picker, attachment button and stop state.",
        ),
        chat::assistant_message("message-4", CHAT_STREAMING),
    ];

    let main = main_stack(
        "thread",
        vec![
            thread_header,
            chat::message_list("messages", messages),
            chat::composer("composer", "Outline the remaining composer tests."),
        ],
    );

    let shell_style = plain_box()
        .background(token("surface.canvas"))
        .foreground(token("text.primary"))
        .with_width(Dimension::Percent(100.0))
        .with_height(Dimension::Percent(100.0))
        .flex_1(true)
        .min_width(Dimension::Px(0.0))
        .min_height(Dimension::Px(0.0));
    let shell = Node::new("workspace", Role::Scaffold, "T3 Code chat workspace")
        .style(shell_style)
        .child(body_row(sidebar, main));
    SemanticTree::new(Node::new("app", Role::Window, "T3 Code — Trel chat workspace").child(shell))
}

// ---------------------------------------------------------------------------
// Launch helpers
// ---------------------------------------------------------------------------

fn color_scheme_from_env() -> ColorScheme {
    match std::env::var("TREL_COLOR_SCHEME").as_deref() {
        Ok("dark" | "Dark" | "DARK") => ColorScheme::Dark,
        _ => ColorScheme::Light,
    }
}

fn run_tree(title: &str, tree: SemanticTree, width: f32, height: f32) {
    // Default to the shadcn/ui Zinc light scheme (matching the HTML previews)
    // and honor `TREL_COLOR_SCHEME=dark` without editing the example.
    let options = RenderOptions::default()
        .title(title)
        .size(width, height)
        .theme(Theme::shadcn_zinc())
        .color_scheme(color_scheme_from_env());
    run(tree, options);
}

pub fn run_dashboard() {
    run_tree("Northstar — Overview", dashboard_tree(), 1440.0, 900.0);
}

pub fn run_settings() {
    run_tree("Northstar — Settings", settings_tree(), 1360.0, 900.0);
}

pub fn run_tasks() {
    run_tree("Northstar — Tasks", tasks_tree(), 1360.0, 860.0);
}

pub fn run_assistant() {
    run_tree("Northstar — AI Assistant", assistant_tree(), 1440.0, 900.0);
}

pub fn run_chat() {
    run_tree("T3 Code — Trel chat workspace", chat_tree(), 1180.0, 820.0);
}
