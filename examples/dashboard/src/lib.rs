//! Native interactive analytics dashboard built with Trel's semantic tree.
//!
//! The example lives entirely on the native wgpu renderer: no HTML/JS layer
//! and no generated app. `DashboardState` owns the small amount of view state
//! (active section, time period, project search/filter, settings) and rebuilds
//! one `SemanticTree` after every emitted action.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel::prelude::*;
use trel::theme::Theme;
use trel_render_wgpu::automation::run_demo_script as record_demo_script;
use trel_render_wgpu::{
    run_controller, ActionEvent, ColorScheme, ControlServerConfig, DemoRecordOptions, DemoScript,
    NativeRenderer, PaintError, PlatformError, RecordOutput, RenderOptions, RgbaImage, SessionHost,
    Size,
};

/// Logical window size used for the native window and offscreen snapshots.
pub const WINDOW_SIZE: Size = Size {
    width: 1440.0,
    height: 920.0,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Section {
    Overview,
    Analytics,
    Projects,
    Settings,
}

impl Section {
    const ALL: [Section; 4] = [
        Section::Overview,
        Section::Analytics,
        Section::Projects,
        Section::Settings,
    ];

    const fn key(self) -> &'static str {
        match self {
            Section::Overview => "overview",
            Section::Analytics => "analytics",
            Section::Projects => "projects",
            Section::Settings => "settings",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Section::Overview => "Overview",
            Section::Analytics => "Analytics",
            Section::Projects => "Projects",
            Section::Settings => "Settings",
        }
    }

    const fn subtitle(self) -> &'static str {
        match self {
            Section::Overview => "Welcome back. Here is what changed across your workspace today.",
            Section::Analytics => "Track growth, retention and acquisition across every channel.",
            Section::Projects => "Search, filter and monitor the projects your team is shipping.",
            Section::Settings => "Manage workspace preferences and reporting defaults.",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.key() == raw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Period {
    Week,
    Month,
    Quarter,
}

impl Period {
    const ALL: [Period; 3] = [Period::Week, Period::Month, Period::Quarter];

    const fn key(self) -> &'static str {
        match self {
            Period::Week => "week",
            Period::Month => "month",
            Period::Quarter => "quarter",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Period::Week => "7 days",
            Period::Month => "30 days",
            Period::Quarter => "90 days",
        }
    }

    const fn note(self) -> &'static str {
        match self {
            Period::Week => "vs last week",
            Period::Month => "vs last month",
            Period::Quarter => "vs last quarter",
        }
    }

    /// KPI values: revenue, active accounts, conversion, avg order.
    const fn kpis(self) -> [(&'static str, &'static str, &'static str); 4] {
        match self {
            Period::Week => [
                ("Revenue", "$18,420", "+12.4%"),
                ("Active accounts", "2,480", "+8.2%"),
                ("Conversion", "4.82%", "+0.6%"),
                ("Avg. order", "$86.20", "-1.8%"),
            ],
            Period::Month => [
                ("Revenue", "$74,860", "+9.1%"),
                ("Active accounts", "9,860", "+6.4%"),
                ("Conversion", "4.61%", "+0.3%"),
                ("Avg. order", "$82.40", "+1.2%"),
            ],
            Period::Quarter => [
                ("Revenue", "$228,900", "+18.7%"),
                ("Active accounts", "28,410", "+14.2%"),
                ("Conversion", "4.95%", "+0.9%"),
                ("Avg. order", "$91.10", "+3.4%"),
            ],
        }
    }

    const fn revenue_csv(self) -> &'static str {
        match self {
            Period::Week => "18,22,20,28,31,29,36",
            Period::Month => "42,48,45,52,58,61,57,66",
            Period::Quarter => "112,128,121,139,148,156,162,171,180,176,189,204",
        }
    }

    const fn revenue_labels(self) -> &'static str {
        match self {
            Period::Week => "Mon,Tue,Wed,Thu,Fri,Sat,Sun",
            Period::Month => "W1,W2,W3,W4,W5,W6,W7,W8",
            Period::Quarter => "Jan,Feb,Mar,Apr,May,Jun,Jul,Aug,Sep,Oct,Nov,Dec",
        }
    }

    const fn traffic_csv(self) -> &'static str {
        let _ = self;
        "42,28,18,12"
    }

    fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|period| period.key() == raw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectFilter {
    All,
    Active,
    AtRisk,
}

impl ProjectFilter {
    const ALL: [ProjectFilter; 3] = [
        ProjectFilter::All,
        ProjectFilter::Active,
        ProjectFilter::AtRisk,
    ];

    const fn key(self) -> &'static str {
        match self {
            ProjectFilter::All => "all",
            ProjectFilter::Active => "active",
            ProjectFilter::AtRisk => "at-risk",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            ProjectFilter::All => "All",
            ProjectFilter::Active => "Active",
            ProjectFilter::AtRisk => "At risk",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|filter| filter.key() == raw)
    }
}

