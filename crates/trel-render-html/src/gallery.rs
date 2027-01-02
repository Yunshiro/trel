//! Built-in semantic trees for the component gallery and Tasks preview variants.

use trel_core::{Action, Node, Role, SemanticTree};

fn n(id: &str, role: Role, label: &str) -> Node {
    Node::new(id, role, label)
}

fn icon_button(
    id: &str,
    label: &str,
    icon: &str,
    description: &str,
    tooltip: Option<&str>,
) -> Node {
    let mut node = n(id, Role::IconButton, label)
        .value(icon)
        .description(description);
    if let Some(text) = tooltip {
        node = node.child(n(&format!("{id}/tooltip"), Role::Tooltip, text));
    }
    node
}

/// Canonical component docs entries showcased by the parity gallery section.
///
/// Mirrors the 67 component/composition entries captured 2026-12-31.
pub const COMPONENT_PARITY_ENTRIES: [&str; 67] = [
    // WP2: basic controls and form components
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
    // WP3: display, feedback and data components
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
    // WP4: navigation and layout components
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
    // WP5: overlays, menus and feedback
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
    // WP6: AI/chat and composite patterns
    "attachment",
    "bubble",
    "marker",
    "message",
    "message-scroller",
    "questionnaire",
    "trace",
];

fn component_entry(name: &str, role: Role, label: &str) -> Node {
    n(&format!("gallery/component/{name}"), role, label)
}

