//! Curated shadcn/ui-style semantic trees used by the `showcase` HTML example.
//!
//! Each tree is a standalone demo page rendered through the normal
//! `render_document` pipeline, so the generated HTML exercises the same
//! semantic nodes, accessibility attributes, theme tokens and `NodeStyle`
//! resolution as real Trel applications.

use trel_core::{Action, Node, Role, SemanticTree};

fn n(id: &str, role: Role, label: &str) -> Node {
    Node::new(id, role, label)
}

fn button(id: &str, label: &str, variant: &str) -> Node {
    n(id, Role::Button, label)
        .variant(variant)
        .action(Action::Click)
}

fn icon_button(id: &str, label: &str, icon: &str, tooltip: Option<&str>) -> Node {
    let mut node = n(id, Role::IconButton, label)
        .value(icon)
        .action(Action::Click);
    if let Some(text) = tooltip {
        node = node.child(n(&format!("{id}/tooltip"), Role::Tooltip, text));
    }
    node
}

fn page(root_id: &str, page_label: &str, heading: &str, children: Vec<Node>) -> SemanticTree {
    SemanticTree::new(
        n(root_id, Role::Window, page_label)
            .child(n(&format!("{root_id}/screen"), Role::Screen, heading).children(children)),
    )
}

fn tabs(id: &str, labels: &[(&str, &str, bool)]) -> Node {
    n(id, Role::TabList, "Sections").children(
        labels
            .iter()
            .map(|(slug, label, selected)| {
                n(&format!("{id}/{slug}"), Role::Tab, label).selected(*selected)
            })
            .collect(),
    )
}

fn form_field(id: &str, label: &str, hint: &str, input: Node) -> Node {
    n(id, Role::FormField, label).description(hint).child(input)
}