struct Project {
    id: &'static str,
    name: &'static str,
    owner: &'static str,
    status: &'static str,
    progress: &'static str,
    updated: &'static str,
}

const PROJECTS: [Project; 5] = [
    Project {
        id: "atlas",
        name: "Atlas redesign",
        owner: "Ada Lovelace",
        status: "Active",
        progress: "72%",
        updated: "2m ago",
    },
    Project {
        id: "mobile",
        name: "Mobile onboarding",
        owner: "Grace Hopper",
        status: "At risk",
        progress: "45%",
        updated: "1h ago",
    },
    Project {
        id: "billing",
        name: "Billing rewrite",
        owner: "Linus Torvalds",
        status: "Active",
        progress: "88%",
        updated: "3h ago",
    },
    Project {
        id: "search",
        name: "Search relevance",
        owner: "Margaret Hamilton",
        status: "Paused",
        progress: "30%",
        updated: "Yesterday",
    },
    Project {
        id: "audit",
        name: "Accessibility audit",
        owner: "Ada Lovelace",
        status: "Done",
        progress: "100%",
        updated: "Mon",
    },
];

/// View state for the native dashboard example.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DashboardState {
    pub section: Section,
    pub period: Period,
    pub project_filter: ProjectFilter,
    pub search: String,
    pub workspace_name: String,
    pub live_updates: bool,
    pub weekly_digest: bool,
    pub refresh_minutes: u32,
    pub saved: bool,
    pub refreshes: u32,
}

impl Default for DashboardState {
    fn default() -> Self {
        Self {
            section: Section::Overview,
            period: Period::Week,
            project_filter: ProjectFilter::All,
            search: String::new(),
            workspace_name: "Acme Studio".into(),
            live_updates: true,
            weekly_digest: false,
            refresh_minutes: 15,
            saved: true,
            refreshes: 0,
        }
    }
}

impl DashboardState {
    /// Applies one semantic action. Returns true when the tree should rebuild.
    pub fn apply_action(&mut self, event: &ActionEvent) -> bool {
        let id = event.node_id.as_str();
        match event.action {
            Action::Click => {
                if let Some(raw) = id.strip_prefix("dashboard/nav/") {
                    if let Some(section) = Section::parse(raw) {
                        self.section = section;
                        return true;
                    }
                }
                if let Some(raw) = id.strip_prefix("dashboard/period/") {
                    if let Some(period) = Period::parse(raw) {
                        self.period = period;
                        return true;
                    }
                }
                if let Some(raw) = id.strip_prefix("dashboard/projects/filter/") {
                    if let Some(filter) = ProjectFilter::parse(raw) {
                        self.project_filter = filter;
                        return true;
                    }
                }
                match id {
                    "dashboard/refresh" => {
                        self.refreshes = self.refreshes.wrapping_add(1);
                        return true;
                    }
                    "dashboard/settings/live" => {
                        self.live_updates = !self.live_updates;
                        self.saved = false;
                        return true;
                    }
                    "dashboard/settings/digest" => {
                        self.weekly_digest = !self.weekly_digest;
                        self.saved = false;
                        return true;
                    }
                    "dashboard/settings/save" => {
                        self.saved = true;
                        return true;
                    }
                    "dashboard/appbar/notifications" | "dashboard/appbar/settings" => {
                        self.section = Section::Settings;
                        return true;
                    }
                    "dashboard/new-project" => {
                        self.section = Section::Projects;
                        return true;
                    }
                    _ => {}
                }
            }
            Action::SetText => {
                if id == "dashboard/projects/search" {
                    self.search = event.arg.clone().unwrap_or_default();
                    return true;
                }
                if id == "dashboard/settings/name" {
                    self.workspace_name = event.arg.clone().unwrap_or_default();
                    self.saved = false;
                    return true;
                }
            }
            Action::SetValue if id == "dashboard/settings/refresh" => {
                if let Some(minutes) = event.arg.as_deref().and_then(|raw| raw.parse::<u32>().ok())
                {
                    self.refresh_minutes = minutes.clamp(1, 60);
                    self.saved = false;
                }
                return true;
            }
            _ => {}
        }
        false
    }