/// Component parity section: one composition node per docs entry, using the primary
/// mapped Trel role plus representative variants, sizes and states.
fn component_parity_section() -> Node {
    let entries = vec![
        component_entry("button", Role::Button, "Button")
            .variant("default")
            .size("md"),
        component_entry("button-group", Role::Row, "Button group").children(vec![
            n(
                "gallery/component/button-group/cancel",
                Role::Button,
                "Cancel",
            )
            .variant("outline"),
            n("gallery/component/button-group/save", Role::Button, "Save").variant("default"),
        ]),
        component_entry("input", Role::TextInput, "Input")
            .value("Placeholder")
            .size("md"),
        component_entry("textarea", Role::Textarea, "Textarea")
            .value("Write a message…")
            .size("md"),
        component_entry("input-group", Role::Stack, "Input group").children(vec![
            n(
                "gallery/component/input-group/input",
                Role::TextInput,
                "Search",
            )
            .value("Query"),
            n(
                "gallery/component/input-group/icon",
                Role::IconButton,
                "Search",
            )
            .value("search"),
        ]),
        component_entry("input-otp", Role::OtpInput, "Verification code").value("123"),
        component_entry("label", Role::Text, "Label"),
        component_entry("field", Role::FormField, "Field")
            .description("Shown to teammates")
            .child(
                n("gallery/component/field/input", Role::TextInput, "Email")
                    .value("ada@example.com"),
            ),
        component_entry("checkbox", Role::Checkbox, "Checkbox").checked(true),
        component_entry("radio-group", Role::List, "Radio group").children(vec![
            n("gallery/component/radio-group/a", Role::Radio, "Option A").checked(true),
            n("gallery/component/radio-group/b", Role::Radio, "Option B").checked(false),
        ]),
        component_entry("switch", Role::Switch, "Switch").checked(true),
        component_entry("slider", Role::Slider, "Slider")
            .value("40")
            .description("min=0 max=100 step=5 suffix=%"),
        component_entry("select", Role::Combobox, "Select")
            .value("Option A")
            .description("Options: Option A, Option B"),
        component_entry("native-select", Role::Combobox, "Native select")
            .value("One")
            .description("Options: One, Two"),
        component_entry("combobox", Role::Combobox, "Combobox")
            .value("Alpha")
            .description("Options: Alpha, Beta"),
        component_entry("calendar", Role::Calendar, "Calendar").value("2026-12-25"),
        component_entry("date-picker", Role::DatePicker, "Date picker").value("2026-12-25"),
        component_entry("command", Role::CommandPalette, "Command palette")
            .description("Type a command…")
            .children(vec![
                n(
                    "gallery/component/command/create",
                    Role::Button,
                    "Create task",
                )
                .description("⌘N"),
                n(
                    "gallery/component/command/export",
                    Role::Button,
                    "Export CSV",
                )
                .description("⌘E"),
            ]),
        component_entry("toggle", Role::Button, "Toggle")
            .variant("outline")
            .size("sm"),
        component_entry("toggle-group", Role::SegmentedButton, "Toggle group").children(vec![
            n("gallery/component/toggle-group/list", Role::Button, "List").selected(true),
            n(
                "gallery/component/toggle-group/board",
                Role::Button,
                "Board",
            )
            .selected(false),
        ]),
        component_entry("badge", Role::Badge, "Badge")
            .variant("secondary")
            .size("sm"),
        component_entry("avatar", Role::Avatar, "Avatar").size("sm"),
        component_entry("alert", Role::Banner, "Alert").value("Build completed successfully."),
        component_entry("card", Role::Card, "Card")
            .variant("outlined")
            .child(n(
                "gallery/component/card/content",
                Role::Text,
                "Card content",
            )),
        component_entry("separator", Role::Separator, ""),
        component_entry("skeleton", Role::Skeleton, "Skeleton")
            .description("title")
            .value("46%"),
        component_entry("spinner", Role::Spinner, "Loading"),
        component_entry("progress", Role::Progress, "Progress").value("60"),
        component_entry("empty", Role::Empty, "No results")
            .description("Nothing to show yet.")
            .child(n("gallery/component/empty/action", Role::Button, "Create")),
        component_entry("kbd", Role::Tag, "⌘K")
            .variant("outline")
            .size("sm"),
        component_entry("item", Role::ListItem, "List item"),
        component_entry("table", Role::Table, "Table").children(vec![
            n("gallery/component/table/header", Role::ColumnHeader, "Name"),
            n("gallery/component/table/row", Role::Row, "Row")
                .child(n("gallery/component/table/cell", Role::Cell, "Name").value("Alpha")),
        ]),
        component_entry("data-table", Role::Table, "Data table").children(vec![
            n(
                "gallery/component/data-table/header",
                Role::ColumnHeader,
                "Name",
            ),
            n("gallery/component/data-table/row", Role::Row, "Row")
                .child(n("gallery/component/data-table/cell", Role::Cell, "Name").value("Alpha")),
        ]),
        component_entry("chart", Role::Chart, "Chart").value("4,8,6,12"),
        component_entry("carousel", Role::Carousel, "Carousel")
            .value("0")
            .child(n("gallery/component/carousel/slide", Role::Text, "Slide")),
        component_entry("code-block", Role::CodeViewer, "Code block")
            .description("lang=rust")
            .value("fn main() {\n    println!(\"hello\");\n}"),
        component_entry("typography", Role::Heading, "Typography").child(n(
            "gallery/component/typography/body",
            Role::Text,
            "Lead paragraph",
        )),
        component_entry("direction", Role::Stack, "RTL direction").child(n(
            "gallery/component/direction/text",
            Role::Text,
            "مرحبا",
        )),
        component_entry("aspect-ratio", Role::Positioned, "Aspect ratio 16:9").child(n(
            "gallery/component/aspect-ratio/media",
            Role::Text,
            "Media",
        )),
        component_entry("accordion", Role::ExpansionTile, "Accordion")
            .expanded(true)
            .child(n(
                "gallery/component/accordion/body",
                Role::Text,
                "Accordion content",
            )),
        component_entry("collapsible", Role::ExpansionTile, "Collapsible")
            .expanded(false)
            .child(n(
                "gallery/component/collapsible/body",
                Role::Text,
                "Collapsible content",
            )),
        component_entry("tabs", Role::TabList, "Tabs").children(vec![
            n("gallery/component/tabs/overview", Role::Tab, "Overview").selected(true),
            n("gallery/component/tabs/activity", Role::Tab, "Activity"),
            n("gallery/component/tabs/disabled", Role::Tab, "Disabled").enabled(false),
        ]),
        component_entry("breadcrumb", Role::Breadcrumb, "Breadcrumb").children(vec![
            n(
                "gallery/component/breadcrumb/workspace",
                Role::Button,
                "Workspace",
            ),
            n("gallery/component/breadcrumb/current", Role::Text, "Tasks"),
        ]),
        component_entry("navigation-menu", Role::NavigationBar, "Navigation menu").children(vec![
            n(
                "gallery/component/navigation-menu/home",
                Role::Button,
                "Home",
            ),
            n(
                "gallery/component/navigation-menu/docs",
                Role::Button,
                "Docs",
            ),
        ]),
        component_entry("menubar", Role::NavigationBar, "Menubar").children(vec![
            n("gallery/component/menubar/file", Role::Button, "File"),
            n("gallery/component/menubar/edit", Role::Button, "Edit"),
        ]),
        component_entry("pagination", Role::Pagination, "Pagination")
            .value("2")
            .description("pages=5"),
        component_entry("sidebar", Role::NavigationDrawer, "Sidebar").children(vec![
            n(
                "gallery/component/sidebar/overview",
                Role::Button,
                "Overview",
            ),
            n(
                "gallery/component/sidebar/settings",
                Role::Button,
                "Settings",
            ),
        ]),
        component_entry("resizable", Role::Row, "Resizable").children(vec![
            n("gallery/component/resizable/sidebar", Role::Text, "Sidebar"),
            n("gallery/component/resizable/separator", Role::Separator, ""),
            n("gallery/component/resizable/content", Role::Text, "Content"),
        ]),
        component_entry("scroll-area", Role::Scroll, "Scroll area")
            .description("max-h=96")
            .children(vec![
                n("gallery/component/scroll-area/one", Role::Tag, "First item"),
                n(
                    "gallery/component/scroll-area/two",
                    Role::Tag,
                    "Second item",
                ),
            ]),
        component_entry("dialog", Role::Dialog, "Dialog").child(n(
            "gallery/component/dialog/body",
            Role::Text,
            "Dialog content",
        )),
        component_entry("alert-dialog", Role::ConfirmDialog, "Alert dialog").children(vec![
            n(
                "gallery/component/alert-dialog/cancel",
                Role::Button,
                "Cancel",
            ),
            n(
                "gallery/component/alert-dialog/continue",
                Role::Button,
                "Continue",
            ),
        ]),
        component_entry("sheet", Role::BottomSheet, "Sheet").child(n(
            "gallery/component/sheet/body",
            Role::Text,
            "Sheet content",
        )),
        component_entry("drawer", Role::Drawer, "Drawer").child(n(
            "gallery/component/drawer/body",
            Role::Text,
            "Drawer content",
        )),
        component_entry("popover", Role::Popover, "Popover")
            .description("Anchored panel for secondary details."),
        component_entry("hover-card", Role::HoverCard, "Hover card")
            .description("Rich preview on hover or focus."),
        component_entry("dropdown-menu", Role::PopupMenu, "Dropdown menu").children(vec![
            n("gallery/component/dropdown-menu/edit", Role::Button, "Edit"),
            n(
                "gallery/component/dropdown-menu/delete",
                Role::Button,
                "Delete",
            ),
        ]),
        component_entry("context-menu", Role::ContextMenu, "Context menu").children(vec![
            n("gallery/component/context-menu/copy", Role::Button, "Copy"),
            n(
                "gallery/component/context-menu/paste",
                Role::Button,
                "Paste",
            ),
        ]),
        component_entry("tooltip", Role::Tooltip, "Tooltip"),
        component_entry("toast", Role::Toast, "Toast"),
        component_entry("sonner", Role::Toast, "Sonner toast"),
        component_entry("attachment", Role::Upload, "Attachment")
            .description("PNG or PDF up to 10 MB")
            .child(n(
                "gallery/component/attachment/browse",
                Role::Button,
                "Browse files",
            )),
        component_entry("bubble", Role::Text, "Can you summarize the changes?"),
        component_entry("marker", Role::Timeline, "Marker").child(n(
            "gallery/component/marker/today",
            Role::Text,
            "Today",
        )),
        component_entry("message", Role::Row, "Message").children(vec![
            n(
                "gallery/component/message/avatar",
                Role::Avatar,
                "Ada Lovelace",
            )
            .description("sm"),
            n("gallery/component/message/body", Role::RichText, "").value("Hello **world**"),
        ]),
        component_entry("message-scroller", Role::Scroll, "Message scroller")
            .description("max-h=96")
            .children(vec![
                n(
                    "gallery/component/message-scroller/one",
                    Role::Text,
                    "First message",
                ),
                n(
                    "gallery/component/message-scroller/two",
                    Role::Text,
                    "Second message",
                ),
            ]),
        component_entry("questionnaire", Role::Form, "Questionnaire").child(
            n(
                "gallery/component/questionnaire/field",
                Role::FormField,
                "Question",
            )
            .description("Choose one")
            .child(
                n(
                    "gallery/component/questionnaire/radio",
                    Role::Radio,
                    "Option A",
                )
                .checked(true),
            ),
        ),
        component_entry("trace", Role::Timeline, "Trace").children(vec![
            n("gallery/component/trace/step", Role::Text, "Step 1"),
            n("gallery/component/trace/code", Role::CodeViewer, "Code")
                .description("lang=rust")
                .value("let ok = true;"),
        ]),
    ];
    debug_assert_eq!(entries.len(), COMPONENT_PARITY_ENTRIES.len());
    n("gallery/component", Role::Card, "component parity (67)")
        .description("wide")
        .children(entries)
}