/// Analytics dashboard: statistics, charts, heatmap, activity timeline and tasks.
pub fn dashboard_tree() -> SemanticTree {
    let stats = n("showcase/dashboard/stats", Role::Grid, "Key metrics")
        .description("cols=4 gap=16")
        .children(vec![
            n(
                "showcase/dashboard/stat-revenue",
                Role::Statistic,
                "Revenue",
            )
            .value("$48,290")
            .description("+12.5% vs last month"),
            n(
                "showcase/dashboard/stat-users",
                Role::Statistic,
                "Active users",
            )
            .value("2,481")
            .description("+8.2% this week"),
            n(
                "showcase/dashboard/stat-conversion",
                Role::Statistic,
                "Conversion",
            )
            .value("3.42%")
            .description("+0.4pt from campaign"),
            n("showcase/dashboard/stat-churn", Role::Statistic, "Churn")
                .value("1.8%")
                .description("-0.2pt improvement"),
        ]);

    let charts = n("showcase/dashboard/charts", Role::Grid, "Insights")
        .description("cols=2 gap=16")
        .children(vec![
            n(
                "showcase/dashboard/revenue-card",
                Role::Card,
                "Revenue overview",
            )
            .children(vec![
                n(
                    "showcase/dashboard/revenue-copy",
                    Role::Text,
                    "Monthly recurring revenue across the last eight months.",
                ),
                n(
                    "showcase/dashboard/revenue-chart",
                    Role::Chart,
                    "Revenue by month",
                )
                .value("4,8,6,12,9,14,11,16"),
                n("showcase/dashboard/revenue-legend", Role::Row, "Legend").children(vec![
                    n("showcase/dashboard/revenue-tag-1", Role::Tag, "MRR"),
                    n("showcase/dashboard/revenue-tag-2", Role::Tag, "Expansion"),
                    n("showcase/dashboard/revenue-tag-3", Role::Tag, "Renewals"),
                ]),
            ]),
            n(
                "showcase/dashboard/activity-card",
                Role::Card,
                "Weekly activity",
            )
            .children(vec![
                n(
                    "showcase/dashboard/activity-copy",
                    Role::Text,
                    "Team contributions by day, Monday to Sunday.",
                ),
                n(
                    "showcase/dashboard/heatmap",
                    Role::Heatmap,
                    "Contribution heatmap",
                )
                .value("0,1,2,3,4,2,1,3,0,4,2,1,4,3,2,0,1,4,3,2,1,0,4,2,3,1,2,4,0,3,1,2,4,3,2,0")
                .description("cols=12"),
                n(
                    "showcase/dashboard/activity-progress",
                    Role::Progress,
                    "Quarterly goal",
                )
                .value("72"),
            ]),
        ]);

    let lower = n("showcase/dashboard/lower", Role::Grid, "Activity & tasks")
        .description("cols=2 gap=16")
        .children(vec![
            n(
                "showcase/dashboard/timeline-card",
                Role::Card,
                "Recent activity",
            )
            .children(vec![n(
                "showcase/dashboard/timeline",
                Role::Timeline,
                "Activity",
            )
            .children(vec![
                n(
                    "showcase/dashboard/tl-1",
                    Role::Text,
                    "Ada deployed the billing service",
                ),
                n(
                    "showcase/dashboard/tl-2",
                    Role::Text,
                    "Grace closed 4 support tickets",
                ),
                n(
                    "showcase/dashboard/tl-3",
                    Role::Text,
                    "Alan merged the design-system update",
                ),
                n(
                    "showcase/dashboard/tl-4",
                    Role::Text,
                    "Katherine published the weekly report",
                ),
            ])]),
            n("showcase/dashboard/tasks-card", Role::Card, "Open tasks").children(vec![
                n("showcase/dashboard/tasks-list", Role::List, "Tasks").children(vec![
                    n(
                        "showcase/dashboard/task-1",
                        Role::ListItem,
                        "Design review notes",
                    )
                    .description("High priority · due today"),
                    n(
                        "showcase/dashboard/task-2",
                        Role::ListItem,
                        "Ship component gallery",
                    )
                    .description("Normal · due Friday"),
                    n(
                        "showcase/dashboard/task-3",
                        Role::ListItem,
                        "Write announcement",
                    )
                    .description("Low · next sprint"),
                ]),
                n(
                    "showcase/dashboard/tasks-actions",
                    Role::Row,
                    "Task actions",
                )
                .children(vec![
                    button("showcase/dashboard/tasks-new", "New task", "default"),
                    button("showcase/dashboard/tasks-view", "View all", "outline"),
                ]),
            ]),
        ]);

    page(
        "showcase/dashboard",
        "Northstar · Dashboard",
        "Overview",
        vec![
            n("showcase/dashboard/heading", Role::Heading, "Overview"),
            tabs(
                "showcase/dashboard/tabs",
                &[
                    ("overview", "Overview", true),
                    ("activity", "Activity", false),
                    ("reports", "Reports", false),
                ],
            ),
            stats,
            charts,
            lower,
        ],
    )
}