    fn filtered_projects(&self) -> Vec<&'static Project> {
        let query = self.search.trim().to_ascii_lowercase();
        PROJECTS
            .iter()
            .filter(|project| {
                let status_match = match self.project_filter {
                    ProjectFilter::All => true,
                    ProjectFilter::Active => project.status == "Active",
                    ProjectFilter::AtRisk => project.status == "At risk",
                };
                let query_match = query.is_empty()
                    || project.name.to_ascii_lowercase().contains(&query)
                    || project.owner.to_ascii_lowercase().contains(&query)
                    || project.status.to_ascii_lowercase().contains(&query);
                status_match && query_match
            })
            .collect()
    }

    /// Builds the complete dashboard semantic tree for the current state.
    pub fn tree(&self) -> SemanticTree {
        let nav = self.sidebar();
        let main = self.main_content();
        let body = Node::new("dashboard/body", Role::Row, "Dashboard body")
            .style(
                plain_box()
                    .gap(px(0.0))
                    .with_width(Dimension::Percent(100.0))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0))
                    .align(Align::Stretch),
            )
            .child(nav)
            .child(main);

        let appbar = Node::new("dashboard/appbar", Role::AppBar, "Trel Cloud")
            .style(
                plain_box()
                    .background(token("surface.raised"))
                    .foreground(token("text.primary"))
                    .border(bottom_border())
                    .radius(0.0)
                    .padding(Edges::xy(px(18.0), px(10.0)))
                    .gap(px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            )
            .children(vec![
                Node::new("dashboard/appbar/spacer", Role::Spacer, ""),
                Node::new(
                    "dashboard/appbar/status",
                    Role::Status,
                    format!("All systems operational · refreshed {}x", self.refreshes),
                )
                .style(NodeStyle::new().foreground(token("text.tertiary"))),
                Node::new(
                    "dashboard/appbar/notifications",
                    Role::IconButton,
                    "Notifications",
                )
                .value("bell")
                .variant("ghost")
                .action(Action::Click),
                Node::new("dashboard/appbar/settings", Role::IconButton, "Settings")
                    .value("settings")
                    .variant("ghost")
                    .action(Action::Click),
                Node::new("dashboard/appbar/avatar", Role::Avatar, "Ada Lovelace")
                    .description("md online"),
            ]);

        let scaffold = Node::new("dashboard/scaffold", Role::Scaffold, "Trel Cloud dashboard")
            .style(
                plain_box()
                    .background(token("surface.canvas"))
                    .border(clear_border())
                    .gap(px(0.0))
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(appbar)
            .child(body);

        let window = Node::new("dashboard/window", Role::Window, "Trel Cloud — Dashboard")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(scaffold);

        SemanticTree::new(window)
    }

    fn sidebar(&self) -> Node {
        let nav_items: Vec<Node> = Section::ALL
            .iter()
            .map(|section| {
                let selected = *section == self.section;
                Node::new(
                    format!("dashboard/nav/{}", section.key()),
                    Role::ListItem,
                    section.label(),
                )
                .selected(selected)
                .action(Action::Click)
                .style(
                    NodeStyle::new()
                        .foreground(token("sidebar.fg"))
                        .background(if selected {
                            token("surface.selected")
                        } else {
                            token("surface.canvas").with_alpha(0.0)
                        })
                        .border(clear_border())
                        .padding(Edges::xy(px(10.0), px(8.0)))
                        .gap(px(2.0))
                        .with_width(Dimension::Percent(100.0)),
                )
            })
            .collect();

        let brand = Node::new("dashboard/sidebar/brand-row", Role::Row, "")
            .style(
                plain_box()
                    .gap(px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            )
            .children(vec![
                Node::new("dashboard/sidebar/brand", Role::Avatar, "Acme Studio").description("md"),
                Node::new("dashboard/sidebar/brand-text", Role::Stack, "")
                    .description("stretch")
                    .style(
                        NodeStyle::new()
                            .gap(px(1.0))
                            .flex_1(true)
                            .min_width(px(0.0)),
                    )
                    .children(vec![
                        text_node(
                            "dashboard/sidebar/brand-name",
                            &self.workspace_name,
                            14.0,
                            600,
                            "sidebar.fg",
                        ),
                        text_node(
                            "dashboard/sidebar/brand-plan",
                            "Pro workspace · 8 seats",
                            11.5,
                            400,
                            "text.tertiary",
                        ),
                    ]),
            ]);

        let usage = Node::new("dashboard/sidebar/usage", Role::Stack, "")
            .description("stretch")
            .style(
                NodeStyle::new()
                    .background(token("surface.subtle"))
                    .border(Border::all(1.0, token("border.default")))
                    .radius(10.0)
                    .padding(Edges::all(px(12.0)))
                    .gap(px(8.0)),
            )
            .children(vec![
                text_node(
                    "dashboard/sidebar/usage-title",
                    "Workspace usage",
                    12.0,
                    500,
                    "sidebar.fg",
                ),
                Node::new(
                    "dashboard/sidebar/usage-progress",
                    Role::Progress,
                    "Storage",
                )
                .value("68")
                .style(NodeStyle::new().with_width(Dimension::Percent(100.0))),
                text_node(
                    "dashboard/sidebar/usage-caption",
                    "6.8 GB of 10 GB used",
                    11.0,
                    400,
                    "text.tertiary",
                ),
            ]);

        Node::new("dashboard/sidebar", Role::NavigationDrawer, "Workspace")
            .style(
                plain_box()
                    .background(token("sidebar.bg"))
                    .foreground(token("sidebar.fg"))
                    .border(Border::all(1.0, token("sidebar.border")))
                    .radius(0.0)
                    .padding(Edges::all(px(14.0)))
                    .gap(px(10.0))
                    .with_width(px(236.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .children(vec![
                brand,
                Node::new("dashboard/sidebar/sep", Role::Separator, ""),
                Node::new("dashboard/sidebar/nav", Role::List, "Primary navigation")
                    .style(
                        NodeStyle::new()
                            .gap(px(2.0))
                            .with_width(Dimension::Percent(100.0)),
                    )
                    .children(nav_items),
                Node::new("dashboard/sidebar/sep2", Role::Separator, ""),
                usage,
                Node::new("dashboard/sidebar/spacer", Role::Spacer, ""),
                Node::new("dashboard/sidebar/status", Role::Status, "Synced just now")
                    .style(NodeStyle::new().foreground(token("text.tertiary"))),
            ])
    }

    fn main_content(&self) -> Node {
        let header = self.page_header();
        let content = match self.section {
            Section::Overview => self.overview_page(),
            Section::Analytics => self.analytics_page(),
            Section::Projects => self.projects_page(),
            Section::Settings => self.settings_page(),
        };

        Node::new("dashboard/main", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .background(token("surface.canvas"))
                    .gap(px(14.0))
                    .padding(Edges::all(px(20.0)))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .children(vec![header, content])
    }

    fn page_header(&self) -> Node {
        let title =
            Node::new(
                "dashboard/header/title",
                Role::Heading,
                self.section.label(),
            )
            .style(NodeStyle::new().foreground(token("text.primary")).text(
                TextStyle {
                    font_size: Some(FontSize::Px(24.0)),
                    font_weight: Some(600),
                    line_height: Some(LineHeight::Multiple(1.2)),
                    letter_spacing: Some(-0.4),
                    ..TextStyle::default()
                },
            ));
        let subtitle = text_node(
            "dashboard/header/subtitle",
            self.section.subtitle(),
            13.0,
            400,
            "text.secondary",
        );
        let titles = Node::new("dashboard/header/titles", Role::Stack, "")
            .description("stretch")
            .style(
                NodeStyle::new()
                    .gap(px(3.0))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0)),
            )
            .children(vec![title, subtitle]);

        let controls = match self.section {
            Section::Overview | Section::Analytics => {
                let period = Node::new("dashboard/period", Role::SegmentedButton, "Time range")
                    .children(
                        Period::ALL
                            .iter()
                            .map(|period| {
                                Node::new(
                                    format!("dashboard/period/{}", period.key()),
                                    Role::Button,
                                    period.label(),
                                )
                                .selected(*period == self.period)
                                .action(Action::Click)
                            })
                            .collect::<Vec<_>>(),
                    );
                row(
                    "dashboard/header/controls",
                    8.0,
                    vec![
                        period,
                        Node::new("dashboard/refresh", Role::IconButton, "Refresh data")
                            .value("refresh-cw")
                            .variant("outline")
                            .action(Action::Click),
                    ],
                )
            }
            Section::Projects => row(
                "dashboard/header/controls",
                8.0,
                vec![
                    Node::new("dashboard/new-project", Role::Button, "New project")
                        .action(Action::Click),
                ],
            ),
            Section::Settings => row(
                "dashboard/header/controls",
                8.0,
                vec![
                    Node::new(
                        "dashboard/settings/status",
                        Role::Status,
                        if self.saved {
                            "All changes saved"
                        } else {
                            "Unsaved changes"
                        },
                    )
                    .style(NodeStyle::new().foreground(token("text.secondary"))),
                    Node::new("dashboard/settings/save", Role::Button, "Save changes")
                        .action(Action::Click),
                ],
            ),
        };

        Node::new("dashboard/header", Role::Row, "")
            .style(
                plain_box()
                    .background(token("surface.canvas").with_alpha(0.0))
                    .border(clear_border())
                    .gap(px(12.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            )
            .children(vec![titles, controls])
    }

    fn overview_page(&self) -> Node {
        let kpis = match self.period {
            Period::Week => self.kpi_row("week", Period::Week.note()),
            Period::Month => self.kpi_row("month", Period::Month.note()),
            Period::Quarter => self.kpi_row("quarter", Period::Quarter.note()),
        };

        let revenue_card = panel_card(
            "dashboard/revenue",
            "Revenue",
            NodeStyle::new()
                .grow(2.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(310.0)),
            vec![Node::new("dashboard/revenue/chart", Role::Chart, "")
                .value(self.period.revenue_csv())
                .description(format!("area labels={}", self.period.revenue_labels()))
                .variant("plain")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::Percent(100.0))
                        .with_height(px(220.0))
                        .padding(Edges::all(px(0.0))),
                )],
        );

        let traffic_card = panel_card(
            "dashboard/traffic",
            "Traffic sources",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(310.0)),
            vec![
                Node::new("dashboard/traffic/chart", Role::Chart, "")
                    .value(self.period.traffic_csv())
                    .description("donut labels=Direct,Search,Social,Referral")
                    .variant("plain")
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::Percent(100.0))
                            .with_height(px(110.0))
                            .padding(Edges::all(px(0.0))),
                    ),
                Node::new("dashboard/traffic/legend", Role::Stack, "")
                    .description("stretch")
                    .style(NodeStyle::new().gap(px(6.0)))
                    .children(vec![
                        legend_row(
                            "dashboard/traffic/legend-1",
                            "Direct",
                            "42%",
                            "text.primary",
                        ),
                        legend_row(
                            "dashboard/traffic/legend-2",
                            "Search",
                            "28%",
                            "text.secondary",
                        ),
                        legend_row(
                            "dashboard/traffic/legend-3",
                            "Social",
                            "18%",
                            "text.secondary",
                        ),
                        legend_row(
                            "dashboard/traffic/legend-4",
                            "Referral",
                            "12%",
                            "text.secondary",
                        ),
                    ]),
            ],
        );

        let charts = stretch_row("dashboard/charts", 16.0, vec![revenue_card, traffic_card]);

        let projects_card = panel_card(
            "dashboard/overview-projects",
            "Active projects",
            NodeStyle::new()
                .grow(2.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(310.0)),
            vec![self.projects_table(&PROJECTS[..4])],
        );

        let activity_card = panel_card(
            "dashboard/activity",
            "Recent activity",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(310.0)),
            vec![activity_list()],
        );

        let bottom = stretch_row("dashboard/bottom", 16.0, vec![projects_card, activity_card]);

        Node::new("dashboard/page/overview", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(vec![kpis, charts, bottom])
    }

    fn analytics_page(&self) -> Node {
        let kpis = self.kpi_row("analytics", self.period.note());

        let daily_card = panel_card(
            "dashboard/analytics-daily",
            "Sessions by period",
            NodeStyle::new()
                .grow(2.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(320.0)),
            vec![
                Node::new("dashboard/analytics/daily-chart", Role::Chart, "")
                    .value(self.period.revenue_csv())
                    .description(format!("bar labels={}", self.period.revenue_labels()))
                    .variant("plain")
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::Percent(100.0))
                            .with_height(px(240.0))
                            .padding(Edges::all(px(0.0))),
                    ),
            ],
        );

        let channels_card = panel_card(
            "dashboard/analytics-channels",
            "Channel quality",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(320.0)),
            vec![
                progress_row("dashboard/analytics/organic", "Organic search", "78%"),
                progress_row("dashboard/analytics/direct", "Direct", "64%"),
                progress_row("dashboard/analytics/social", "Social", "51%"),
                progress_row("dashboard/analytics/email", "Email", "42%"),
            ],
        );

        let activity_card = panel_card(
            "dashboard/analytics-heatmap",
            "Weekly activity",
            NodeStyle::new().min_width(px(0.0)).with_height(px(280.0)),
            vec![Node::new("dashboard/analytics/heatmap", Role::Heatmap, "")
                .description("cols=12")
                .value("1,2,2,3,4,3,2,1,2,3,4,5,3,2,1,2,3,4,5,3,2,1,2,3")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::Percent(100.0))
                        .with_height(px(190.0))
                        .padding(Edges::all(px(0.0))),
                )],
        );

        let top = stretch_row(
            "dashboard/analytics-top",
            16.0,
            vec![daily_card, channels_card],
        );
        let bottom = stretch_row("dashboard/analytics-bottom", 16.0, vec![activity_card]);

        Node::new("dashboard/page/analytics", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(vec![kpis, top, bottom])
    }

    fn projects_page(&self) -> Node {
        let visible = self.filtered_projects();
        let filters = Node::new(
            "dashboard/projects/filters",
            Role::SegmentedButton,
            "Status filter",
        )
        .children(
            ProjectFilter::ALL
                .iter()
                .map(|filter| {
                    Node::new(
                        format!("dashboard/projects/filter/{}", filter.key()),
                        Role::Button,
                        filter.label(),
                    )
                    .selected(*filter == self.project_filter)
                    .action(Action::Click)
                })
                .collect::<Vec<_>>(),
        );

        let toolbar = Node::new("dashboard/projects/toolbar", Role::Row, "")
            .style(
                plain_box()
                    .gap(px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            )
            .children(vec![
                Node::new("dashboard/projects/search", Role::Search, "Search projects")
                    .description("Filter by project, owner or status")
                    .value(self.search.clone())
                    .action(Action::SetText)
                    .style(NodeStyle::new().with_width(px(320.0)).min_width(px(180.0))),
                filters,
                Node::new("dashboard/projects/toolbar/spacer", Role::Spacer, ""),
                Node::new(
                    "dashboard/projects/count",
                    Role::Status,
                    format!("Showing {} of {} projects", visible.len(), PROJECTS.len()),
                )
                .style(NodeStyle::new().foreground(token("text.secondary"))),
            ]);

        let body = if visible.is_empty() {
            Node::new(
                "dashboard/projects/empty",
                Role::Empty,
                "No matching projects",
            )
            .description("Try a different search or filter.")
            .style(
                plain_box()
                    .background(token("surface.subtle"))
                    .border(Border::all(1.0, token("border.default")))
                    .radius(10.0)
                    .padding(Edges::all(px(24.0)))
                    .gap(px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            )
        } else {
            self.projects_table(visible.iter().copied())
        };

        let card = panel_card(
            "dashboard/projects/card",
            "Project portfolio",
            NodeStyle::new().min_width(px(0.0)).with_height(px(520.0)),
            vec![toolbar, body],
        );

        Node::new("dashboard/page/projects", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(vec![projects_kpi_row(), card])
    }

    fn settings_page(&self) -> Node {
        let general = panel_card(
            "dashboard/settings/general",
            "General",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(260.0)),
            vec![
                Node::new("dashboard/settings/name", Role::TextInput, "Workspace name")
                    .value(self.workspace_name.clone())
                    .action(Action::SetText),
                Node::new("dashboard/settings/plan", Role::Combobox, "Plan").value("Pro — monthly"),
                Node::new(
                    "dashboard/settings/save-note",
                    Role::Text,
                    "Changes apply immediately after saving.",
                )
                .style(NodeStyle::new().foreground(token("text.tertiary"))),
            ],
        );

        let preferences = panel_card(
            "dashboard/settings/preferences",
            "Preferences",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(260.0)),
            vec![
                Node::new("dashboard/settings/live", Role::Switch, "Live updates")
                    .checked(self.live_updates)
                    .action(Action::Click),
                Node::new("dashboard/settings/digest", Role::Checkbox, "Weekly digest")
                    .checked(self.weekly_digest)
                    .action(Action::Click),
                Node::new(
                    "dashboard/settings/refresh",
                    Role::Slider,
                    "Refresh interval",
                )
                .description("min=1 max=60 step=1 suffix=m")
                .value(self.refresh_minutes.to_string())
                .action(Action::SetValue),
                Node::new(
                    "dashboard/settings/refresh-note",
                    Role::Text,
                    format!("Refresh data every {} minutes.", self.refresh_minutes),
                )
                .style(NodeStyle::new().foreground(token("text.tertiary"))),
            ],
        );

        stretch_row("dashboard/page/settings", 16.0, vec![general, preferences])
    }

    fn kpi_row(&self, key: &str, note: &str) -> Node {
        let kpis = self.period.kpis();
        let cards: Vec<Node> = kpis
            .iter()
            .enumerate()
            .map(|(index, (label, value, delta))| {
                Node::new(
                    format!("dashboard/kpi/{key}/{index}"),
                    Role::Statistic,
                    *label,
                )
                .value(*value)
                .description(format!("{delta} {note}"))
                .style(
                    NodeStyle::new()
                        .grow(1.0)
                        .flex_1(true)
                        .min_width(px(170.0))
                        .with_height(px(104.0)),
                )
            })
            .collect();
        stretch_row(&format!("dashboard/kpis/{key}"), 16.0, cards)
    }

    fn projects_table<'a>(&self, projects: impl IntoIterator<Item = &'a Project>) -> Node {
        let mut children = vec![
            Node::new(
                "dashboard/projects/table/header/project",
                Role::ColumnHeader,
                "Project",
            ),
            Node::new(
                "dashboard/projects/table/header/owner",
                Role::ColumnHeader,
                "Owner",
            ),
            Node::new(
                "dashboard/projects/table/header/status",
                Role::ColumnHeader,
                "Status",
            ),
            Node::new(
                "dashboard/projects/table/header/progress",
                Role::ColumnHeader,
                "Progress",
            )
            .variant("end"),
            Node::new(
                "dashboard/projects/table/header/updated",
                Role::ColumnHeader,
                "Updated",
            )
            .variant("end"),
        ];
        for project in projects {
            let prefix = format!("dashboard/projects/table/row/{}", project.id);
            children.push(
                Node::new(&prefix, Role::Row, "")
                    .children(vec![
                        Node::new(format!("{prefix}/name"), Role::Cell, "").value(project.name),
                        Node::new(format!("{prefix}/owner"), Role::Cell, "").value(project.owner),
                        Node::new(format!("{prefix}/status"), Role::Cell, "").value(project.status),
                        Node::new(format!("{prefix}/progress"), Role::Cell, "")
                            .value(project.progress)
                            .variant("end"),
                        Node::new(format!("{prefix}/updated"), Role::Cell, "")
                            .value(project.updated)
                            .variant("muted")
                            .variant("end"),
                    ])
                    .action(Action::Click),
            );
        }
        Node::new("dashboard/projects/table", Role::Table, "Projects")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .border(clear_border()),
            )
            .children(children)
    }
}