pub fn gallery_tree() -> SemanticTree {
    let buttons = n("gallery/buttons", Role::Card, "Buttons")
        .description("wide")
        .child(
            n("gallery/buttons/row", Role::Row, "Button variants").children(vec![
                n("gallery/buttons/primary", Role::Button, "Create task").action(Action::Click),
                n("gallery/buttons/secondary", Role::Button, "Complete tasks")
                    .action(Action::Click),
                n("gallery/buttons/disabled", Role::Button, "Delete tasks")
                    .action(Action::Click)
                    .enabled(false),
                n("gallery/buttons/loading", Role::Button, "Saving changes")
                    .action(Action::Click)
                    .busy(true),
                n("gallery/buttons/small", Role::Button, "Edit task")
                    .action(Action::Click)
                    .description("small"),
            ]),
        );

    let inputs = n("gallery/inputs", Role::Card, "Inputs & selects")
        .description("wide")
        .children(vec![
            n("gallery/inputs/row1", Role::Row, "Inputs").children(vec![
                n("gallery/inputs/title", Role::TextInput, "Title")
                    .value("Ship the component set")
                    .required(true)
                    .description("Up to 80 characters"),
                n("gallery/inputs/priority", Role::Combobox, "Priority")
                    .value("High")
                    .description("Options: Low, Normal, High"),
            ]),
            n("gallery/inputs/description", Role::Textarea, "Description")
                .value("Hover, focus and disabled states come straight from the semantic node state, then get painted with the Geist Light tokens.")
                .description("Markdown supported"),
            n("gallery/inputs/row2", Role::Row, "Inputs").children(vec![
                n("gallery/inputs/email", Role::TextInput, "Work email")
                    .value("ada@")
                    .required(true)
                    .description("name@company.com")
                    .invalid(Some("Enter a valid email address".into())),
                n("gallery/inputs/due", Role::TextInput, "Due date")
                    .value("2026-12-25")
                    .description("YYYY-MM-DD"),
                n("gallery/inputs/locked", Role::TextInput, "Workspace id")
                    .value("ws_8f3a21")
                    .enabled(false),
            ]),
            n("gallery/inputs/row3", Role::Row, "Advanced inputs").children(vec![
                n("gallery/inputs/token", Role::TextInput, "API token")
                    .value("trel_live_8f3a21")
                    .description("password clear mono"),
                n("gallery/inputs/limit", Role::TextInput, "Limit")
                    .value("12")
                    .description("counter maxlength=20 prefix=# suffix=tasks"),
            ]),
        ]);

    let selection = n("gallery/selection", Role::Card, "Selection controls").children(vec![
        n("gallery/selection/stack", Role::List, "Selection").children(vec![
            n(
                "gallery/selection/notify",
                Role::Checkbox,
                "Email notifications",
            )
            .checked(true)
            .description("Get a digest when tasks change."),
            n("gallery/selection/pinned", Role::Checkbox, "Pin to top").checked(false),
            n("gallery/selection/compact", Role::Switch, "Compact density")
                .checked(true)
                .description("32px control height on desktop."),
            n("gallery/selection/motion", Role::Switch, "Reduce motion").checked(false),
            n("gallery/selection/locked", Role::Switch, "Locked workspace")
                .checked(true)
                .enabled(false),
        ]),
        n("gallery/selection/sep", Role::Separator, ""),
        n(
            "gallery/selection/radio-heading",
            Role::Heading,
            "Default priority",
        ),
        n(
            "gallery/selection/radios",
            Role::List,
            "Default priority options",
        )
        .children(vec![
            n("gallery/selection/radio-low", Role::Radio, "Low").checked(false),
            n("gallery/selection/radio-normal", Role::Radio, "Normal")
                .checked(true)
                .description("Default for new tasks"),
            n("gallery/selection/radio-high", Role::Radio, "High").checked(false),
        ]),
    ]);

    let tags = n("gallery/tags", Role::Card, "Tags & avatars").children(vec![
        n("gallery/tags/row", Role::Row, "Tags").children(vec![
            n("gallery/tags/all", Role::Tag, "All").selected(true),
            n("gallery/tags/open", Role::Tag, "Open"),
            n("gallery/tags/high", Role::Tag, "High").description("ink"),
            n("gallery/tags/normal", Role::Tag, "Normal").description("slate"),
            n("gallery/tags/low", Role::Tag, "Low").description("low"),
            n("gallery/tags/live", Role::Tag, "Live").description("live"),
        ]),
        n("gallery/tags/sep", Role::Separator, ""),
        n("gallery/tags/avatars", Role::Row, "Avatars").children(vec![
            n("gallery/tags/a1", Role::Avatar, "Ada Lovelace").description("sm"),
            n("gallery/tags/a2", Role::Avatar, "Grace Hopper"),
            n("gallery/tags/a3", Role::Avatar, "Alan Turing").description("lg"),
            n("gallery/tags/a4", Role::Avatar, "Katherine Johnson").description("sm"),
        ]),
    ]);

    let progress = n("gallery/progress", Role::Card, "Progress").children(vec![
        n("gallery/progress/build", Role::Progress, "Build pipeline").value("42"),
        n("gallery/progress/design", Role::Progress, "Design tokens").value("76"),
        n("gallery/progress/done", Role::Progress, "Migration").value("100"),
        n("gallery/progress/sync", Role::Progress, "Syncing workspace"),
    ]);

    let loading = n("gallery/loading", Role::Card, "Loading").children(vec![
        n("gallery/loading/spinners", Role::Row, "Spinners").children(vec![
            n("gallery/loading/sp-sm", Role::Spinner, "Loading").description("sm"),
            n("gallery/loading/sp-md", Role::Spinner, "Loading"),
            n("gallery/loading/sp-lg", Role::Spinner, "Loading").description("lg"),
            n("gallery/loading/sp-text", Role::Text, "Loading activity…"),
        ]),
        n("gallery/loading/skeleton", Role::List, "Skeleton").children(vec![
            n("gallery/loading/sk-circle", Role::Skeleton, "Avatar").description("circle"),
            n("gallery/loading/sk-title", Role::Skeleton, "Title")
                .description("title")
                .value("46%"),
            n("gallery/loading/sk-line1", Role::Skeleton, "Line").value("86%"),
            n("gallery/loading/sk-line2", Role::Skeleton, "Line").value("64%"),
            n("gallery/loading/sk-pill", Role::Skeleton, "Pill")
                .description("pill")
                .value("96px"),
        ]),
    ]);

    let tabs = n("gallery/tabs", Role::Card, "Tabs").children(vec![
        n("gallery/tabs/list", Role::TabList, "Workspace sections").children(vec![
            n("gallery/tabs/overview", Role::Tab, "Overview").selected(true),
            n("gallery/tabs/activity", Role::Tab, "Activity"),
            n("gallery/tabs/settings", Role::Tab, "Settings"),
            n("gallery/tabs/billing", Role::Tab, "Billing").enabled(false),
        ]),
        n(
            "gallery/tabs/text",
            Role::Text,
            "Overview — one semantic tree drives the layout, the accessibility nodes and every HTML preview.",
        ),
    ]);

    let feedback = n("gallery/feedback", Role::Card, "Feedback").children(vec![
        n(
            "gallery/feedback/light",
            Role::Banner,
            "Semantic snapshot updated",
        )
        .value("3 nodes changed · run `trel trace --last 5` to inspect the event log."),
        n(
            "gallery/feedback/inverse",
            Role::Banner,
            "Syncing to workspace",
        )
        .description("inverse")
        .busy(true)
        .value("Timer effects run on the virtual clock — call `trel wait` to advance it."),
    ]);

    let icons = n("gallery/icons", Role::Card, "Icon buttons & tooltips").children(vec![
        n("gallery/icons/row", Role::Row, "Icon buttons").children(vec![
            icon_button(
                "gallery/icons/add",
                "Create task",
                "plus",
                "primary",
                Some("Create task"),
            ),
            icon_button(
                "gallery/icons/search",
                "Search",
                "search",
                "",
                Some("Search · ⌘K"),
            ),
            icon_button(
                "gallery/icons/filter",
                "Filter",
                "filter",
                "",
                Some("Filter tasks"),
            ),
            icon_button(
                "gallery/icons/trash",
                "Delete",
                "trash",
                "ghost",
                Some("Delete selected"),
            ),
            n("gallery/icons/more", Role::IconButton, "More actions")
                .value("more")
                .description("ghost"),
            n("gallery/icons/refresh", Role::IconButton, "Refresh")
                .value("refresh")
                .busy(true),
            n("gallery/icons/locked", Role::IconButton, "Locked action")
                .value("check")
                .enabled(false),
        ]),
        n("gallery/icons/sep", Role::Separator, ""),
        n("gallery/icons/tooltips", Role::Row, "Tooltips").children(vec![
            n(
                "gallery/icons/tip-top",
                Role::Tooltip,
                "Runs on the virtual clock",
            ),
            n(
                "gallery/icons/tip-bottom",
                Role::Tooltip,
                "Click to dismiss",
            )
            .description("bottom"),
            n(
                "gallery/icons/tip-right",
                Role::Tooltip,
                "Hover a button to preview",
            )
            .description("right"),
        ]),
    ]);

    let scroll_empty = n("gallery/scroll", Role::Card, "Scrollbars & empty state").children(vec![
        n("gallery/scroll/row", Role::Row, "Scrollbars").children(vec![
            n("gallery/scroll/v1", Role::Scrollbar, "Vertical scroll top").value("0.0"),
            n(
                "gallery/scroll/v2",
                Role::Scrollbar,
                "Vertical scroll middle",
            )
            .value("0.5"),
            n(
                "gallery/scroll/v3",
                Role::Scrollbar,
                "Vertical scroll bottom",
            )
            .value("1.0"),
        ]),
        n("gallery/scroll/h", Role::Scrollbar, "Horizontal scroll")
            .description("horizontal")
            .value("0.35"),
        n("gallery/scroll/empty", Role::Empty, "No tasks yet")
            .description(
                "Create your first task and it will show up here with its priority and due date.",
            )
            .child(
                n("gallery/scroll/empty-action", Role::Button, "Create task").action(Action::Click),
            ),
    ]);

    let layout = n("gallery/layout", Role::Card, "Layout primitives")
        .description("wide")
        .children(vec![
            n("gallery/layout/grid", Role::Grid, "Layout grid")
                .description("cols=3 gap=12")
                .children(vec![
                    n("gallery/layout/stack", Role::Stack, "Avatar with status")
                        .description("center")
                        .child(
                            n("gallery/layout/stack-avatar", Role::Avatar, "Ada Lovelace")
                                .description("lg"),
                        )
                        .child(
                            n("gallery/layout/stack-pos", Role::Positioned, "")
                                .description("bottom-right")
                                .child(
                                    n("gallery/layout/stack-badge", Role::Badge, "Online")
                                        .description("dot accent"),
                                ),
                        ),
                    n("gallery/layout/padded", Role::Padding, "Padding")
                        .description("p=8 px=14")
                        .child(
                            n("gallery/layout/padded-banner", Role::Banner, "Padding")
                                .value("8 / 14 px insets keep children composable."),
                        ),
                    n("gallery/layout/scroll", Role::Scroll, "Scrollable list")
                        .description("max-h=96")
                        .children(vec![
                            n("gallery/layout/scroll-1", Role::Tag, "First item"),
                            n("gallery/layout/scroll-2", Role::Tag, "Second item"),
                            n("gallery/layout/scroll-3", Role::Tag, "Third item"),
                            n("gallery/layout/scroll-4", Role::Tag, "Fourth item"),
                            n("gallery/layout/scroll-5", Role::Tag, "Fifth item"),
                        ]),
                ]),
            n("gallery/layout/row", Role::Row, "Row with spacer").children(vec![
                n(
                    "gallery/layout/row-left",
                    Role::Text,
                    "Spacer pushes content right",
                ),
                n("gallery/layout/row-spacer", Role::Spacer, ""),
                n("gallery/layout/row-wrap", Role::Wrap, "Wrap tags")
                    .description("gap=6 end")
                    .children(vec![
                        n("gallery/layout/tag-1", Role::Tag, "Wrap"),
                        n("gallery/layout/tag-2", Role::Tag, "Flow"),
                        n("gallery/layout/tag-3", Role::Tag, "Tags"),
                    ]),
            ]),
        ]);

    let logo_src = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyNDAiIGhlaWdodD0iMTIwIj48cmVjdCB3aWR0aD0iMjQwIiBoZWlnaHQ9IjEyMCIgZmlsbD0iIzE3MTcxNyIvPjx0ZXh0IHg9IjEyMCIgeT0iNjYiIGZvbnQtZmFtaWx5PSJtb25vc3BhY2UiIGZvbnQtc2l6ZT0iMjIiIGZpbGw9IiNmZmZmZmYiIHRleHQtYW5jaG9yPSJtaWRkbGUiIGxldHRlci1zcGFjaW5nPSI2Ij5UUkVMPC90ZXh0Pjwvc3ZnPg==";
    let media = n("gallery/media", Role::Card, "Icons, images & badges")
        .description("wide")
        .children(vec![
            n("gallery/media/icons", Role::Row, "Icons").children(vec![
                n("gallery/media/icon-home", Role::Icon, "Home").value("home"),
                n("gallery/media/icon-user", Role::Icon, "Account").value("user"),
                n("gallery/media/icon-calendar", Role::Icon, "Calendar").value("calendar"),
                n("gallery/media/icon-clock", Role::Icon, "Recent").value("clock"),
                n("gallery/media/icon-star", Role::Icon, "Favorites").value("star"),
                n("gallery/media/icon-info", Role::Icon, "Info")
                    .value("info")
                    .description("muted"),
                n("gallery/media/icon-warning", Role::Icon, "Warning")
                    .value("warning")
                    .description("accent"),
                n("gallery/media/icon-lock", Role::Icon, "Private")
                    .value("lock")
                    .description("lg"),
            ]),
            n("gallery/media/images", Role::Row, "Images").children(vec![
                n("gallery/media/image-logo", Role::Image, "Trel logo")
                    .value(logo_src)
                    .description("rounded"),
                n(
                    "gallery/media/image-circle",
                    Role::Image,
                    "Trel logo circle",
                )
                .value(logo_src)
                .description("circle sm"),
                n(
                    "gallery/media/image-missing",
                    Role::Image,
                    "Missing asset preview",
                ),
            ]),
            n("gallery/media/badges", Role::Row, "Badges").children(vec![
                n("gallery/media/badge-count", Role::Badge, "Unread").value("3"),
                n("gallery/media/badge-new", Role::Badge, "New")
                    .value("New")
                    .description("accent"),
                n("gallery/media/badge-muted", Role::Badge, "Draft").description("muted"),
                n("gallery/media/badge-dot", Role::Badge, "Live").description("dot accent"),
                n("gallery/media/badge-inbox", Role::Badge, "Inbox unread")
                    .value("5")
                    .child(
                        n("gallery/media/badge-inbox-btn", Role::IconButton, "Inbox")
                            .value("inbox"),
                    ),
                n(
                    "gallery/media/badge-avatar",
                    Role::Badge,
                    "Ada has 2 mentions",
                )
                .value("2")
                .child(n(
                    "gallery/media/badge-avatar-node",
                    Role::Avatar,
                    "Ada Lovelace",
                )),
            ]),
        ]);

    let batch_two = n("gallery/batch2", Role::Card, "Inputs & overlays").description("wide").children(vec![
        n("gallery/batch2/grid", Role::Grid, "Advanced controls")
            .description("cols=2 gap=18")
            .children(vec![
                n("gallery/batch2/slider", Role::Slider, "Progress")
                    .value("40")
                    .description("min=0 max=100 step=5 suffix=%"),
                n("gallery/batch2/number", Role::NumberInput, "Page size")
                    .value("20")
                    .description("min=1 max=100 step=5 prefix=# suffix=rows"),
                n("gallery/batch2/search", Role::Search, "Search tasks")
                    .value("semantic")
                    .description("Search tasks…")
                    .children(vec![
                        n("gallery/batch2/search-result1", Role::Button, "Ship the component set")
                            .action(Action::Click)
                            .description("small"),
                        n("gallery/batch2/search-result2", Role::Button, "Review open pull requests")
                            .action(Action::Click)
                            .description("small"),
                    ]),
                n("gallery/batch2/multi", Role::MultiSelect, "Priority")
                    .description("Include priorities")
                    .children(vec![
                        n("gallery/batch2/multi-low", Role::Checkbox, "Low").checked(false),
                        n("gallery/batch2/multi-normal", Role::Checkbox, "Normal").checked(true),
                        n("gallery/batch2/multi-high", Role::Checkbox, "High").checked(true),
                    ]),
                n("gallery/batch2/segmented", Role::SegmentedButton, "View mode").children(vec![
                    n("gallery/batch2/seg-list", Role::Button, "List").selected(true),
                    n("gallery/batch2/seg-board", Role::Button, "Board"),
                    n("gallery/batch2/seg-timeline", Role::Button, "Timeline").enabled(false),
                ]),
                n("gallery/batch2/time", Role::TimePicker, "Reminder")
                    .value("09:30")
                    .description("step=300"),
                n("gallery/batch2/date", Role::DatePicker, "Due date").value("2026-12-25"),
                n("gallery/batch2/loading", Role::LoadingOverlay, "Syncing tasks")
                    .description("Waiting for the session"),
            ]),
        n("gallery/batch2/overlay-row", Role::Row, "Anchored menu").children(vec![
            n("gallery/batch2/menu", Role::PopupMenu, "Row actions").children(vec![
                n("gallery/batch2/menu-edit", Role::Button, "Edit task")
                    .description("⌘E")
                    .action(Action::Click),
                n("gallery/batch2/menu-copy", Role::ListItem, "Duplicate").description("⌘D"),
                n("gallery/batch2/menu-delete", Role::Button, "Delete task")
                    .description("⌫")
                    .enabled(false),
            ]),
            n(
                "gallery/batch2/note",
                Role::Text,
                "PopupMenu panels can sit anywhere; place them in a Stack with a Positioned node to anchor them, or render them inside a document.",
            ),
        ]),
    ]);

    let data_nav = n("gallery/data", Role::Card, "Data display & navigation")
        .description("wide")
        .children(vec![
            n("gallery/data/row", Role::Row, "Context").children(vec![
                n("gallery/data/breadcrumb", Role::Breadcrumb, "Breadcrumb").children(vec![
                    n("gallery/data/crumb-home", Role::Button, "Workspace").action(Action::Click),
                    n("gallery/data/crumb-projects", Role::Button, "Projects").action(Action::Click),
                    n("gallery/data/crumb-current", Role::Text, "Tasks"),
                ]),
                n("gallery/data/pagination", Role::Pagination, "Pages")
                    .value("2")
                    .description("pages=5"),
                n("gallery/data/refresh", Role::RefreshIndicator, "Refreshing tasks"),
            ]),
            n("gallery/data/grid", Role::Grid, "Data widgets")
                .description("cols=3 gap=16")
                .children(vec![
                    n("gallery/data/stat", Role::Statistic, "Active tasks")
                        .value("128")
                        .description("+12 this week"),
                    n("gallery/data/chart", Role::Chart, "Throughput").value("4,8,6,12,9,14"),
                    n("gallery/data/heatmap", Role::Heatmap, "Activity")
                        .value("0,1,2,3,4,2,1,3,0,4,2,1,4,3,2,0,1,4,3,2,1,0,4,2,3,1,2,4,0,3,1,2,4,3,2,0")
                        .description("cols=12"),
                    n("gallery/data/stepper", Role::Stepper, "Workflow").children(vec![
                        n("gallery/data/step1", Role::ListItem, "Draft"),
                        n("gallery/data/step2", Role::ListItem, "Review").selected(true),
                        n("gallery/data/step3", Role::ListItem, "Publish"),
                    ]),
                    n("gallery/data/tree", Role::TreeView, "Workspace files").children(vec![
                        n("gallery/data/tree-src", Role::ListItem, "src")
                            .description("folder")
                            .child(
                                n("gallery/data/tree-main", Role::ListItem, "main.rs")
                                    .description("file"),
                            ),
                        n("gallery/data/tree-readme", Role::ListItem, "README.md")
                            .description("file"),
                    ]),
                    n("gallery/data/timeline", Role::Timeline, "Activity").children(vec![
                        n("gallery/data/tl1", Role::Text, "Ada created the task"),
                        n("gallery/data/tl2", Role::Text, "Grace moved it to review"),
                        n("gallery/data/tl3", Role::Text, "Alan completed it"),
                    ]),
                ]),
            n("gallery/data/row2", Role::Row, "Expand & calendar").children(vec![
                n("gallery/data/exp1", Role::ExpansionTile, "Advanced settings")
                    .description("3 options")
                    .expanded(true)
                    .child(n("gallery/data/exp1-body", Role::Text, "Include archived tasks and drafts.")),
                n("gallery/data/exp2", Role::ExpansionTile, "Notifications")
                    .description("collapsed")
                    .expanded(false)
                    .child(n("gallery/data/exp2-body", Role::Text, "Hidden body")),
                n("gallery/data/calendar", Role::Calendar, "Due date").value("2026-12-25"),
            ]),
        ]);

    let p1_controls = n("gallery/p1controls", Role::Card, "Selection & inputs (P1)")
        .description("wide")
        .children(vec![
            n("gallery/p1controls/chips", Role::Row, "Chips").children(vec![
                n("gallery/p1controls/chip-filter", Role::Chip, "Open")
                    .description("filter")
                    .selected(true)
                    .action(Action::Click),
                n("gallery/p1controls/chip-choice", Role::Chip, "Board")
                    .description("choice")
                    .action(Action::Click),
                n("gallery/p1controls/chip-action", Role::Chip, "Create task")
                    .description("action")
                    .action(Action::Click),
                n("gallery/p1controls/chip-input", Role::Chip, "urgent")
                    .description("input dismissible"),
            ]),
            n("gallery/p1controls/grid", Role::Grid, "P1 inputs")
                .description("cols=3 gap=16")
                .children(vec![
                    n("gallery/p1controls/rating", Role::Rating, "Priority")
                        .value("4")
                        .action(Action::SetValue),
                    n("gallery/p1controls/color", Role::ColorPicker, "Accent").value("#0070F3"),
                    n("gallery/p1controls/upload", Role::Upload, "Drop files here")
                        .description("CSV, JSON or PNG up to 10 MB")
                        .child(
                            n(
                                "gallery/p1controls/upload-btn",
                                Role::Button,
                                "Browse files",
                            )
                            .action(Action::Click),
                        ),
                    n("gallery/p1controls/tags", Role::TagInput, "Labels")
                        .value("frontend, docs")
                        .description("Add label"),
                    n("gallery/p1controls/masked", Role::MaskedInput, "Phone")
                        .value("4155550132")
                        .description("(XXX) XXX-XXXX"),
                    n(
                        "gallery/p1controls/otp",
                        Role::OtpInput,
                        "Verification code",
                    )
                    .value("123")
                    .description("length=6"),
                    n("gallery/p1controls/form", Role::Form, "Profile").child(
                        n(
                            "gallery/p1controls/form-field",
                            Role::FormField,
                            "Display name",
                        )
                        .description("Shown to teammates")
                        .child(
                            n(
                                "gallery/p1controls/form-input",
                                Role::TextInput,
                                "Display name",
                            )
                            .value("Ada Lovelace"),
                        ),
                    ),
                ]),
        ]);

    let p1_surfaces = n("gallery/p1surfaces", Role::Card, "Overlays & navigation")
        .description("wide")
        .children(vec![
            n("gallery/p1surfaces/popovers", Role::Row, "Popovers").children(vec![
                n("gallery/p1surfaces/popover", Role::Popover, "Popover")
                    .description("Anchored panel for secondary details."),
                n("gallery/p1surfaces/hovercard", Role::HoverCard, "Hover card")
                    .description("Rich preview on hover or focus."),
                n("gallery/p1surfaces/context", Role::ContextMenu, "Row actions").children(vec![
                    n("gallery/p1surfaces/ctx-edit", Role::Button, "Edit").action(Action::Click),
                    n("gallery/p1surfaces/ctx-copy", Role::Button, "Duplicate").action(Action::Click),
                ]),
                n("gallery/p1surfaces/command", Role::CommandPalette, "Commands")
                    .description("Type a command…")
                    .children(vec![
                        n("gallery/p1surfaces/cmd-create", Role::Button, "Create task")
                            .description("⌘N")
                            .action(Action::Click),
                        n("gallery/p1surfaces/cmd-export", Role::Button, "Export CSV")
                            .description("⌘E")
                            .action(Action::Click),
                    ]),
            ]),
            n("gallery/p1surfaces/carousel", Role::Carousel, "Release highlights")
                .value("0")
                .children(vec![
                    n("gallery/p1surfaces/slide1", Role::Text, "Slide one — semantic components."),
                    n("gallery/p1surfaces/slide2", Role::Text, "Slide two — deterministic runtime."),
                    n("gallery/p1surfaces/slide3", Role::Text, "Slide three — self-contained previews."),
                ]),
            n("gallery/p1surfaces/content", Role::Grid, "Rich content")
                .description("cols=2 gap=16")
                .children(vec![
                    n("gallery/p1surfaces/code", Role::CodeViewer, "Patch")
                        .description("diff lang=rust")
                        .value("+let preview = render_document(&tree, &options);\n-let html = legacy_render(&tree);"),
                    n("gallery/p1surfaces/rich", Role::RichText, "").value(
                        "## Notes\n\nSemantic nodes drive **preview**, tests and accessibility.\n\n- `Role` enum\n- deterministic sessions\n\n[Repository](https://github.com/Yunshiro/trel)",
                    ),
                ]),
            n("gallery/p1surfaces/progress", Role::Row, "Misc").children(vec![
                n("gallery/p1surfaces/ring", Role::Progress, "Build").value("64").description("circular"),
                n("gallery/p1surfaces/avatar-online", Role::Avatar, "Ada Lovelace")
                    .description("online")
                    .value(logo_src),
                n("gallery/p1surfaces/avatar-away", Role::Avatar, "Grace Hopper").description("sm away"),
                n("gallery/p1surfaces/rich-tip", Role::Tooltip, "Semantic tooltip")
                    .value("Supports a secondary body line"),
            ]),
            n("gallery/p1surfaces/appbar", Role::AppBar, "Workspace").children(vec![
                n("gallery/p1surfaces/appbar-search", Role::IconButton, "Search").value("search"),
                n("gallery/p1surfaces/appbar-new", Role::IconButton, "Create")
                    .value("plus")
                    .description("primary"),
            ]),
            n("gallery/p1surfaces/nav", Role::Row, "Navigation").children(vec![
                n("gallery/p1surfaces/navbar", Role::NavigationBar, "Primary").children(vec![
                    n("gallery/p1surfaces/nav-home", Role::Button, "Home").value("home").selected(true),
                    n("gallery/p1surfaces/nav-inbox", Role::Button, "Inbox").value("inbox"),
                    n("gallery/p1surfaces/nav-settings", Role::Button, "Settings").value("sliders"),
                ]),
                n("gallery/p1surfaces/navrail", Role::NavigationRail, "Rail").children(vec![
                    n("gallery/p1surfaces/rail-home", Role::Button, "Home").value("home").selected(true),
                    n("gallery/p1surfaces/rail-user", Role::Button, "Account").value("user"),
                ]),
                n("gallery/p1surfaces/navdrawer", Role::NavigationDrawer, "Workspace").children(vec![
                    n("gallery/p1surfaces/nd-item1", Role::Button, "Overview").action(Action::Click),
                    n("gallery/p1surfaces/nd-item2", Role::Button, "Members").action(Action::Click),
                ]),
            ]),
            n("gallery/p1surfaces/media", Role::Grid, "Media")
                .description("cols=2 gap=16")
                .children(vec![
                    n("gallery/p1surfaces/map", Role::Map, "Office").value("37.7749, -122.4194"),
                    n("gallery/p1surfaces/canvas", Role::Canvas, "Canvas placeholder").description("w=240 h=140"),
                    n("gallery/p1surfaces/webview", Role::WebView, "Embedded view"),
                    n("gallery/p1surfaces/video", Role::Video, "Video player"),
                ]),
            n("gallery/p1surfaces/scaffold", Role::Scaffold, "Scaffold")
                .child(n("gallery/p1surfaces/scaffold-body", Role::Text, "Scaffold content area")),
        ]);

    let mut children = vec![n("screens.Components/heading", Role::Heading, "Components")];
    children.extend(vec![
        buttons,
        inputs,
        selection,
        tags,
        progress,
        loading,
        tabs,
        feedback,
        icons,
        scroll_empty,
        layout,
        media,
        batch_two,
        data_nav,
        p1_controls,
        p1_surfaces,
        component_parity_section(),
    ]);
    let screen = n("screens.Components", Role::Screen, "Components").children(children);

    SemanticTree::new(n("app", Role::Window, "Trel").child(screen))
}