/// Account settings: profile form, preferences, toggles and a danger zone.
pub fn settings_tree() -> SemanticTree {
    let profile = n("showcase/settings/profile", Role::Card, "Profile").children(vec![
        n(
            "showcase/settings/profile-copy",
            Role::Text,
            "Manage how your name and contact details appear across the workspace.",
        ),
        n("showcase/settings/profile-form", Role::Form, "Profile form").children(vec![
            form_field(
                "showcase/settings/field-name",
                "Display name",
                "Shown to teammates",
                n("showcase/settings/name", Role::TextInput, "Name")
                    .value("Ada Lovelace")
                    .action(Action::SetText),
            ),
            form_field(
                "showcase/settings/field-email",
                "Email",
                "Used for notifications",
                n("showcase/settings/email", Role::TextInput, "Email")
                    .value("ada@northstar.dev")
                    .required(true)
                    .action(Action::SetText),
            ),
            form_field(
                "showcase/settings/field-role",
                "Role",
                "Options: Owner, Admin, Member",
                n("showcase/settings/role", Role::Combobox, "Role")
                    .value("Owner")
                    .description("Options: Owner, Admin, Member"),
            ),
            form_field(
                "showcase/settings/field-bio",
                "Bio",
                "A short introduction",
                n("showcase/settings/bio", Role::Textarea, "Bio")
                    .value("Building tools that make interfaces easier to ship.")
                    .action(Action::SetText),
            ),
        ]),
        n(
            "showcase/settings/profile-actions",
            Role::Row,
            "Profile actions",
        )
        .children(vec![
            button("showcase/settings/save", "Save changes", "default"),
            button("showcase/settings/cancel", "Cancel", "outline"),
        ]),
    ]);

    let preferences = n("showcase/settings/preferences", Role::Card, "Preferences").children(vec![
        n(
            "showcase/settings/public-profile",
            Role::Switch,
            "Public profile",
        )
        .description("Allow teammates to find you")
        .checked(true)
        .action(Action::Click),
        n(
            "showcase/settings/weekly-digest",
            Role::Switch,
            "Weekly digest",
        )
        .description("Summary every Monday morning")
        .checked(false)
        .action(Action::Click),
        n(
            "showcase/settings/email-notify",
            Role::Checkbox,
            "Email notifications",
        )
        .description("Mentions and assignments")
        .checked(true)
        .action(Action::Click),
        n(
            "showcase/settings/push-notify",
            Role::Checkbox,
            "Push notifications",
        )
        .description("Desktop alerts for direct messages")
        .checked(false)
        .action(Action::Click),
        n("showcase/settings/theme-radio", Role::List, "Theme").children(vec![
            n("showcase/settings/theme-light", Role::Radio, "Light").checked(true),
            n("showcase/settings/theme-dark", Role::Radio, "Dark").checked(false),
            n("showcase/settings/theme-system", Role::Radio, "System").checked(false),
        ]),
        n(
            "showcase/settings/sidebar-width",
            Role::Slider,
            "Sidebar width",
        )
        .value("280")
        .description("min=200 max=360 step=10 suffix=px"),
    ]);

    let notifications = n(
        "showcase/settings/notifications",
        Role::Card,
        "Notification channels",
    )
    .description("wide")
    .children(vec![
        n("showcase/settings/notify-row", Role::Grid, "Channels")
            .description("cols=3 gap=16")
            .children(vec![
                n("showcase/settings/channel-email", Role::Checkbox, "Email").checked(true),
                n("showcase/settings/channel-slack", Role::Checkbox, "Slack").checked(true),
                n("showcase/settings/channel-sms", Role::Checkbox, "SMS").checked(false),
            ]),
        n(
            "showcase/settings/notify-banner",
            Role::Banner,
            "All changes are synced",
        )
        .variant("info")
        .value("Preferences are applied to every device in this workspace."),
    ]);

    let danger = n("showcase/settings/danger", Role::Card, "Danger zone")
        .description("wide")
        .children(vec![
            n(
                "showcase/settings/danger-copy",
                Role::Text,
                "Deleting this workspace removes all projects, tasks and member access.",
            ),
            n("showcase/settings/danger-row", Role::Row, "Danger actions").children(vec![
                button("showcase/settings/export", "Export data", "outline"),
                button(
                    "showcase/settings/delete",
                    "Delete workspace",
                    "destructive",
                ),
            ]),
        ]);

    page(
        "showcase/settings",
        "Northstar · Settings",
        "Settings",
        vec![
            n("showcase/settings/heading", Role::Heading, "Settings"),
            tabs(
                "showcase/settings/tabs",
                &[
                    ("profile", "Profile", true),
                    ("account", "Account", false),
                    ("billing", "Billing", false),
                    ("team", "Team", false),
                ],
            ),
            n(
                "showcase/settings/profile-grid",
                Role::Grid,
                "Profile and preferences",
            )
            .description("cols=2 gap=16")
            .children(vec![profile, preferences]),
            notifications,
            danger,
        ],
    )
}

