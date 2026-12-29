//! Headless GPUI mock-render tests.
//!
//! GPUI's `TestAppContext` runs the real element tree, taffy layout and text
//! shaping with a mock platform (no GPU surface). This verifies that every
//! supported role builds and lays out without panicking. Pixel snapshots
//! require `PlatformHeadlessRenderer`, which GPUI 0.3.0 only provides on
//! macOS/Linux, so Windows tests intentionally stop at layout/draw.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{point, px, size, Modifiers, TestAppContext, VisualTestContext};
use trel_core::{Action, Node, NodeState, Role, SemanticTree};
use trel_render_gpui::{fallback_roles, ActionEvent, RenderOptions, TrelView, SUPPORTED_ROLES};

fn full_tree() -> SemanticTree {
    let mut root = Node::new("window", Role::Window, "Mock Window");
    let mut screen = Node::new("screen", Role::Screen, "Mock Screen");
    screen = screen.child(
        Node::new("screen/toolbar", Role::Toolbar, "Toolbar").children(vec![
            Node::new("screen/toolbar/button", Role::Button, "Refresh").action(Action::Click),
            Node::new("screen/toolbar/icon", Role::IconButton, "Search").value("search"),
        ]),
    );
    screen = screen.child(Node::new("screen/heading", Role::Heading, "Trel GPUI"));
    screen = screen.child(
        Node::new("screen/card", Role::Card, "Quick actions")
            .description("wide")
            .child(
                Node::new("screen/card/stack", Role::Stack, "Form")
                    .description("stretch")
                    .child(
                        Node::new("screen/card/name", Role::TextInput, "Project name")
                            .value("trel-demo")
                            .description("mono counter"),
                    )
                    .child(
                        Node::new("screen/card/notes", Role::Textarea, "Notes")
                            .value("Ship T0")
                            .description("Hint text"),
                    )
                    .child(
                        Node::new("screen/card/notify", Role::Switch, "Email notifications")
                            .checked(true)
                            .action(Action::Click),
                    )
                    .child(
                        Node::new("screen/card/checkbox", Role::Checkbox, "Remember me")
                            .checked(true),
                    )
                    .child(
                        Node::new("screen/card/radio", Role::Radio, "Daily summary").checked(false),
                    )
                    .child(
                        Node::new("screen/card/row", Role::Row, "Actions").children(vec![
                            Node::new("screen/card/save", Role::Button, "Create project")
                                .description("primary")
                                .action(Action::Click),
                            Node::new("screen/card/cancel", Role::Button, "Cancel"),
                            Node::new("screen/card/add", Role::IconButton, "Add")
                                .value("plus")
                                .description("ghost")
                                .child(
                                    Node::new("screen/card/add/tip", Role::Tooltip, "Add item")
                                        .description("top"),
                                ),
                        ]),
                    ),
            ),
    );
    screen = screen.child(
        Node::new("screen/grid", Role::Grid, "Grid")
            .description("cols=3 gap=12")
            .children(vec![
                Node::new("screen/grid/tag", Role::Tag, "Live")
                    .description("live selected")
                    .selected(true),
                Node::new("screen/grid/avatar", Role::Avatar, "Ada Lovelace")
                    .description("md online"),
                Node::new("screen/grid/badge", Role::Badge, "12").description("accent dot"),
            ]),
    );
    screen = screen.child(
        Node::new("screen/list", Role::List, "Tasks").child(
            Node::new("screen/list/item", Role::ListItem, "Wire renderer")
                .selected(true)
                .action(Action::Click),
        ),
    );
    screen = screen.child(
        Node::new("screen/tabs", Role::TabList, "Views").children(vec![
            Node::new("screen/tabs/one", Role::Tab, "One")
                .selected(true)
                .action(Action::Select),
            Node::new("screen/tabs/two", Role::Tab, "Two").action(Action::Select),
        ]),
    );
    screen = screen.child(
        Node::new("screen/tabs/panel", Role::TabPanel, "One panel")
            .selected(true)
            .child(Node::new(
                "screen/tabs/panel/text",
                Role::Text,
                "Panel body",
            )),
    );
    screen = screen.child(
        Node::new("screen/form", Role::Form, "Settings").child(
            Node::new("screen/form/field", Role::FormField, "Status")
                .required(true)
                .description("Choose a status")
                .child(
                    Node::new("screen/form/combo", Role::Combobox, "Status")
                        .value("Open")
                        .description("Options: Open, Closed")
                        .action(Action::SetValue),
                ),
        ),
    );
    screen = screen.child(
        Node::new("screen/context", Role::ContextMenu, "Context menu").children(vec![
            Node::new("screen/context/copy", Role::Button, "Copy").action(Action::Click),
            Node::new("screen/context/paste", Role::Button, "Paste").action(Action::Click),
        ]),
    );
    screen = screen.child(
        Node::new("screen/popover", Role::Popover, "Popover")
            .description("More details")
            .child(Node::new("screen/popover/button", Role::Button, "Action")),
    );
    screen = screen.child(Node::new("screen/hovercard", Role::HoverCard, "Hover"));
    screen = screen.child(Node::new("screen/toast", Role::Toast, "Saved").action(Action::Click));
    screen = screen.child(
        Node::new("screen/dialog", Role::Dialog, "Dialog").children(vec![
            Node::new("screen/dialog/field", Role::TextInput, "Name").value("Ada"),
            Node::new("screen/dialog/cancel", Role::Button, "Cancel").action(Action::Click),
        ]),
    );
    screen = screen.child(
        Node::new("screen/drawer", Role::Drawer, "Drawer").child(Node::new(
            "screen/drawer/button",
            Role::Button,
            "Apply",
        )),
    );
    screen = screen.child(Node::new("screen/sheet", Role::BottomSheet, "Sheet"));
    screen = screen.child(
        Node::new("screen/confirm", Role::ConfirmDialog, "Confirm")
            .description("Proceed?")
            .children(vec![
                Node::new("screen/confirm/cancel", Role::Button, "Cancel").action(Action::Click),
                Node::new("screen/confirm/ok", Role::Button, "Delete").action(Action::Click),
            ]),
    );
    screen = screen.child(
        Node::new("screen/palette", Role::CommandPalette, "Commands").children(vec![
            Node::new("screen/palette/open", Role::Button, "Open file").action(Action::Click),
            Node::new("screen/palette/close", Role::Button, "Close window").action(Action::Click),
        ]),
    );
    screen = screen.child(
        Node::new("screen/popup", Role::PopupMenu, "Menu").children(vec![Node::new(
            "screen/popup/item",
            Role::Button,
            "Item",
        )
        .action(Action::Click)]),
    );
    screen = screen.child(Node::new("screen/progress", Role::Progress, "Build").value("42"));
    screen = screen.child(
        Node::new("screen/progress-ring", Role::Progress, "Upload")
            .value("70")
            .description("circular"),
    );
    screen = screen.child(
        Node::new("screen/banner", Role::Banner, "Heads up")
            .value("Native banner body")
            .description("inverse"),
    );
    screen = screen.child(
        Node::new("screen/empty", Role::Empty, "Nothing here")
            .description("Create your first item")
            .child(Node::new("screen/empty/action", Role::Button, "Create").action(Action::Click)),
    );
    screen = screen.child(
        Node::new("screen/rich", Role::RichText, "Rich")
            .value("# Heading\n\n- **bold** and `code`\n\n```rust\nlet x = 1;\n```"),
    );
    screen = screen.child(
        Node::new("screen/code", Role::CodeViewer, "Example")
            .description("lang=rust")
            .value("fn main() {\n    println!(\"hi\");\n}"),
    );
    screen = screen.child(
        Node::new("screen/table", Role::Table, "Files")
            .description("striped")
            .child(Node::new("screen/table/name", Role::ColumnHeader, "Name").description("w=180"))
            .child(Node::new("screen/table/size", Role::ColumnHeader, "Size").value("asc"))
            .child(
                Node::new("screen/table/row1", Role::Row, "Row 1")
                    .child(Node::new("screen/table/row1/name", Role::Cell, "").value("main.rs"))
                    .child(
                        Node::new("screen/table/row1/size", Role::Cell, "")
                            .value("42")
                            .description("mono"),
                    ),
            ),
    );
    screen = screen.child(
        Node::new("screen/slider", Role::Slider, "Opacity")
            .value("40")
            .description("min=0 max=100 step=5 suffix=%"),
    );
    screen = screen.child(Node::new("screen/search", Role::Search, "Search").value("query"));
    screen = screen.child(
        Node::new("screen/multi", Role::MultiSelect, "Tags")
            .value("Choose")
            .expanded(true)
            .children(vec![
                Node::new("screen/multi/a", Role::Checkbox, "Alpha")
                    .checked(true)
                    .action(Action::Click),
                Node::new("screen/multi/b", Role::Checkbox, "Beta")
                    .checked(false)
                    .action(Action::Click),
            ]),
    );
    screen = screen.child(
        Node::new("screen/segmented", Role::SegmentedButton, "View").children(vec![
            Node::new("screen/segmented/list", Role::Button, "List")
                .selected(true)
                .action(Action::Click),
            Node::new("screen/segmented/grid", Role::Button, "Grid").action(Action::Click),
        ]),
    );
    screen = screen.child(Node::new("screen/date", Role::DatePicker, "Due").value("2026-12-25"));
    screen = screen.child(
        Node::new("screen/time", Role::TimePicker, "At")
            .value("09:30")
            .description("step=60"),
    );
    screen = screen.child(
        Node::new("screen/pagination", Role::Pagination, "Pages")
            .description("pages=5")
            .value("2"),
    );
    screen = screen.child(
        Node::new("screen/card2", Role::Card, "References").children(vec![
            Node::new("screen/card2/image", Role::Image, "Diagram"),
            Node::new("screen/card2/icon", Role::Icon, "Info").value("info"),
            Node::new("screen/card2/spinner", Role::Spinner, "Loading"),
            Node::new("screen/card2/skeleton", Role::Skeleton, "Loading").description("line"),
            Node::new("screen/card2/scroll", Role::Scroll, "Scroll")
                .description("max-h=120")
                .child(
                    Node::new("screen/card2/wrap", Role::Wrap, "Wrap").children(vec![
                        Node::new("screen/card2/padding", Role::Padding, "Padding")
                            .description("p=8")
                            .child(Node::new(
                                "screen/card2/padding/text",
                                Role::Text,
                                "Inside padding",
                            )),
                        Node::new("screen/card2/spacer", Role::Spacer, "Spacer"),
                        Node::new("screen/card2/separator", Role::Separator, "Separator"),
                        Node::new("screen/card2/status", Role::Status, "Ready"),
                    ]),
                ),
        ]),
    );
    screen = screen.child(
        Node::new("screen/new/scrollbar", Role::Scrollbar, "Scroll")
            .value("0.25")
            .description("vertical")
            .child(Node::new(
                "screen/new/scrollbar/content",
                Role::Text,
                "Content",
            )),
    );
    screen = screen.child(
        Node::new("screen/new/positioned", Role::Positioned, "Aligned")
            .description("bottom-right x=4 y=50%")
            .child(Node::new(
                "screen/new/positioned/text",
                Role::Text,
                "Positioned text",
            )),
    );
    screen = screen.child(
        Node::new("screen/new/number", Role::NumberInput, "Amount")
            .value("12")
            .description("min=0 max=100 step=1 prefix=$ suffix=USD"),
    );
    screen = screen.child(
        Node::new("screen/new/loading", Role::LoadingOverlay, "Loading").description("Please wait"),
    );
    screen = screen.child(
        Node::new("screen/new/expansion", Role::ExpansionTile, "Advanced")
            .description("More settings")
            .expanded(true)
            .child(Node::new("screen/new/expansion/body", Role::Text, "Body")),
    );
    screen = screen.child(
        Node::new("screen/new/breadcrumb", Role::Breadcrumb, "").children(vec![
            Node::new("screen/new/breadcrumb/a", Role::Button, "Home").action(Action::Click),
            Node::new("screen/new/breadcrumb/b", Role::Text, "Docs"),
        ]),
    );
    screen = screen.child(
        Node::new("screen/new/tree", Role::TreeView, "Tree").child(
            Node::new("screen/new/tree/item", Role::ListItem, "Folder")
                .selected(true)
                .child(Node::new("screen/new/tree/leaf", Role::ListItem, "File")),
        ),
    );
    screen = screen.child(
        Node::new("screen/new/stepper", Role::Stepper, "Steps").children(vec![
            Node::new("screen/new/stepper/one", Role::Text, "One").selected(true),
            Node::new("screen/new/stepper/two", Role::Text, "Two"),
        ]),
    );
    screen = screen.child(
        Node::new("screen/new/chip", Role::Chip, "Filter").description("filter dismissible"),
    );
    screen = screen.child(
        Node::new("screen/new/upload", Role::Upload, "Upload files")
            .description("Drop files here accept=.png,.txt")
            .child(Node::new("screen/new/upload/help", Role::Text, "Max 10 MB")),
    );
    screen =
        screen.child(Node::new("screen/new/color", Role::ColorPicker, "Accent").value("#0070F3"));
    screen = screen.child(
        Node::new("screen/new/rating", Role::Rating, "Score")
            .value("3")
            .description("max=5"),
    );
    screen = screen.child(
        Node::new("screen/new/tag-input", Role::TagInput, "Tags")
            .value("rust, ui")
            .description("Add tags"),
    );
    screen = screen.child(
        Node::new("screen/new/masked", Role::MaskedInput, "Phone")
            .value("555-1234")
            .description("XXX-XXXX"),
    );
    screen = screen.child(
        Node::new("screen/new/otp", Role::OtpInput, "Code")
            .value("123456")
            .description("length=6"),
    );
    screen = screen.child(
        Node::new("screen/new/timeline", Role::Timeline, "History").children(vec![
            Node::new("screen/new/timeline/a", Role::Text, "Created").selected(true),
            Node::new("screen/new/timeline/b", Role::Text, "Updated"),
        ]),
    );
    screen = screen.child(
        Node::new("screen/new/carousel", Role::Carousel, "Slides")
            .value("0")
            .children(vec![
                Node::new("screen/new/carousel/a", Role::Text, "Slide A"),
                Node::new("screen/new/carousel/b", Role::Text, "Slide B"),
            ]),
    );
    screen = screen
        .child(Node::new("screen/new/calendar", Role::Calendar, "Calendar").value("2026-12-25"));
    screen = screen.child(
        Node::new("screen/new/statistic", Role::Statistic, "Users")
            .value("1,234")
            .description("+12%"),
    );
    screen = screen.child(Node::new("screen/new/chart", Role::Chart, "Sales").value("1, 3, 2, 5"));
    screen = screen.child(
        Node::new("screen/new/chart-line", Role::Chart, "Trend")
            .description("line")
            .value("1, 3, 2"),
    );
    screen = screen.child(
        Node::new("screen/new/heatmap", Role::Heatmap, "Activity")
            .description("cols=4")
            .value("0,1,2,3,4,2,1,0"),
    );
    screen = screen.child(Node::new(
        "screen/new/refresh",
        Role::RefreshIndicator,
        "Syncing",
    ));
    screen = screen.child(
        Node::new("screen/new/appbar", Role::AppBar, "App")
            .child(Node::new("screen/new/appbar/action", Role::IconButton, "Menu").value("menu")),
    );
    screen = screen.child(
        Node::new("screen/new/navbar", Role::NavigationBar, "").child(
            Node::new("screen/new/navbar/home", Role::Button, "Home")
                .selected(true)
                .action(Action::Click),
        ),
    );
    screen = screen.child(
        Node::new("screen/new/navrail", Role::NavigationRail, "").child(
            Node::new("screen/new/navrail/home", Role::Button, "Home").action(Action::Click),
        ),
    );
    screen = screen.child(
        Node::new("screen/new/navdrawer", Role::NavigationDrawer, "Navigation").child(
            Node::new("screen/new/navdrawer/home", Role::Button, "Home").action(Action::Click),
        ),
    );
    screen = screen.child(
        Node::new("screen/new/scaffold", Role::Scaffold, "Scaffold").child(Node::new(
            "screen/new/scaffold/body",
            Role::Text,
            "Body",
        )),
    );
    screen = screen
        .child(Node::new("screen/new/map", Role::Map, "Map").description("37.7749, -122.4194"));
    screen = screen
        .child(Node::new("screen/new/webview", Role::WebView, "Web").value("https://example.com/"));
    screen = screen.child(
        Node::new("screen/new/webview-blocked", Role::WebView, "Blocked")
            .value("javascript:alert(1)"),
    );
    screen =
        screen.child(Node::new("screen/new/video", Role::Video, "Video").value("assets/demo.mp4"));
    screen = screen
        .child(Node::new("screen/new/canvas", Role::Canvas, "Canvas").description("w=200 h=100"));
    root = root.child(screen);
    SemanticTree::new(root)
}