fn px(value: f32) -> Dimension {
    Dimension::px(value)
}

fn token(name: &str) -> ColorRef {
    ColorRef::token(name)
}

fn clear_border() -> Border {
    Border::all(0.0, token("border.default").with_alpha(0.0))
}

fn bottom_border() -> Border {
    let mut border = Border::all(1.0, token("border.default"));
    border.sides = Some(BorderSides {
        top: false,
        right: false,
        bottom: true,
        left: false,
    });
    border
}

fn plain_box() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.canvas").with_alpha(0.0))
        .border(clear_border())
        .padding(Edges::all(px(0.0)))
        .gap(px(0.0))
}

fn row_style(gap: f32) -> NodeStyle {
    plain_box().gap(px(gap)).align(Align::Center)
}

fn row(id: &str, gap: f32, children: Vec<Node>) -> Node {
    Node::new(id, Role::Row, "")
        .style(row_style(gap))
        .children(children)
}

fn stretch_row(id: &str, gap: f32, children: Vec<Node>) -> Node {
    Node::new(id, Role::Row, "")
        .style(
            plain_box()
                .gap(px(gap))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Stretch),
        )
        .children(children)
}

fn text_node(id: &str, label: &str, size: f32, weight: u16, color: &str) -> Node {
    Node::new(id, Role::Text, label).style(NodeStyle::new().foreground(token(color)).text(
        TextStyle {
            font_size: Some(FontSize::Px(size)),
            font_weight: Some(weight),
            line_height: Some(LineHeight::Multiple(1.35)),
            color: Some(token(color)),
            ..TextStyle::default()
        },
    ))
}