/// Task table: toolbar, filters, selectable rows, priority badges and pagination.
pub fn tasks_tree() -> SemanticTree {
    let toolbar = n("showcase/tasks/toolbar", Role::Toolbar, "Tasks toolbar").children(vec![
        button("showcase/tasks/toolbar-new", "New task", "default"),
        button("showcase/tasks/toolbar-export", "Export", "outline"),
        n(
            "showcase/tasks/toolbar-filter",
            Role::Combobox,
            "Filter: Status",
        )
        .value("All")
        .description("Options: All, Open, Done"),
    ]);

    let header = |id: &str, label: &str| n(id, Role::ColumnHeader, label);
    let row = |id: &str, done: bool, title: &str, priority: &str, due: &str| {
        n(id, Role::Row, "").children(vec![
            n(&format!("{id}/done"), Role::Checkbox, "Done")
                .checked(done)
                .action(Action::Click),
            n(&format!("{id}/title"), Role::Cell, "Task")
                .value(title)
                .action(Action::SetText),
            n(&format!("{id}/priority"), Role::Combobox, "Priority")
                .value(priority)
                .description("Options: Low, Normal, High"),
            n(&format!("{id}/due"), Role::Cell, "Due").value(due),
            button(&format!("{id}/edit"), "Edit", "outline"),
        ])
    };

    let table = n("showcase/tasks/table", Role::Table, "Tasks")
        .description("dense")
        .children(vec![
            header("showcase/tasks/table/header/done", "Done"),
            n(
                "showcase/tasks/table/header/title",
                Role::ColumnHeader,
                "Task",
            )
            .value("asc")
            .action(Action::Click),
            n(
                "showcase/tasks/table/header/priority",
                Role::ColumnHeader,
                "Priority",
            )
            .action(Action::Click),
            n("showcase/tasks/table/header/due", Role::ColumnHeader, "Due").action(Action::Click),
            header("showcase/tasks/table/header/actions", "Actions"),
            row(
                "showcase/tasks/table/row/1",
                true,
                "Design review notes",
                "High",
                "2026-12-28",
            ),
            row(
                "showcase/tasks/table/row/2",
                false,
                "Ship component gallery",
                "Normal",
                "2027-01-04",
            ),
            row(
                "showcase/tasks/table/row/3",
                false,
                "Write announcement",
                "Low",
                "2027-01-08",
            ),
            row(
                "showcase/tasks/table/row/4",
                false,
                "Audit dark theme contrast",
                "Normal",
                "2027-01-12",
            ),
        ]);

    page(
        "showcase/tasks",
        "Northstar · Tasks",
        "Tasks",
        vec![
            n("showcase/tasks/heading", Role::Heading, "Tasks"),
            toolbar,
            table,
        ],
    )
}