#[test]
fn full_tree_renders_all_supported_roles_under_mock_platform() {
    let mut app = TestAppContext::single();
    let options = RenderOptions::default().size(1024.0, 768.0);
    let tree = full_tree();
    // Sanity check: every supported role appears in this fixture.
    for role in SUPPORTED_ROLES {
        assert!(
            tree.flatten().iter().any(|(node, _)| node.role == *role),
            "fixture missing supported role {role:?}"
        );
    }
    let window = app.open_window(size(px(1024.0), px(768.0)), |_, _| {
        TrelView::new(tree, &options)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

#[test]
fn fallback_roles_render_generic_container_without_panicking() {
    let mut app = TestAppContext::single();
    let options = RenderOptions::default();
    let mut root = Node::new("window", Role::Window, "Fallbacks");
    let mut screen = Node::new("screen", Role::Screen, "Fallbacks");
    for role in fallback_roles().into_iter().take(12) {
        screen = screen.child(
            Node::new(
                format!("fallback/{}", role.as_str()),
                role,
                format!("{role:?} label"),
            )
            .value("value")
            .child(Node::new(
                format!("fallback/{}/child", role.as_str()),
                Role::Text,
                "nested child",
            )),
        );
    }
    root = root.child(screen);
    let tree = SemanticTree::new(root);
    let window = app.open_window(size(px(800.0), px(600.0)), |_, _| {
        TrelView::new(tree, &options)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

#[test]
fn disabled_states_render_without_panicking() {
    let mut app = TestAppContext::single();
    let options = RenderOptions::default();
    let disabled = NodeState {
        enabled: false,
        focused: true,
        invalid: Some("Required field".into()),
        ..NodeState::default()
    };
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Disabled").child(
            Node::new("screen", Role::Screen, "Disabled")
                .child(Node::new("button", Role::Button, "Disabled").with_state(disabled.clone()))
                .child(Node::new("input", Role::TextInput, "Disabled").with_state(disabled.clone()))
                .child(Node::new("checkbox", Role::Checkbox, "Disabled").with_state(disabled)),
        ),
    );
    let window = app.open_window(size(px(640.0), px(480.0)), |_, _| {
        TrelView::new(tree, &options)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

#[test]
fn clicking_a_declared_button_emits_an_action_event() {
    let events: Rc<RefCell<Vec<ActionEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let options = RenderOptions::default().on_action(move |event| sink.borrow_mut().push(event));
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Clicks").child(
            Node::new("button", Role::Button, "Click me")
                .description("primary")
                .action(Action::Click),
        ),
    );
    let mut app = TestAppContext::single();
    let window = app.open_window(size(px(640.0), px(480.0)), |_, _| {
        TrelView::new(tree, &options)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.simulate_click(point(px(24.0), px(18.0)), Modifiers::default());
    let events = events.borrow();
    assert_eq!(
        events.as_slice(),
        &[ActionEvent {
            node_id: "button".to_string(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        }]
    );
}