fn panel_card(id: &str, title: &str, style: NodeStyle, body: Vec<Node>) -> Node {
    Node::new(id, Role::Card, title).style(style).child(
        Node::new(format!("{id}/body"), Role::Stack, "")
            .description("stretch")
            .style(NodeStyle::new().gap(px(10.0)).margin(Edges {
                top: Some(px(24.0)),
                right: None,
                bottom: None,
                left: None,
            }))
            .children(body),
    )
}

fn legend_row(id: &str, label: &str, value: &str, color: &str) -> Node {
    Node::new(id, Role::Row, "")
        .style(
            plain_box()
                .gap(px(8.0))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center),
        )
        .children(vec![
            text_node(&format!("{id}/label"), label, 12.5, 500, "text.primary"),
            Node::new(format!("{id}/spacer"), Role::Spacer, ""),
            text_node(&format!("{id}/value"), value, 12.0, 500, color),
        ])
}

fn progress_row(id: &str, label: &str, value: &str) -> Node {
    Node::new(id, Role::Progress, label).value(value).style(
        NodeStyle::new()
            .with_width(Dimension::Percent(100.0))
            .min_height(px(38.0)),
    )
}

fn activity_list() -> Node {
    let items = [
        (
            "dashboard/activity/1",
            "Ada completed Accessibility audit",
            "2 minutes ago",
        ),
        (
            "dashboard/activity/2",
            "Grace shared Mobile onboarding",
            "18 minutes ago",
        ),
        (
            "dashboard/activity/3",
            "Linus merged Billing rewrite #142",
            "1 hour ago",
        ),
        (
            "dashboard/activity/4",
            "New comment on Atlas redesign",
            "3 hours ago",
        ),
    ];
    Node::new("dashboard/activity/list", Role::List, "Recent activity")
        .style(NodeStyle::new().gap(px(2.0)))
        .children(
            items
                .iter()
                .enumerate()
                .map(|(index, (id, label, description))| {
                    Node::new(*id, Role::ListItem, *label)
                        .description(*description)
                        .selected(index == 0)
                        .style(
                            NodeStyle::new()
                                .padding(Edges::xy(px(8.0), px(7.0)))
                                .with_width(Dimension::Percent(100.0)),
                        )
                })
                .collect::<Vec<_>>(),
        )
}