/// AI assistant: conversation list, rich message thread, attachments and composer.
pub fn assistant_tree() -> SemanticTree {
    let conversations = n(
        "showcase/assistant/conversations",
        Role::Card,
        "Conversations",
    )
    .children(vec![
        n(
            "showcase/assistant/conversation-list",
            Role::List,
            "Recent conversations",
        )
        .children(vec![
            n(
                "showcase/assistant/conv-1",
                Role::ListItem,
                "Refactor billing page",
            )
            .description("Active now · 12 messages")
            .selected(true),
            n(
                "showcase/assistant/conv-2",
                Role::ListItem,
                "Draft launch checklist",
            )
            .description("Yesterday · 8 messages"),
            n(
                "showcase/assistant/conv-3",
                Role::ListItem,
                "Explain the theme pipeline",
            )
            .description("Monday · 5 messages"),
            n(
                "showcase/assistant/conv-4",
                Role::ListItem,
                "Generate empty states",
            )
            .description("Last week · 3 messages"),
        ]),
        button("showcase/assistant/new-chat", "New conversation", "outline"),
    ]);

    let thread = n("showcase/assistant/thread", Role::Card, "Thread")
        .children(vec![
            n("showcase/assistant/thread-head", Role::Row, "Thread header").children(vec![
                n("showcase/assistant/thread-title", Role::Heading, "Refactor billing page"),
                n("showcase/assistant/thread-badge", Role::Badge, "Shipped").variant("secondary"),
            ]),
            n("showcase/assistant/message-user", Role::RichText, "").value(
                "Can you outline the **billing page** refactor?\n\n- Keep the existing routes\n- Move cards to shared components\n- Add tests for the empty state",
            ),
            n("showcase/assistant/message-assistant", Role::RichText, "").value(
                "### Plan\n\n1. Extract `BillingSummary` and `InvoiceTable`\n2. Replace ad-hoc spacing with theme tokens\n3. Add a story for the empty state\n\n```rust\nlet plan = resolve_styles(&tree, &theme);\n```",
            ),
            n("showcase/assistant/code", Role::CodeViewer, "Patch")
                .description("diff lang=rust")
                .value("+let summary = BillingSummary::from(&invoice);\n-let legacy = old_summary(&invoice);"),
            n("showcase/assistant/thread-actions", Role::Row, "Message actions").children(vec![
                button("showcase/assistant/copy", "Copy", "outline"),
                button("showcase/assistant/retry", "Regenerate", "ghost"),
                icon_button("showcase/assistant/more", "More actions", "more", Some("More actions")),
            ]),
        ]);

    let attachments =
        n("showcase/assistant/attachments", Role::Card, "Attachments").children(vec![
            n("showcase/assistant/upload", Role::Upload, "Drop files here")
                .description("PNG, PDF or CSV up to 10 MB")
                .child(button(
                    "showcase/assistant/browse",
                    "Browse files",
                    "outline",
                )),
            n("showcase/assistant/tags", Role::TagInput, "Labels")
                .value("billing, refactor")
                .description("Add label"),
        ]);

    let composer = n("showcase/assistant/composer", Role::Card, "Ask a question").children(vec![
        n("showcase/assistant/prompt", Role::Textarea, "Message")
            .value("Add a test for the empty state...")
            .description("Write a follow-up")
            .action(Action::SetText),
        n(
            "showcase/assistant/composer-actions",
            Role::Row,
            "Composer actions",
        )
        .children(vec![
            n("showcase/assistant/model", Role::Combobox, "Model")
                .value("Claude")
                .description("Options: Claude, GPT, Local"),
            n("showcase/assistant/composer-spacer", Role::Spacer, ""),
            button("showcase/assistant/stop", "Stop", "outline"),
            button("showcase/assistant/send", "Send message", "default"),
        ]),
    ]);

    page(
        "showcase/assistant",
        "Northstar · AI Assistant",
        "AI Assistant",
        vec![
            n("showcase/assistant/heading", Role::Heading, "AI Assistant"),
            n(
                "showcase/assistant/status",
                Role::Banner,
                "Session connected",
            )
            .variant("info")
            .value("12 messages · streaming enabled · model Claude"),
            n(
                "showcase/assistant/top",
                Role::Grid,
                "Conversation workspace",
            )
            .description("cols=2 gap=16")
            .children(vec![conversations, thread]),
            n(
                "showcase/assistant/bottom",
                Role::Grid,
                "Composer workspace",
            )
            .description("cols=2 gap=16")
            .children(vec![attachments, composer]),
        ],
    )
}

/// All showcase pages in display order: `(file_stem, title, semantic tree)`.
pub fn pages() -> Vec<(&'static str, &'static str, SemanticTree)> {
    vec![
        ("dashboard", "Northstar Dashboard", dashboard_tree()),
        ("settings", "Account Settings", settings_tree()),
        ("tasks", "Task Table", tasks_tree()),
        ("assistant", "AI Assistant", assistant_tree()),
    ]
}