fn task_row(id: &str, title: &str, priority: &str, due: &str, done: bool) -> Node {
    let mut checkbox = n(&format!("{id}/done"), Role::Checkbox, "Done").action(Action::Click);
    checkbox.state.checked = Some(done);
    let badge = n(&format!("{id}/priority"), Role::Combobox, "Priority")
        .value(priority)
        .description("Options: Low, Normal, High")
        .action(Action::SetValue);
    let due_cell = n(&format!("{id}/due"), Role::Cell, "Due")
        .value(due)
        .action(Action::SetText);
    let edit = n(&format!("{id}/edit"), Role::Button, "Edit task")
        .action(Action::Click)
        .description("small");
    n(id, Role::Row, title)
        .child(checkbox)
        .child(
            n(&format!("{id}/title"), Role::Cell, "Title")
                .value(title)
                .action(Action::SetText),
        )
        .child(badge)
        .child(due_cell)
        .child(edit)
}

/// A realistic Tasks screen with a right-side drawer open on top of it.
pub fn drawer_tree() -> SemanticTree {
    let screen = n("screens.Tasks", Role::Screen, "Tasks").children(vec![
        n("screens.Tasks/heading", Role::Heading, "Tasks"),
        n("screens.Tasks/toolbar", Role::Toolbar, "Tasks toolbar").children(vec![
            n("screens.Tasks/toolbar/new", Role::Button, "Create task").action(Action::Click),
            n(
                "screens.Tasks/toolbar/complete",
                Role::Button,
                "Complete tasks",
            )
            .action(Action::Click)
            .enabled(false),
            n("screens.Tasks/toolbar/delete", Role::Button, "Delete tasks")
                .action(Action::Click)
                .enabled(false),
            n(
                "screens.Tasks/toolbar/filter/done",
                Role::Combobox,
                "Filter: Done",
            )
            .value("All")
            .description("Options: All, Open, Done")
            .action(Action::SetValue),
            n(
                "screens.Tasks/toolbar/filter/priority",
                Role::Combobox,
                "Filter: Priority",
            )
            .value("All")
            .description("Options: All, Low, Normal, High")
            .action(Action::SetValue),
        ]),
        n("screens.Tasks/table", Role::Table, "Tasks").children(vec![
            n(
                "screens.Tasks/table/header/done",
                Role::ColumnHeader,
                "Done",
            ),
            n(
                "screens.Tasks/table/header/title",
                Role::ColumnHeader,
                "Title",
            )
            .action(Action::Click)
            .value("asc"),
            n(
                "screens.Tasks/table/header/priority",
                Role::ColumnHeader,
                "Priority",
            )
            .action(Action::Click),
            n("screens.Tasks/table/header/due", Role::ColumnHeader, "Due").action(Action::Click),
            task_row(
                "screens.Tasks/table/row/00000000-0000-0000-0000-000000000001",
                "Draft launch checklist",
                "High",
                "2026-12-24",
                false,
            ),
            task_row(
                "screens.Tasks/table/row/00000000-0000-0000-0000-000000000002",
                "Review open pull requests",
                "Normal",
                "2026-12-21",
                false,
            ),
            task_row(
                "screens.Tasks/table/row/00000000-0000-0000-0000-000000000003",
                "Update onboarding docs",
                "Low",
                "",
                true,
            ),
        ]),
    ]);

    let drawer = n("drawer.Filters", Role::Drawer, "Filters & view").children(vec![
        n(
            "drawer.Filters/intro",
            Role::Text,
            "Refine which tasks appear in the table. Changes apply to this session only.",
        ),
        n("drawer.Filters/sep1", Role::Separator, ""),
        n("drawer.Filters/status", Role::Combobox, "Status")
            .value("Open")
            .description("Options: All, Open, Done"),
        n("drawer.Filters/priority", Role::Combobox, "Priority")
            .value("High")
            .description("Options: All, Low, Normal, High"),
        n("drawer.Filters/sep2", Role::Separator, ""),
        n("drawer.Filters/compact", Role::Switch, "Compact density")
            .checked(true)
            .description("32px control height on desktop."),
        n(
            "drawer.Filters/completed",
            Role::Checkbox,
            "Show completed tasks",
        )
        .checked(false),
        n("drawer.Filters/actions", Role::Row, "Actions").children(vec![
            n("drawer.Filters/primary", Role::Button, "Apply filters").action(Action::Click),
            n("drawer.Filters/cancel", Role::Button, "Cancel").action(Action::Click),
        ]),
    ]);

    SemanticTree::new(n("app", Role::Window, "Trel").children(vec![screen, drawer]))
}

pub fn sheet_tree() -> SemanticTree {
    let mut tree = drawer_tree();
    for child in &mut tree.root.children {
        if child.role == Role::Drawer {
            child.role = Role::BottomSheet;
        }
    }
    tree
}

pub fn confirm_tree() -> SemanticTree {
    let mut tree = drawer_tree();
    for child in &mut tree.root.children {
        if child.role == Role::Drawer {
            *child = n("dialog.Confirm", Role::ConfirmDialog, "Delete 2 tasks?")
                .description(
                    "This removes the selected tasks from the workspace. The operation is undoable from the event log.",
                )
                .children(vec![
                    n("dialog.Confirm/cancel", Role::Button, "Cancel").action(Action::Click),
                    n("dialog.Confirm/delete", Role::Button, "Delete tasks").action(Action::Click),
                ]);
        }
    }
    tree
}

/// Every built-in gallery preview tree with its stable name.
pub fn all_trees() -> Vec<(&'static str, SemanticTree)> {
    vec![
        ("gallery", gallery_tree()),
        ("drawer", drawer_tree()),
        ("sheet", sheet_tree()),
        ("confirm", confirm_tree()),
    ]
}