fn projects_kpi_row() -> Node {
    let items = [
        ("Active projects", "5", "+2 this month"),
        ("On track", "3", "60% of portfolio"),
        ("At risk", "1", "Needs attention"),
        ("Avg. completion", "67%", "+8% this month"),
    ];
    let cards = items
        .iter()
        .enumerate()
        .map(|(index, (label, value, delta))| {
            Node::new(
                format!("dashboard/kpi/projects/{index}"),
                Role::Statistic,
                *label,
            )
            .value(*value)
            .description(*delta)
            .style(
                NodeStyle::new()
                    .grow(1.0)
                    .flex_1(true)
                    .min_width(px(170.0))
                    .with_height(px(104.0)),
            )
        })
        .collect();
    stretch_row("dashboard/kpis/projects", 16.0, cards)
}

/// Renders the dashboard's initial screen offscreen to an RGBA image.
pub fn render_snapshot(
    state: &DashboardState,
    scheme: ColorScheme,
    scale: f32,
) -> Result<RgbaImage, PaintError> {
    let mut renderer = NativeRenderer::new(state.tree(), &Theme::zinc(), scheme, scale);
    renderer.render_to_image(WINDOW_SIZE, scale)
}

/// Launches the interactive native dashboard window.
pub fn run_native(initial: DashboardState, scheme: ColorScheme) -> Result<(), PlatformError> {
    run_native_with_control(initial, scheme, None)
}

impl App for DashboardState {
    fn name(&self) -> &'static str {
        "Trel Cloud"
    }

    fn view(&self) -> SemanticTree {
        self.tree()
    }

    fn describe(&self) -> Value {
        json!({
            "screen": self.section.label(),
            "section": self.section.key(),
            "state": {
                "period": self.period.key(),
                "project_filter": self.project_filter.key(),
                "search": self.search,
                "live_updates": self.live_updates,
                "weekly_digest": self.weekly_digest,
                "refresh_minutes": self.refresh_minutes,
            }
        })
    }

    fn state(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn snapshot(&self) -> Value {
        self.state()
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|error| UserError::internal(format!("restore failed: {error}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        Vec::new()
    }

    fn invoke(
        &mut self,
        intent: &str,
        _input: Value,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        Err(UserError::unknown_intent(intent))
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }

    fn transitions_are_atomic(&self) -> bool {
        true
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        arg: Option<&str>,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        let event = ActionEvent {
            node_id: node.to_string(),
            role: Role::Button,
            action,
            arg: arg.map(str::to_string),
        };
        let changed = self.apply_action(&event);
        Ok(TransitionOutcome::ok(json!({ "changed": changed })).undoable(false))
    }
}

impl AppInit for DashboardState {
    fn init(_cx: &mut Ctx<'_>) -> Self {
        Self::default()
    }
}

/// Launches the interactive native dashboard window with an optional local
/// control server.
pub fn run_native_with_control(
    initial: DashboardState,
    scheme: ColorScheme,
    control: Option<ControlServerConfig>,
) -> Result<(), PlatformError> {
    let session = Session::launch(7, move |_cx| initial);
    let host = SessionHost::new(session, control);
    let options = RenderOptions {
        title: "Trel Cloud — Native Dashboard".to_string(),
        size: WINDOW_SIZE,
        theme: Theme::zinc(),
        scheme,
        interactive_motion: true,
        ..RenderOptions::default()
    };
    run_controller(Box::new(host), options)
}

/// Plays the deterministic demo script offscreen and records its frames.
pub fn run_demo(
    initial: DashboardState,
    scheme: ColorScheme,
    script_path: &Path,
    options: &DemoRecordOptions,
) -> Result<RecordOutput, String> {
    let script = DemoScript::from_file(script_path)?;
    let session = Session::launch(7, move |_cx| initial);
    let host = SessionHost::new(session, None);
    record_demo_script(host, &script, scheme, options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(id: &str) -> ActionEvent {
        ActionEvent {
            node_id: id.to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        }
    }

    #[test]
    fn all_section_trees_are_schema_valid() {
        for section in Section::ALL {
            let state = DashboardState {
                section,
                ..DashboardState::default()
            };
            let issues = validate_tree_props(&state.tree());
            assert!(
                issues.is_empty(),
                "dashboard tree for {section:?} issues: {issues:#?}"
            );
        }
    }

    #[test]
    fn navigation_and_period_actions_update_tree() {
        let mut state = DashboardState::default();
        assert!(state.apply_action(&click("dashboard/nav/projects")));
        assert_eq!(state.section, Section::Projects);
        assert!(state.apply_action(&click("dashboard/period/quarter")));
        assert_eq!(state.period, Period::Quarter);

        let tree = state.tree();
        assert!(tree.find("dashboard/nav/projects").is_some());
        assert!(tree.find("dashboard/projects/table").is_some());
    }

    #[test]
    fn project_search_and_filter_change_visible_rows() {
        let mut state = DashboardState {
            section: Section::Projects,
            ..DashboardState::default()
        };
        state.apply_action(&ActionEvent {
            node_id: "dashboard/projects/search".to_string(),
            role: Role::Search,
            action: Action::SetText,
            arg: Some("mobile".to_string()),
        });
        state.apply_action(&click("dashboard/projects/filter/at-risk"));
        let tree = state.tree();
        assert!(tree.find("dashboard/projects/table/row/mobile").is_some());
        assert!(tree.find("dashboard/projects/table/row/atlas").is_none());
        assert!(tree.find("dashboard/projects/count").is_some());
    }

    #[test]
    fn settings_actions_toggle_and_save() {
        let mut state = DashboardState::default();
        assert!(state.apply_action(&click("dashboard/nav/settings")));
        assert!(state.apply_action(&click("dashboard/settings/live")));
        assert!(!state.live_updates);
        assert!(!state.saved);
        assert!(state.apply_action(&click("dashboard/settings/digest")));
        assert!(state.weekly_digest);
        state.apply_action(&ActionEvent {
            node_id: "dashboard/settings/refresh".to_string(),
            role: Role::Slider,
            action: Action::SetValue,
            arg: Some("30".to_string()),
        });
        assert_eq!(state.refresh_minutes, 30);
        assert!(state.apply_action(&click("dashboard/settings/save")));
        assert!(state.saved);
        assert!(state.tree().find("dashboard/settings/refresh").is_some());
    }
}
