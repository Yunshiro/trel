use crate::{
    escape_html, render_document, render_document_checked, render_prop_diagnostics_html,
    RenderOptions,
};
use trel_core::{
    validate_tree_props, Action, Background, BadgeBuilder, ButtonBuilder, CellBuilder,
    CheckboxBuilder, ColorRef, ColumnHeaderBuilder, ComboboxBuilder, DialogBuilder, GradientStop,
    GridBuilder, IconButtonBuilder, MultiSelectBuilder, Node, NodeState, NodeStyle, Origin,
    PaddingBuilder, Role, RowBuilder, SemanticTree, SortDirection, StackBuilder, SwitchBuilder,
    TableBuilder, TextInputBuilder, TextareaBuilder, ToastBuilder,
};

fn node(id: &str, role: Role, label: &str) -> Node {
    Node::new(id, role, label)
}

#[test]
fn renders_layout_primitives_and_media_components() {
    let children = vec![
        node("stack", Role::Stack, "Avatar")
            .description("center")
            .child(node("avatar", Role::Avatar, "Ada Lovelace").description("lg"))
            .child(
                node("pos", Role::Positioned, "")
                    .description("bottom-right")
                    .child(node("online", Role::Badge, "Online").description("dot accent")),
            ),
        node("grid", Role::Grid, "Grid")
            .description("cols=3 gap=8")
            .children(vec![
                node("g1", Role::Text, "A"),
                node("g2", Role::Text, "B"),
                node("g3", Role::Text, "C"),
            ]),
        node("wrap", Role::Wrap, "Wrap")
            .description("gap=6 start")
            .child(node("w1", Role::Tag, "One")),
        node("padding", Role::Padding, "Padded")
            .description("p=8 px=16")
            .child(node("pt", Role::Text, "Padded")),
        node("row", Role::Row, "Row").children(vec![
            node("s1", Role::Text, "Left"),
            node("spacer", Role::Spacer, ""),
            node("s2", Role::Text, "Right"),
        ]),
        node("scroll", Role::Scroll, "Scrolling")
            .description("max-h=120")
            .child(node("si", Role::Text, "Inside")),
        node("icon", Role::Icon, "Search")
            .value("search")
            .description("lg muted"),
        node("img", Role::Image, "Diagram")
            .value("data:image/png;base64,AAAA")
            .description("sm rounded"),
        node("img-bad", Role::Image, "Bad").value("javascript:alert(1)"),
        node("badge", Role::Badge, "Unread")
            .value("3")
            .description("accent"),
        node("badge-wrap", Role::Badge, "Inbox unread")
            .value("5")
            .child(node("inbox", Role::IconButton, "Inbox").value("inbox")),
        node("sep", Role::Separator, "").description("vertical"),
    ];
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo")
            .child(node("screen", Role::Screen, "Demo").children(children)),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains("class=\"trel-stack\""));
    assert!(html.contains("class=\"trel-positioned\""));
    assert!(html.contains("align-self:end;justify-self:end;"));
    assert!(html.contains("grid-template-columns:repeat(3,minmax(0,1fr));gap:8px;"));
    assert!(html.contains("class=\"trel-wrap\""));
    assert!(html.contains("padding:8px 16px 8px 16px;"));
    assert!(html.contains("class=\"trel-spacer\""));
    assert!(html.contains("max-height:120px;"));
    assert!(html.contains("role=\"img\" aria-label=\"Search\""));
    assert!(html.contains("data:image/png;base64,AAAA"));
    assert!(html.contains("trel-image--fallback"));
    assert!(!html.contains("javascript:alert"));
    assert!(html.contains("trel-badge--accent"));
    assert!(html.contains("trel-badge-wrap"));
    assert!(html.contains("separator--v"));
}

#[test]
fn renders_batch_two_inputs_and_overlays() {
    let children = vec![
        node("slider", Role::Slider, "Progress")
            .value("40")
            .description("min=0 max=100 step=5 suffix=%"),
        node("number", Role::NumberInput, "Page size")
            .value("20")
            .description("min=1 max=100 step=5 prefix=# suffix=rows"),
        node("search", Role::Search, "Search tasks")
            .value("semantic")
            .description("Search tasks…")
            .child(node("result", Role::Button, "Ship the component set").action(Action::Click)),
        node("multi", Role::MultiSelect, "Priority")
            .description("Include priorities")
            .children(vec![
                node("m-low", Role::Checkbox, "Low")
                    .checked(false)
                    .action(Action::Click),
                node("m-high", Role::Checkbox, "High")
                    .checked(true)
                    .action(Action::Click),
            ]),
        node("seg", Role::SegmentedButton, "View mode").children(vec![
            node("seg-list", Role::Button, "List")
                .selected(true)
                .action(Action::Click),
            node("seg-board", Role::Button, "Board").action(Action::Click),
            node("seg-off", Role::Button, "Off")
                .enabled(false)
                .action(Action::Click),
        ]),
        node("date", Role::DatePicker, "Due date").value("2026-12-25"),
        node("time", Role::TimePicker, "Reminder")
            .value("09:30")
            .description("step=300"),
        node("menu", Role::PopupMenu, "Row actions").children(vec![
            node("menu-edit", Role::Button, "Edit task")
                .description("⌘E")
                .action(Action::Click),
            node("menu-copy", Role::ListItem, "Duplicate").description("⌘D"),
            node("menu-del", Role::Button, "Delete task")
                .enabled(false)
                .action(Action::Click),
        ]),
        node("loading", Role::LoadingOverlay, "Syncing tasks")
            .description("Waiting for the session"),
    ];
    let sheet = node("sheet", Role::BottomSheet, "Filters")
        .description("Refine the current view")
        .child(node("sheet-apply", Role::Button, "Apply").action(Action::Click));
    let tree = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
        node("screen", Role::Screen, "Demo").children(children),
        sheet,
    ]));
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(r#"class="trel-slider-input" id="n-slider" type="range" min="0" max="100" step="5" value="40""#));
    assert!(html.contains("data-suffix=\"%\""));
    assert!(html.contains("class=\"input trel-number\""));
    assert!(html.contains("min=\"1\" max=\"100\" step=\"5\""));
    assert!(html.contains("<span class=\"trel-affix\">#</span>"));
    assert!(html.contains("class=\"input trel-search\""));
    assert!(html.contains("class=\"trel-search-results\""));
    assert!(html.contains("Ship the component set"));
    assert!(html.contains("class=\"trel-multiselect-list\""));
    assert!(html.contains("class=\"trel-segmented\""));
    assert!(html.contains("class=\"trel-segment is-selected\""));
    assert!(html.contains("aria-pressed=\"true\""));
    assert!(html.contains("December 2026"));
    assert!(html.contains("data-trel-arg=\"2026-12-25\""));
    assert!(html.contains("aria-current=\"date\""));
    assert!(html.contains("type=\"time\" value=\"09:30\" step=\"300\""));
    assert!(html.contains("role=\"menu\""));
    assert!(html.contains("class=\"trel-menu-item\""));
    assert!(html.contains("⌘E"));
    assert!(html.contains("role=\"menuitem\""));
    assert!(html.contains("class=\"sheet-scrim\""));
    assert!(
        html.contains("class=\"sheet\" role=\"dialog\" aria-modal=\"true\" aria-label=\"Filters\"")
    );
    assert!(html.contains("class=\"trel-loading\""));
    assert!(html.contains("class=\"trel-loading-desc\""));

    let live = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    assert!(live.contains("target.getAttribute('data-trel-action')"));
    assert!(live.contains("postAction(node, explicitAction"));
    assert!(live.contains("enqueueAction(node, action, value)"));
}

#[test]
fn renders_confirm_dialog_toast_stack_advanced_inputs_and_keyboard_js() {
    let children = vec![
        node("pwd", Role::TextInput, "API token")
            .value("abc")
            .description("password clear mono")
            .action(Action::SetText),
        node("limit", Role::TextInput, "Limit")
            .value("12")
            .description("counter maxlength=20 prefix=# suffix=tasks"),
        node("toast1", Role::Toast, "Deleted 1 task")
            .child(node("toast-undo", Role::Button, "Undo").action(Action::Click)),
        node("toast2", Role::Toast, "Saved"),
    ];
    let confirm = node("confirm", Role::ConfirmDialog, "Delete 2 tasks?")
        .description("This action can be undone.")
        .children(vec![
            node("confirm/cancel", Role::Button, "Cancel").action(Action::Click),
            node("confirm/delete", Role::Button, "Delete tasks").action(Action::Click),
        ]);
    let tree = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
        node("screen", Role::Screen, "Demo").children(children),
        confirm,
    ]));
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(r#"type="password""#));
    assert!(html.contains("trel-input-wrap trel-input-wrap--mono trel-input-wrap--clear"));
    assert!(html.contains(r#"data-trel-action="set-text" data-trel-arg="""#));
    assert!(html.contains(r#"maxlength="20""#));
    assert!(html.contains(
        r#"class="trel-input-count" data-counter-for="n-limit" data-max="20">2/20</span>"#
    ));
    assert!(html.contains(r#"<span class="trel-affix">#</span>"#));
    assert!(html.contains(r#"<span class="trel-affix">tasks</span>"#));
    assert!(html.contains(r#"class="toast-stack""#));
    assert_eq!(html.matches(r#"class="toast" role="status""#).count(), 2);
    assert!(html.contains("Undo</button>"));
    assert!(html.contains(r#"class="confirm-dialog" role="alertdialog" aria-modal="true" aria-label="Delete 2 tasks?""#));
    assert!(html.contains(r#"class="confirm-message">This action can be undone.</p>"#));
    assert!(html.contains("confirm-actions"));

    let live = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    assert!(live.contains("target.getAttribute('data-trel-action')"));
    assert!(live.contains("trel-menu-item:not(:disabled)"));
    assert!(live.contains("ArrowDown"));
    assert!(live.contains("trel-segment:not(:disabled), .tab:not(:disabled)"));
    assert!(live.contains("trel-input-count"));
}

#[test]
fn renders_table_enhancements_and_remaining_components() {
    let headers = vec![
        node("table/header/name", Role::ColumnHeader, "Name")
            .description("w=140 pin=left")
            .action(Action::Click)
            .value("asc"),
        node("table/header/secret", Role::ColumnHeader, "Secret").description("hidden"),
        node("table/header/due", Role::ColumnHeader, "Due").description("w=80 pin=right"),
    ];
    let row = node("table/row/1", Role::Row, "Row one")
        .description("depth=2")
        .children(vec![
            node("row/name", Role::Cell, "Name").value("Alpha"),
            node("row/secret", Role::Cell, "Secret").value("TopSecret"),
            node("row/due", Role::Cell, "Due").value("2026-12-25"),
        ]);
    let expanded_row = node("table/row/2", Role::Row, "Row two").children(vec![
        node("row2/name", Role::Cell, "Name").value("Beta"),
        node("row2/secret", Role::Cell, "Secret").value("Hidden"),
        node("row2/due", Role::Cell, "Due").value("2026-12-26"),
    ]);
    let table = node("table", Role::Table, "Tasks")
        .description("sticky virtual dense striped")
        .children(
            headers
                .into_iter()
                .chain(vec![row, expanded_row])
                .collect::<Vec<_>>(),
        );

    let mut hidden_expanded = node("table2/row/1", Role::Row, "Row three");
    hidden_expanded.state.expanded = Some(true);
    hidden_expanded.children = vec![node("r3/name", Role::Cell, "Name").value("Gamma")];
    let table2 = node("table2", Role::Table, "Tasks 2").child(hidden_expanded);

    let table_tree = SemanticTree::new(
        node("app", Role::Window, "Demo")
            .child(node("screen", Role::Screen, "Demo").children(vec![table, table2])),
    );
    let table_html = render_document(&table_tree, &RenderOptions::default());
    assert!(table_html
        .contains(r#"class="table table--sticky table--virtual table--dense table--striped""#));
    assert!(table_html.contains("<colgroup>"));
    assert!(table_html.contains(r#"<col style="width:140px">"#));
    assert!(table_html.contains("pin-left"));
    assert!(!table_html.contains("TopSecret"));
    assert!(!table_html.contains("Hidden"));
    assert!(table_html.contains("row--tree"));
    assert!(table_html.contains("--depth:2"));
    assert!(table_html.contains("row-expand"));
    assert!(table_html.contains("row-detail"));

    let children = vec![
        node("form", Role::Form, "Profile form").child(
            node("form-field", Role::FormField, "Display name").child(
                node("form-input", Role::TextInput, "Name").value("Ada"),
            ),
        ),
        node("pagination", Role::Pagination, "Pages")
            .value("2")
            .description("pages=5"),
        node("expansion", Role::ExpansionTile, "Advanced")
            .description("More settings")
            .expanded(true)
            .child(node("expansion-body", Role::Text, "Body")),
        node("breadcrumb", Role::Breadcrumb, "Breadcrumb").children(vec![
            node("crumb1", Role::Button, "Home").action(Action::Click),
            node("crumb2", Role::Text, "Settings"),
        ]),
        node("tree", Role::TreeView, "Tree").child(
            node("tree-node", Role::ListItem, "Root")
                .description("2 items")
                .child(node("tree-leaf", Role::ListItem, "Child")),
        ),
        node("stepper", Role::Stepper, "Steps").children(vec![
            node("step1", Role::ListItem, "Details"),
            node("step2", Role::ListItem, "Review").selected(true),
            node("step3", Role::ListItem, "Done"),
        ]),
        node("chip", Role::Chip, "Active")
            .description("filter")
            .selected(true)
            .action(Action::Click),
        node("chip-input", Role::Chip, "Tag").description("input dismissible"),
        node("upload", Role::Upload, "Drop files here")
            .description("or browse")
            .child(node("upload-btn", Role::Button, "Browse").action(Action::Click)),
        node("color", Role::ColorPicker, "Accent").value("#0070F3"),
        node("rating", Role::Rating, "Rating").value("3"),
        node("tag-input", Role::TagInput, "Labels")
            .value("alpha, beta")
            .description("Add label"),
        node("masked", Role::MaskedInput, "Phone").description("(XXX) XXX-XXXX"),
        node("otp", Role::OtpInput, "Code").value("123").description("length=6"),
        node("timeline", Role::Timeline, "Activity")
            .child(node("timeline-item", Role::Text, "Created the task")),
        node("carousel", Role::Carousel, "Slides")
            .value("1")
            .children(vec![node("slide1", Role::Text, "Slide 1"), node("slide2", Role::Text, "Slide 2")]),
        node("calendar", Role::Calendar, "Calendar").value("2026-12-25"),
        node("stat", Role::Statistic, "Tasks").value("128").description("+12 this week"),
        node("chart", Role::Chart, "Trend").value("2,4,6,8"),
        node("heatmap", Role::Heatmap, "Activity").value("0,1,2,3,4").description("cols=5"),
        node("code", Role::CodeViewer, "Code")
            .value("+let x = 1;\n-let y = 2;")
            .description("diff lang=rust"),
        node("rich", Role::RichText, "").value(
            "# Title\n\nHello **world** [link](https://example.com) <script>alert(1)</script>\n- item `code`",
        ),
        node("tab-panel", Role::TabPanel, "Overview")
            .selected(true)
            .child(node("tab-body", Role::Text, "Panel body")),
        node("popover", Role::Popover, "Details").description("Popover body"),
        node("hovercard", Role::HoverCard, "Hover").description("Hover body"),
        node("command", Role::CommandPalette, "Commands")
            .description("Run a command")
            .child(node("command-item", Role::Button, "Create task").action(Action::Click)),
        node("context-menu", Role::ContextMenu, "Actions")
            .child(node("ctx-item", Role::Button, "Rename").action(Action::Click)),
        node("refresh", Role::RefreshIndicator, "Refreshing tasks"),
        node("appbar", Role::AppBar, "Tasks")
            .child(node("appbar-action", Role::IconButton, "Search").value("search")),
        node("navbar", Role::NavigationBar, "Primary").children(vec![
            node("nav-home", Role::Button, "Home").value("home").selected(true),
            node("nav-settings", Role::Button, "Settings").value("sliders"),
        ]),
        node("navrail", Role::NavigationRail, "Rail")
            .child(node("rail-home", Role::Button, "Home").value("home")),
        node("navdrawer", Role::NavigationDrawer, "Navigation")
            .child(node("nav-drawer-item", Role::Button, "Inbox").value("inbox")),
        node("scaffold", Role::Scaffold, "Scaffold").child(node("scaffold-body", Role::Text, "Body")),
        node("map", Role::Map, "Office").value("37.7749, -122.4194"),
        node("webview", Role::WebView, "Unsafe").value("javascript:alert(1)"),
        node("webview-ok", Role::WebView, "Docs").value("https://example.com"),
        node("video", Role::Video, "Unsafe").value("javascript:alert(1)"),
        node("video-ok", Role::Video, "Demo").value("https://example.com/demo.mp4"),
        node("canvas", Role::Canvas, "Chart canvas").description("w=200 h=100"),
        node("circular", Role::Progress, "Done").value("60").description("circular"),
        node("avatar-img", Role::Avatar, "Ada").value("data:image/png;base64,AAAA").description("sm online"),
        node("virtual-list", Role::List, "Virtual").description("virtual max-h=120").child(node("vl-item", Role::ListItem, "Item")),
        node("real-scrollbar", Role::Scrollbar, "Scroll").child(node("sb-body", Role::Text, "Scroll body")),
        node("rich-tip", Role::Tooltip, "Title").value("Rich body"),
    ];
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo")
            .child(node("screen", Role::Screen, "Demo").children(children)),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains("trel-form"));
    assert!(html.contains("trel-form-field"));
    assert!(html.contains("trel-pagination"));
    assert!(html.contains("trel-expansion is-open"));
    assert!(html.contains("trel-expansion-body"));
    assert!(html.contains("trel-breadcrumb"));
    assert!(html.contains(r#"class="trel-tree" role="tree""#));
    assert!(html.contains("trel-stepper"));
    assert!(html.contains("is-selected"));
    assert!(html.contains("trel-chip--filter"));
    assert!(html.contains("trel-chip--input"));
    assert!(html.contains("trel-upload"));
    assert!(html.contains(r#"type="color""#));
    assert!(html.contains("trel-rating"));
    assert!(html.contains("trel-tag-item"));
    assert!(html.contains("trel-masked"));
    assert!(html.contains("trel-otp"));
    assert!(html.contains("trel-timeline"));
    assert!(html.contains("trel-carousel"));
    assert!(html.contains("trel-datepicker"));
    assert!(html.contains("trel-stat-value"));
    assert!(html.contains("trel-chart-bar"));
    assert!(html.contains("trel-heatmap"));
    assert!(html.contains("trel-code-line is-add"));
    assert!(html.contains("trel-richtext"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("trel-tabpanel"));
    assert!(html.contains("trel-popover"));
    assert!(html.contains("trel-hovercard"));
    assert!(html.contains("trel-command"));
    assert!(html.contains("trel-menu--context"));
    assert!(html.contains("trel-refresh"));
    assert!(html.contains("trel-appbar"));
    assert!(html.contains("trel-navbar"));
    assert!(html.contains("trel-navrail"));
    assert!(html.contains("trel-navdrawer"));
    assert!(html.contains("trel-scaffold"));
    assert!(html.contains("trel-map"));
    assert!(html.contains("trel-webview--fallback"));
    assert!(html.contains(r#"<iframe src="https://example.com""#));
    assert!(html.contains("trel-video--fallback"));
    assert!(html.contains(r#"<video class="trel-video""#));
    assert!(html.contains("trel-canvas"));
    assert!(html.contains("trel-ring"));
    assert!(html.contains("avatar-img"));
    assert!(html.contains("avatar-status--online"));
    assert!(html.contains("stack--virtual"));
    assert!(html.contains("trel-scrollbar-real"));
    assert!(html.contains("tip-bubble-body"));
    assert!(!html.contains("javascript:alert"));
}

#[test]
fn renders_dark_theme_rtl_and_language_options() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo").child(node(
        "screen",
        Role::Screen,
        "Demo",
    )));
    let html = render_document(
        &tree,
        &RenderOptions {
            theme: Some("dark".into()),
            direction: Some("rtl".into()),
            lang: Some("zh-CN".into()),
            ..RenderOptions::default()
        },
    );
    assert!(html.contains(r#"<html lang="zh-CN" dir="rtl">"#));
    assert!(html.contains(r#"<body class="trel trel--dark">"#));
    assert!(html.contains("body.trel--dark"));
    assert!(html.contains("--bg-canvas: #09090B"));
}

#[test]
fn interactive_preview_embeds_token_meta_and_header() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let options = RenderOptions {
        interactive: true,
        preview_token: Some("secret-token".into()),
        ..RenderOptions::default()
    };
    let html = render_document(&tree, &options);
    assert!(html.contains("<meta name=\"trel-preview-token\" content=\"secret-token\">"));
    assert!(html.contains("X-Trel-Preview-Token"));
}

#[test]
fn escaping_handles_html_metacharacters() {
    assert_eq!(
        escape_html(r#"<script>alert("x" & 'y')</script>"#),
        "&lt;script&gt;alert(&quot;x&quot; &amp; &#39;y&#39;)&lt;/script&gt;"
    );
}

#[test]
fn renders_buttons_with_primary_secondary_and_disabled_states() {
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screens.Demo", Role::Screen, "Demo")
                .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                .child(
                    node("screens.Demo/toolbar", Role::Toolbar, "Demo toolbar")
                        .child(
                            node("screens.Demo/toolbar/new", Role::Button, "Create item")
                                .action(Action::Click),
                        )
                        .child(
                            node("screens.Demo/toolbar/delete", Role::Button, "Delete items")
                                .action(Action::Click)
                                .enabled(false),
                        ),
                ),
        ),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains("class=\"btn btn--primary\""));
    assert!(html.contains("Create item</button>"));
    assert!(html.contains("class=\"btn btn--secondary\" type=\"button\" data-node=\"screens.Demo/toolbar/delete\" disabled"));
    assert!(html.contains("<h1 class=\"display\" data-node=\"screens.Demo/heading\">Demo</h1>"));
    assert!(html.contains("--bg-canvas: #FFFFFF"));
    assert!(html.contains("--accent-dot: #18181B"));
}

#[test]
fn renders_inputs_combobox_checkbox_and_dialog_error() {
    let mut input = node("dialog.Form/title", Role::TextInput, "Title").value("");
    input.state = NodeState {
        required: true,
        invalid: Some("title cannot be empty".into()),
        ..NodeState::default()
    };
    let select = node("dialog.Form/priority", Role::Combobox, "Priority")
        .value("High")
        .description("Options: Low, Normal, High");
    let mut checkbox = node("dialog.Form/done", Role::Checkbox, "Done");
    checkbox.state.checked = Some(true);
    let dialog = node("dialog.Form", Role::Dialog, "Create item").children(vec![
        input,
        select,
        checkbox,
        node("dialog.Form/primary", Role::Button, "Save").action(Action::Click),
        node("dialog.Form/cancel", Role::Button, "Cancel").action(Action::Click),
    ]);
    let tree = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
        node("screens.Demo", Role::Screen, "Demo").child(node(
            "screens.Demo/heading",
            Role::Heading,
            "Demo",
        )),
        dialog,
    ]));
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains("class=\"input is-invalid\""));
    assert!(html.contains("aria-invalid=\"true\""));
    assert!(html.contains("title cannot be empty"));
    assert!(html.contains("class=\"select\""));
    assert!(html.contains("Options: Low, Normal, High"));
    assert!(html.contains("class=\"checkbox is-checked\""));
    assert!(html.contains("aria-modal=\"true\""));
    assert!(html.contains("class=\"dialog-eyebrow\""));
    // Dialog buttons: secondary (Cancel) comes before primary (Save).
    let cancel_pos = html.find("Cancel</button>").unwrap();
    let save_pos = html.find("Save</button>").unwrap();
    assert!(cancel_pos < save_pos);
}

#[test]
fn renders_icon_button_drawer_tooltip_scrollbar_and_empty_state() {
    let add = node("gallery/add", Role::IconButton, "Create task")
        .value("plus")
        .description("primary lg")
        .action(Action::Click)
        .child(node("gallery/add/tip", Role::Tooltip, "Create task"));
    let busy = node("gallery/refresh", Role::IconButton, "Refresh")
        .value("refresh")
        .busy(true);
    let disabled = node("gallery/locked", Role::IconButton, "Locked")
        .value("trash")
        .enabled(false);

    let drawer = node("drawer.Filters", Role::Drawer, "Filters & view").children(vec![
        node("drawer.Filters/intro", Role::Text, "Refine the table."),
        node("drawer.Filters/status", Role::Combobox, "Status")
            .value("Open")
            .description("Options: All, Open, Done"),
        node("drawer.Filters/cancel", Role::Button, "Cancel").action(Action::Click),
    ]);

    let card = node("gallery/card", Role::Card, "More").children(vec![
        node("gallery/row", Role::Row, "Row").children(vec![add, busy, disabled]),
        node("gallery/tip-bottom", Role::Tooltip, "Click to dismiss").description("bottom"),
        node("gallery/scroll-v", Role::Scrollbar, "Vertical scroll").value("0.5"),
        node("gallery/scroll-h", Role::Scrollbar, "Horizontal scroll")
            .description("horizontal")
            .value("0.25"),
        node("gallery/empty", Role::Empty, "No tasks yet")
            .description("Create your first task.")
            .child(node("gallery/empty/action", Role::Button, "Create task").action(Action::Click)),
    ]);

    let tree = SemanticTree::new(node("app", Role::Window, "Trel").children(vec![
            node("screens.Demo", Role::Screen, "Demo")
                .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                .child(card),
            drawer,
        ]));
    let html = render_document(&tree, &RenderOptions::default());

    // IconButton: variants, tooltip anchoring, busy spinner, disabled state.
    assert!(html.contains("class=\"icon-btn icon-btn--primary icon-btn--lg\""));
    assert!(html.contains("aria-label=\"Create task\""));
    assert!(html.contains("aria-describedby=\"n-gallery-add-tip\""));
    assert!(html.contains("class=\"tip-anchor\""));
    assert!(html.contains(
        "class=\"tip-bubble tip-bubble--top\" role=\"tooltip\" id=\"n-gallery-add-tip\""
    ));
    assert!(html.contains("aria-busy=\"true\""));
    assert!(html.contains("class=\"icon-btn is-loading\""));
    assert!(html.contains("data-node=\"gallery/locked\" title=\"Locked\" disabled"));
    // Tooltip specimen.
    assert!(html.contains("class=\"tip-specimen\""));
    assert!(html.contains("tip-bubble--bottom tip-bubble--static"));
    // Scrollbar: thumb position derived from value (36% thumb, offset = ratio * 64%).
    assert!(html.contains("class=\"scrollbar scrollbar--v\""));
    assert!(html.contains("aria-orientation=\"vertical\""));
    assert!(html.contains("aria-valuenow=\"50\""));
    assert!(html.contains("style=\"top:32%;\""));
    assert!(html.contains("class=\"scrollbar scrollbar--h\""));
    assert!(html.contains("style=\"left:16%;\""));
    // Empty state with action child.
    assert!(html.contains("class=\"empty-state\""));
    assert!(html.contains("No tasks yet"));
    assert!(html.contains("Create your first task."));
    assert!(html.contains("class=\"empty-actions\""));
    // Drawer overlay rendered at window level with scrim and labelled dialog.
    assert!(html.contains("class=\"drawer-scrim\""));
    assert!(html.contains("class=\"drawer-wrap\""));
    assert!(html.contains(
        "class=\"drawer\" role=\"dialog\" aria-modal=\"true\" aria-label=\"Filters &amp; view\""
    ));
    assert!(html.contains("FILTERS"));
    assert!(html.contains("Refine the table."));
}

#[test]
fn interactive_mode_embeds_client_script_and_action_hooks() {
    let mut toast = node("screens.Demo/toast", Role::Toast, "Deleted 1 task");
    toast.role = Role::Toast;
    let row = node("screens.Demo/table/row/1", Role::Row, "First item")
        .child(
            node("screens.Demo/table/row/1/title", Role::Cell, "Title")
                .value("First")
                .action(Action::SetText),
        )
        .child(
            node(
                "screens.Demo/table/row/1/priority",
                Role::Combobox,
                "Priority",
            )
            .value("High")
            .description("Options: Low, Normal, High"),
        );
    let table = node("screens.Demo/table", Role::Table, "Demo").children(vec![
        node(
            "screens.Demo/table/header/title",
            Role::ColumnHeader,
            "Title",
        )
        .action(Action::Click),
        node(
            "screens.Demo/table/header/priority",
            Role::ColumnHeader,
            "Priority",
        ),
        row,
    ]);
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screens.Demo", Role::Screen, "Demo")
                .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                .child(
                    node("screens.Demo/toolbar", Role::Toolbar, "Demo toolbar").child(
                        node("screens.Demo/toolbar/new", Role::Button, "Create item")
                            .action(Action::Click),
                    ),
                )
                .child(table)
                .child(toast),
        ),
    );

    let interactive = RenderOptions {
        interactive: true,
        ..RenderOptions::default()
    };
    let html = render_document(&tree, &interactive);
    assert!(html.contains("<body class=\"trel is-live\">"));
    assert!(html.contains("<script>"));
    assert!(html.contains("fetchWithTimeout('/action'"));
    assert!(html.contains(".inline-edit"));
    assert!(html.contains("data-options=\"Options: Low, Normal, High\""));
    assert!(html.contains("data-value=\"First\""));
    assert!(html.contains("class=\"toast\" role=\"status\" data-node=\"screens.Demo/toast\""));
    assert!(html.contains("class=\"trel is-live\"") || html.contains("trel is-live"));

    let static_html = render_document(&tree, &RenderOptions::default());
    assert!(static_html.contains("<body class=\"trel\">"));
    assert!(!static_html.contains("<script>"));
    assert!(!static_html.contains("fetch('/action'"));
}

#[test]
fn renders_extended_component_set_from_node_state() {
    let mut textarea = node("gallery/desc", Role::Textarea, "Description").value("Hello");
    textarea.state = NodeState {
        invalid: Some("Too short".into()),
        ..NodeState::default()
    };
    let card = node("gallery/card", Role::Card, "Components")
        .description("wide")
        .children(vec![
            node("gallery/btn", Role::Button, "Create task")
                .action(Action::Click)
                .busy(true),
            node("gallery/switch", Role::Switch, "Compact density").checked(true),
            node("gallery/radio", Role::Radio, "Normal").checked(true),
            textarea,
            node("gallery/tag", Role::Tag, "All")
                .selected(true)
                .description("ink"),
            node("gallery/progress", Role::Progress, "Build").value("64"),
            node("gallery/progress2", Role::Progress, "Sync"),
            node("gallery/spinner", Role::Spinner, "Loading").description("lg"),
            node("gallery/skeleton", Role::Skeleton, "Title")
                .description("title")
                .value("46%"),
            node("gallery/avatar", Role::Avatar, "Ada Lovelace"),
            node("gallery/tabs", Role::TabList, "Sections").children(vec![
                node("gallery/tab1", Role::Tab, "Overview").selected(true),
                node("gallery/tab2", Role::Tab, "Billing").enabled(false),
            ]),
            node("gallery/banner", Role::Banner, "Syncing")
                .description("inverse")
                .busy(true)
                .value("Timer effects run on the virtual clock."),
        ]);
    let tree = SemanticTree::new(
        node("app", Role::Window, "Trel").child(
            node("screens.Components", Role::Screen, "Components")
                .child(node(
                    "screens.Components/heading",
                    Role::Heading,
                    "Components",
                ))
                .child(card),
        ),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(
        "<h1 class=\"display\" data-node=\"screens.Components/heading\">Components</h1>"
    ));
    assert!(html.contains("class=\"card card--wide\""));
    assert!(html.contains("class=\"btn btn--primary is-loading\""));
    assert!(html.contains("class=\"btn-spinner\""));
    assert!(html.contains("aria-busy=\"true\""));
    assert!(html.contains("class=\"switch is-on\""));
    assert!(html.contains("role=\"switch\" aria-checked=\"true\""));
    assert!(html.contains("class=\"radio is-checked\""));
    assert!(html.contains("class=\"radio-dot\""));
    assert!(html.contains("class=\"textarea is-invalid\""));
    assert!(html.contains("Too short"));
    assert!(html.contains("class=\"tag is-selected\""));
    assert!(html.contains("aria-valuenow=\"64\""));
    assert!(html.contains("style=\"width:64%\""));
    assert!(html.contains("class=\"progress is-indeterminate\""));
    assert!(html.contains("class=\"spinner spinner--lg\""));
    assert!(html.contains("class=\"skeleton skeleton--title\""));
    assert!(html.contains("style=\"width:46%\""));
    assert!(html.contains("class=\"avatar\""));
    assert!(html.contains(">AL</span>"));
    assert!(html.contains("class=\"tabs\""));
    assert!(html.contains("aria-selected=\"true\""));
    assert!(html.contains("data-node=\"gallery/tab2\" disabled"));
    assert!(html.contains("class=\"banner banner--inverse is-busy\""));
    assert!(html.contains("banner-spinner"));
}

#[test]
fn renders_table_rows_badges_and_empty_state() {
    let header = |label: &str, sortable: bool| {
        let mut h = node(
            &format!("screens.Demo/table/header/{}", label.to_lowercase()),
            Role::ColumnHeader,
            label,
        );
        if sortable {
            h = h
                .action(Action::Click)
                .source("/patterns/Demo/table/columns/1");
        }
        h
    };
    let row = node("screens.Demo/table/row/1", Role::Row, "First item")
        .selected(true)
        .origin(Origin::app_data("store:demo"))
        .child({
            let mut c = node("screens.Demo/table/row/1/done", Role::Checkbox, "Done");
            c.state.checked = Some(true);
            c.action(Action::Click)
        })
        .child(
            node("screens.Demo/table/row/1/title", Role::Cell, "Title")
                .value("First <item>")
                .action(Action::SetText),
        )
        .child(
            node(
                "screens.Demo/table/row/1/priority",
                Role::Combobox,
                "Priority",
            )
            .value("High")
            .action(Action::SetValue),
        )
        .child(
            node("screens.Demo/table/row/1/due", Role::Cell, "Due")
                .value("2026-12-25")
                .action(Action::SetText),
        )
        .child(
            node("screens.Demo/table/row/1/edit", Role::Button, "Edit item").action(Action::Click),
        );
    let table = node("screens.Demo/table", Role::Table, "Demo").children(vec![
        header("Done", false),
        {
            let mut h = header("Title", true);
            h.value = Some("asc".into());
            h
        },
        header("Priority", true),
        header("Due", false),
        row,
    ]);
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screens.Demo", Role::Screen, "Demo")
                .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                .child(table),
        ),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains("First &lt;item&gt;"));
    assert!(!html.contains("First <item>"));
    assert!(html.contains("class=\"row is-selected\""));
    assert!(html.contains("class=\"badge\""));
    assert!(html.contains("dot--ink"));
    assert!(html.contains("class=\"checkbox is-checked\""));
    assert!(html.contains("cell-mono\""));
    assert!(html.contains("class=\"sort\""));
    assert!(html.contains("class=\"is-active\""));
    assert!(html.contains("1 row · 1 selected"));
    // Extra header cell for the action column keeps header/body column counts aligned.
    assert!(html.contains("<th scope=\"col\" class=\"col-action\" aria-hidden=\"true\"></th>"));

    let empty = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screens.Demo", Role::Screen, "Demo")
                .child(node("screens.Demo/heading", Role::Heading, "Demo"))
                .child(
                    node("screens.Demo/table", Role::Table, "Demo").children(vec![
                        header("Title", false),
                        node("screens.Demo/table/empty", Role::Status, "No items yet."),
                    ]),
                ),
        ),
    );
    let html = render_document(&empty, &RenderOptions::default());
    assert!(html.contains("class=\"empty-row\""));
    assert!(html.contains("No items yet."));
    assert!(html.contains("0 rows · 0 selected"));
}

#[test]
fn schema_driven_description_parsing_keeps_render_output() {
    let valid = node("grid", Role::Grid, "Grid").description("cols=3 gap=8");
    let parsed = valid.parse_props();
    assert!(parsed.is_valid());
    assert_eq!(parsed.u32("cols"), Some(3));
    assert_eq!(parsed.u32("gap"), Some(8));
    assert_eq!(parsed.prop("cols").unwrap().value, "3");

    let unknown = node("grid-extra", Role::Grid, "Grid").description("cols=3 gap=8 bogus=1 extra");
    let diagnostics = unknown.validate_props();
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[0].code(), "props/unknown-prop");
    assert_eq!(diagnostics[1].code(), "props/unknown-token");

    // Unknown tokens are ignored by the renderer exactly as before schema adoption.
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo")
            .child(node("screen", Role::Screen, "Demo").children(vec![valid, unknown])),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert_eq!(
        html.matches("grid-template-columns:repeat(3,minmax(0,1fr));gap:8px;")
            .count(),
        2
    );

    let input = node("email", Role::TextInput, "Email")
        .description("password maxlength=20 prefix=# Enter your email");
    assert!(input.validate_props().is_empty());
    let html = render_document(
        &SemanticTree::new(
            node("app", Role::Window, "Demo")
                .child(node("screen", Role::Screen, "Demo").child(input)),
        ),
        &RenderOptions::default(),
    );
    assert!(html.contains(r#"type="password""#));
    assert!(html.contains(r#"maxlength="20""#));
    assert!(html.contains(r#"<span class="trel-affix">#</span>"#));
    assert!(html.contains(r#"<span class="field-hint">Enter your email</span>"#));
    assert!(html.contains(r#"placeholder="Enter your email""#));
}

#[test]
fn typed_builders_render_and_validate_a_full_component_tree() {
    let table = TableBuilder::new("tasks", "Tasks")
        .sticky()
        .dense()
        .page_slice(1, 5)
        .column(
            ColumnHeaderBuilder::new("tasks/header/title", "Title")
                .width(160)
                .sortable(true)
                .sort_direction(SortDirection::Asc),
        )
        .row(
            RowBuilder::new("tasks/row/1", "Row 1")
                .selected(true)
                .depth(1)
                .cell(
                    CellBuilder::new("tasks/row/1/title", "Title")
                        .value("Ship the component API")
                        .editable(true),
                ),
        )
        .empty("No tasks");

    let dialog = DialogBuilder::new("dialog.Form", "Create task")
        .text_input(
            TextInputBuilder::new("dialog.Form/title", "Title")
                .value("Ship")
                .hint("Task title")
                .max_length(80)
                .required(true),
        )
        .textarea(TextareaBuilder::new("dialog.Form/notes", "Notes").hint("Details"))
        .combobox(
            ComboboxBuilder::new("dialog.Form/priority", "Priority")
                .value("High")
                .options(["Low", "Normal", "High"])
                .on_select(),
        )
        .checkbox(
            CheckboxBuilder::new("dialog.Form/done", "Done")
                .checked(false)
                .on_click(),
        )
        .switch(
            SwitchBuilder::new("dialog.Form/notify", "Notify")
                .checked(true)
                .on_click(),
        )
        .cancel_button("Cancel")
        .save_button("Save");

    let table_tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo")
                .child(node("screen/heading", Role::Heading, "Demo"))
                .child(table.build()),
        ),
    );
    assert!(
        validate_tree_props(&table_tree).is_empty(),
        "unexpected table schema issues: {:?}",
        validate_tree_props(&table_tree)
    );
    let table_html = render_document(&table_tree, &RenderOptions::default());
    assert!(table_html.contains(r#"class="table table--sticky table--dense""#));
    assert!(table_html.contains(r#"<col style="width:160px">"#));
    assert!(table_html.contains("row--tree"));
    assert!(table_html.contains("Ship the component API"));

    let tree = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
        node("screen", Role::Screen, "Demo")
            .child(node("screen/heading", Role::Heading, "Demo"))
            .children(vec![
                GridBuilder::new("grid", "Grid")
                    .cols(2)
                    .gap(12)
                    .child(
                        StackBuilder::new("stack", "Stack")
                            .center()
                            .child(
                                ButtonBuilder::new("screen/toolbar/new", "Create task")
                                    .small()
                                    .on_click(),
                            )
                            .child(
                                IconButtonBuilder::new("screen/search", "Search")
                                    .icon("search")
                                    .primary()
                                    .on_click(),
                            ),
                    )
                    .child(
                        BadgeBuilder::new("badge", "New")
                            .value("3")
                            .accent()
                            .build(),
                    )
                    .build(),
                PaddingBuilder::new("pad", "Padded")
                    .all(8)
                    .child(
                        RowBuilder::new("layout-row", "Row")
                            .child(ButtonBuilder::new("row/cancel", "Cancel").on_click()),
                    )
                    .build(),
                SwitchBuilder::new("screen/notify", "Notify")
                    .checked(true)
                    .copy("Email me")
                    .on_click()
                    .build(),
                ToastBuilder::new("toast", "Saved")
                    .dismissible()
                    .action_button("toast/undo", "Undo")
                    .build(),
            ]),
        dialog.build(),
    ]));

    let issues = validate_tree_props(&tree);
    assert!(issues.is_empty(), "unexpected schema issues: {issues:?}");

    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(r#"class="btn btn--primary btn--sm""#));
    assert!(html.contains(r#"class="icon-btn icon-btn--primary""#));
    assert!(html.contains("grid-template-columns:repeat(2,minmax(0,1fr));gap:12px;"));
    assert!(html.contains("padding:8px 8px 8px 8px;"));
    assert!(html.contains(r#"<div class="g-row" data-node="layout-row">"#));
    assert!(html.contains("trel-badge--accent"));
    assert!(html.contains(r#"class="toast" role="status""#));
    assert!(html.contains(r#"class="dialog" role="dialog""#));
    assert!(html.contains(r#"maxlength="80""#));
    assert!(html.contains(r#"class="switch is-on""#));
    assert!(html.contains(r#"class="checkbox is-checked""#));
    assert!(html.contains(r#"class="checkbox""#));
    assert!(html.contains("Options: Low, Normal, High"));
    assert!(html.contains(r#"class="select""#));
    assert!(html.contains("Details"));
}

#[test]
fn interactive_client_morphs_dom_and_preserves_focus_selection_scroll_and_inputs() {
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screens.Demo", Role::Screen, "Demo")
                .child(
                    node("title", Role::TextInput, "Title")
                        .value("Draft")
                        .action(Action::SetText),
                )
                .child(node("notes", Role::Textarea, "Notes").value("Line one")),
        ),
    );
    let live = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    // Incremental DOM morphing replaces the old full-body innerHTML swap.
    assert!(live.contains("new DOMParser().parseFromString(html, 'text/html')"));
    assert!(live.contains("function morphChildren(fromParent, toParent)"));
    assert!(live.contains("function morphNode(from, to)"));
    assert!(live.contains("function syncControlState(from, to)"));
    assert!(live.contains("function syncAttributes(from, to)"));
    assert!(live.contains("function keyOf(node)"));
    assert!(live.contains("document.body.className = doc.body.className"));
    assert!(!live.contains("document.body.innerHTML"));
    // Focus, caret/selection, scroll, dirty inputs and open native elements survive updates.
    assert!(live.contains("function captureFocus()"));
    assert!(live.contains("function captureScroll()"));
    assert!(live.contains("function restoreScroll(snapshot)"));
    assert!(live.contains("const pending = new Map();"));
    assert!(live.contains("selectionStart"));
    assert!(live.contains("selectionEnd"));
    assert!(live.contains("setSelectionRange(start, end"));
    assert!(live.contains("window.scrollTo(snapshot.x, snapshot.y)"));
    assert!(live.contains("el.scrollTop = item.top"));
    assert!(live.contains("el.scrollLeft = item.left"));
    assert!(live.contains("from.checked = to.hasAttribute('checked')"));
    assert!(live.contains("const skipValue = !!(nodeKey && pending.has(nodeKey));"));
    assert!(live.contains("entry.committed"));
    assert!(live.contains("data-trel-finished"));
    // Structured error bar styling and semantics are part of the rendered document.
    assert!(live.contains(".live-error-code"));
    assert!(live.contains(".live-error-message"));

    let static_html = render_document(&tree, &RenderOptions::default());
    assert!(!static_html.contains("function morphChildren"));
}

#[test]
fn interactive_client_manages_modal_focus_trap_background_and_restore() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
                node("screen", Role::Screen, "Demo")
                    .child(node("open", Role::Button, "New").action(Action::Click)),
                node("dialog.Form", Role::Dialog, "Create item").children(vec![
                    node("dialog.Form/title", Role::TextInput, "Title"),
                    node("dialog.Form/cancel", Role::Button, "Cancel").action(Action::Click),
                    node("dialog.Form/primary", Role::Button, "Save").action(Action::Click),
                ]),
            ]));
    let live = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    // Modal detection is driven by ARIA roles/modal state, with class fallbacks.
    assert!(live.contains(r#"'[role="dialog"][aria-modal="true"]'"#));
    assert!(live.contains(r#"'[role="alertdialog"][aria-modal="true"]'"#));
    assert!(live.contains(r#".trel-command[role="dialog"]"#));
    assert!(live.contains("function activeModal()"));
    assert!(live.contains("function modalKey(modal)"));
    // Background elements become inert and aria-hidden, then are restored.
    assert!(live.contains("function syncModalBackground(modal)"));
    assert!(live.contains("el.setAttribute('inert', '')"));
    assert!(live.contains("el.setAttribute('aria-hidden', 'true')"));
    assert!(live.contains("el.removeAttribute('inert')"));
    assert!(live.contains("el.removeAttribute('aria-hidden')"));
    assert!(live.contains("backgroundState"));
    // Initial focus, Tab trap, Esc close and focus restoration to the opener.
    assert!(live.contains("function focusInitial(modal)"));
    assert!(live.contains("function rememberTrigger(target)"));
    assert!(live.contains("function restoreTriggerFocus()"));
    assert!(live.contains("function trapFocus(event, modal)"));
    assert!(live.contains("function findCloseControl(modal)"));
    assert!(live.contains("function applyModalState(options)"));
    assert!(live.contains("modal.contains(active)"));
    assert!(live.contains("event.shiftKey"));
    assert!(live.contains("data-node$=\"/cancel\""));
    assert!(live.contains("document.addEventListener('focusin'"));
    // Server-rendered modals keep root ARIA markup used by the client.
    assert!(live.contains(r#"role="dialog" aria-modal="true" aria-label="Create item""#));
}

#[test]
fn interactive_client_handles_calendar_rating_carousel_and_generic_keyboard_actions() {
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo")
                .child(
                    node("date", Role::DatePicker, "Due date")
                        .value("2026-12-25")
                        .action(Action::SetValue),
                )
                .child(
                    node("rating", Role::Rating, "Rating")
                        .value("3")
                        .action(Action::SetValue),
                )
                .child(
                    node("carousel", Role::Carousel, "Slides")
                        .value("1")
                        .action(Action::SetValue)
                        .children(vec![
                            node("slide1", Role::Text, "Slide 1"),
                            node("slide2", Role::Text, "Slide 2"),
                        ]),
                ),
        ),
    );
    let live = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    // DatePicker day grid is a real button grid with set-value semantics.
    assert!(live.contains(
            r#"class="trel-cal-day is-selected" type="button" data-node="date" data-trel-action="set-value" data-trel-arg="2026-12-25" aria-label="2026-12-25" aria-current="date""#
        ));
    // Rating stars and carousel controls expose set-value with the owning node and arg.
    assert!(live.contains(
            r#"class="trel-star is-active" type="button" data-node="rating" data-trel-action="set-value" data-trel-arg="3" aria-label="3 of 5""#
        ));
    assert!(live.contains(
            r#"class="trel-carousel-nav" type="button" data-node="carousel" data-trel-action="set-value""#
        ));
    assert!(live.contains(
            r#"class="trel-carousel-dot is-active" type="button" data-node="carousel" data-trel-action="set-value" data-trel-arg="1""#
        ));
    // Keyboard handlers cover date grid arrows/Enter/Escape, rating, carousel and generic activation.
    assert!(live.contains("function handleDatePickerKeys(event, target)"));
    assert!(live.contains("target.matches('.trel-cal-day, .trel-cal-nav')"));
    assert!(live.contains("event.key === 'ArrowLeft'"));
    assert!(live.contains("event.key === 'ArrowRight'"));
    assert!(live.contains("event.key === 'ArrowUp'"));
    assert!(live.contains("event.key === 'ArrowDown'"));
    assert!(live.contains("event.key === 'PageUp'"));
    assert!(live.contains("event.key === 'PageDown'"));
    assert!(live.contains("event.key === 'Home'"));
    assert!(live.contains("event.key === 'End'"));
    assert!(live.contains("event.key === 'Escape'"));
    assert!(live.contains("function handleRatingKeys(event, target)"));
    assert!(live.contains("stars[nextIndex].click()"));
    assert!(live.contains("function handleCarouselKeys(event, target)"));
    assert!(live.contains("nav.click()"));
    assert!(live.contains("function activateControl(target, event)"));
    assert!(live.contains("function isClickableControl(target)"));
    // Native buttons not previously covered by the click delegate now activate too.
    assert!(live.contains(".th-btn"));
    assert!(live.contains(".trel-crumb"));
    assert!(live.contains(".tab, .trel-nav-item"));
    assert!(live.contains("target.matches('[data-trel-action]')"));
    assert!(live.contains("target.getAttribute('role') === 'button'"));
    assert!(live.contains("target.matches('button, input, textarea, select, a[href]')"));
}

#[test]
fn interactive_client_reports_structured_errors_and_guards_stale_responses() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let live = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            preview_token: Some("secret-token".into()),
            ..RenderOptions::default()
        },
    );
    assert!(live.contains("async function postAction(node, action, arg)"));
    assert!(live.contains("async function reloadPage()"));
    assert!(live.contains("function fetchWithTimeout(url, options)"));
    assert!(live.contains("new AbortController()"));
    assert!(live.contains("error.name === 'AbortError'"));
    assert!(live.contains("const okStatus = typeof response.ok === 'boolean'"));
    assert!(live.contains("await response.text()"));
    assert!(live.contains("JSON.parse(text)"));
    assert!(live.contains("function errorFromPayload(data, response, status)"));
    assert!(live.contains("code: 'preview/http-' + status"));
    assert!(live.contains("code: 'preview/invalid-response'"));
    assert!(live.contains("code: 'preview/network'"));
    assert!(live.contains("code: 'preview/timeout'"));
    assert!(live.contains("code: 'preview/no-html'"));
    assert!(live.contains("if (seq < appliedSeq) return false;"));
    assert!(live.contains("const seq = ++requestSeq;"));
    assert!(live.contains("const queue = [];"));
    assert!(live.contains("box.setAttribute('role', 'alert')"));
    assert!(live.contains("box.setAttribute('aria-live', 'assertive')"));
    assert!(live.contains("box.setAttribute('data-error-code', code)"));
    assert!(live.contains("codeEl.className = 'live-error-code'"));
    assert!(live.contains("messageEl.className = 'live-error-message'"));
    assert!(live.contains("async function drain()"));
    assert!(live.contains("showError({ code: 'preview/client'"));
}

#[test]
fn preview_is_self_contained_without_external_font_links() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let html = render_document(&tree, &RenderOptions::default());
    assert!(!html.contains("fonts.googleapis.com"));
    assert!(!html.contains("fonts.gstatic.com"));
    assert!(!html.contains("<link rel=\"preconnect\""));
    assert!(html.contains("--font-body: 'Geist'"));
    // Opting in restores the remote stylesheet links for callers that want them.
    let linked = render_document(
        &tree,
        &RenderOptions {
            external_fonts: true,
            ..RenderOptions::default()
        },
    );
    assert!(linked.contains("<link rel=\"preconnect\" href=\"https://fonts.googleapis.com\">"));
    assert!(linked.contains("https://fonts.googleapis.com/css2?family=Geist"));
}

#[test]
fn custom_theme_tokens_and_extra_css_are_emitted() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let custom = trel_theme::Theme::overrides_from_toml(
        r##"
[color]
canvas = "#101010"
accent_dot = "#FF5500"
[font]
display = "Georgia, serif"
"##,
    )
    .unwrap();
    let html = render_document(
        &tree,
        &RenderOptions {
            theme_tokens: Some(custom),
            extra_css: ".custom-rule { color: red; }\n</style><script>alert(1)</script>".into(),
            ..RenderOptions::default()
        },
    );
    assert!(html.contains("--bg-canvas: #101010;"));
    assert!(html.contains("--accent-dot: #FF5500;"));
    assert!(html.contains("--font-display: Georgia, serif;"));
    assert!(html.contains("--bg-subtle: #FAFAFA;"));
    // Dark variables still override the light set when body.trel--dark is active.
    assert!(html.contains("body.trel--dark"));
    assert!(html.contains("--bg-canvas: #0A0A0A;"));
    // Extra CSS lands after the base stylesheet, with `</style>` neutralized.
    assert!(html.contains(".custom-rule { color: red; }"));
    assert!(html.contains("<\\/style><script>alert(1)<\\/script>"));
    assert_eq!(html.matches("</style>").count(), 1);
    assert!(!html.contains("</style><script>"));
    assert!(html.find(".custom-rule").unwrap() > html.find(".page {").unwrap());
}

#[test]
fn custom_dark_tokens_drive_the_dark_block_and_auto_media_query() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let custom = trel_theme::Theme::from_toml(
        r##"
extends = "light"
[color]
canvas = "#F7F1E3"
accent_ink = "#111111"
[dark.color]
canvas = "#101820"
ink = "#F2F4F7"
accent_dot = "#FF5500"
[dark.shadow]
dialog = "0 16px 40px rgba(0, 0, 0, 0.7)"
"##,
    )
    .unwrap();
    let dark_html = render_document(
        &tree,
        &RenderOptions {
            theme: Some("dark".into()),
            theme_tokens: Some(custom.clone()),
            ..RenderOptions::default()
        },
    );
    assert!(dark_html.contains("<meta name=\"color-scheme\" content=\"dark\">"));
    assert!(dark_html.contains(r#"<body class="trel trel--dark">"#));
    let dark_block = &dark_html[dark_html.find("body.trel--dark").unwrap()..];
    assert!(dark_block.contains("--bg-canvas: #101820;"));
    assert!(dark_block.contains("--ink-primary: #F2F4F7;"));
    assert!(dark_block.contains("--accent-dot: #FF5500;"));
    assert!(dark_block.contains("--shadow-dialog: 0 16px 40px rgba(0, 0, 0, 0.7);"));
    // Light tokens keep the custom light values in :root.
    let root_block = &dark_html[..dark_html.find("body.trel--dark").unwrap()];
    assert!(root_block.contains("--bg-canvas: #F7F1E3;"));
    assert!(root_block.contains("--accent-ink: #111111;"));

    let auto_html = render_document(
        &tree,
        &RenderOptions {
            theme: Some("auto".into()),
            theme_tokens: Some(custom),
            ..RenderOptions::default()
        },
    );
    assert!(auto_html.contains("<meta name=\"color-scheme\" content=\"light dark\">"));
    assert!(auto_html.contains("@media (prefers-color-scheme: dark) {"));
    assert!(auto_html.contains("  :root {\n    color-scheme: dark;"));
    assert!(auto_html.contains("    --bg-canvas: #101820;"));
    assert!(auto_html.contains(r#"<body class="trel">"#));
    assert!(!auto_html.contains(r#"<body class="trel trel--dark">"#));
}

#[test]
fn theme_css_variables_and_component_overrides_are_emitted_safely() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let custom = trel_theme::Theme::from_toml(
        r##"
extends = "light"
[css]
brand = "#B45309"
[dark.css]
brand = "#F59E0B"
[component.button]
background = "#B45309"
border_radius = "10px"
[dark.component.button]
background = "#F59E0B"
[component.input]
border_color = "#B45309"
"##,
    )
    .unwrap();
    let html = render_document(
        &tree,
        &RenderOptions {
            theme: Some("auto".into()),
            theme_tokens: Some(custom),
            extra_css: ".caller { color: blue; }".into(),
            ..RenderOptions::default()
        },
    );
    assert!(html.contains("--trel-brand: #B45309;"));
    assert!(html.contains("--trel-brand: #F59E0B;"));
    assert!(html.contains(".btn {\n  background: #B45309;\n  border-radius: 10px;\n}"));
    assert!(html.contains("body.trel--dark .btn {\n  background: #F59E0B;\n}"));
    assert!(html.contains("@media (prefers-color-scheme: dark) {\n  .btn {"));
    assert!(html.contains(".input, .textarea, .select {\n  border-color: #B45309;\n}"));
    // Theme CSS lands after the base sheet and before caller extra CSS.
    let base_pos = html.find(".page {").unwrap();
    let override_pos = html.find(".btn {\n  background: #B45309;").unwrap();
    let caller_pos = html.find(".caller {").unwrap();
    assert!(base_pos < override_pos && override_pos < caller_pos);
    assert_eq!(html.matches("</style>").count(), 1);

    // A theme trying to break out of the style element or fetch a URL is rejected.
    let error = trel_theme::Theme::from_toml(
        "extends = \"light\"\n[component.button]\nbackground = \"red } </style><script>\"\n",
    )
    .unwrap_err();
    assert!(error.to_string().contains("unsafe"));
}

#[test]
fn multiselect_builder_on_select_renders_clickable_collapsed_trigger() {
    let multi = MultiSelectBuilder::new("multi", "Priority")
        .expanded(false)
        .on_select()
        .child(
            CheckboxBuilder::new("multi/high", "High")
                .checked(true)
                .on_click(),
        )
        .try_build()
        .unwrap();
    assert_eq!(multi.actions, vec![Action::Click]);
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(node("screen", Role::Screen, "Demo").child(multi)),
    );
    assert!(validate_tree_props(&tree).is_empty());
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(
        r#"data-node="multi" data-trel-action="click" aria-labelledby="n-multi-label" aria-haspopup="listbox" aria-expanded="false""#
    ));
    assert!(html.contains(r#"data-selected-count="1""#));
    assert!(html.contains(r#"<span class="select-value">High</span>"#));
}

#[test]
fn base_stylesheet_uses_theme_variables_instead_of_literal_colors() {
    let css = crate::css::BASE_CSS;
    assert!(!css.contains("rgba("));
    assert!(!css.contains("rgb("));
    assert!(!css.contains('#'));
    // Every `var(--name)` reference resolves to a built-in token (or the inline tree
    // depth variable) so custom light/dark themes stay consistent across components.
    let theme = trel_theme::Theme::light();
    let mut rest = css;
    let mut seen = 0usize;
    while let Some(start) = rest.find("var(--") {
        rest = &rest[start + "var(--".len()..];
        let end = rest
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
            .unwrap_or(rest.len());
        let name = &rest[..end];
        seen += 1;
        if name != "depth" {
            assert!(
                theme.get(&format!("--{name}")).is_some(),
                "unresolved CSS variable --{name}"
            );
        }
    }
    assert!(seen > 50, "expected base CSS to reference theme variables");
    // Layout spacing uses the --space-* scale (including padding/margin optical
    // offsets expressed as calc over tokens), never hardcoded pixel values.
    for property in [
        "gap:",
        "row-gap:",
        "column-gap:",
        "padding:",
        "padding-top:",
        "padding-right:",
        "padding-bottom:",
        "padding-left:",
        "margin:",
        "margin-top:",
        "margin-right:",
        "margin-bottom:",
        "margin-left:",
    ] {
        for (index, _) in css.match_indices(property) {
            let after = &css[index + property.len()..];
            let value = after.split([';', '}']).next().unwrap_or("").trim();
            assert!(
                !value.contains("px"),
                "hardcoded spacing `{property} {value}` in base CSS"
            );
            let zero_or_auto = value
                .split_whitespace()
                .all(|part| matches!(part, "0" | "auto"));
            assert!(
                zero_or_auto || value.contains("var(--space-"),
                "spacing `{property} {value}` must use a --space-* token"
            );
        }
    }
    // Shadows and radii tokenized by important hardcoded usages are present.
    for needle in [
        "var(--scrim)",
        "var(--shadow-toast)",
        "var(--shadow-drawer)",
        "var(--shadow-sheet)",
        "var(--focus-ring)",
        "var(--accent-halo)",
        "var(--video-canvas)",
        "calc(var(--radius-sm) / 2)",
    ] {
        assert!(css.contains(needle), "missing `{needle}` in base CSS");
    }
}

#[test]
fn gallery_preview_trees_all_pass_schema_validation() {
    for (name, tree) in crate::gallery::all_trees() {
        let issues = validate_tree_props(&tree);
        assert!(
            issues.is_empty(),
            "gallery tree `{name}` has schema issues: {issues:#?}"
        );
        let html = render_document(&tree, &RenderOptions::default());
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(!html.contains("data-trel-prop-diagnostics"));
        assert!(
            render_document_checked(&tree, &RenderOptions::default()).is_ok(),
            "checked render rejected gallery tree `{name}`"
        );
    }
}

#[test]
fn strict_props_reports_structured_diagnostics_without_changing_default_rendering() {
    let invalid = SemanticTree::new(node("app", Role::Window, "Demo").child(
        node("screen", Role::Screen, "Demo").children(vec![
                node("grid", Role::Grid, "Grid")
                    .description("cols=99 bogus=1 <script>alert(1)</script>"),
                node("button", Role::Button, ""),
            ]),
    ));
    // Default mode stays tolerant and byte-compatible with earlier releases.
    let default_options = RenderOptions::default();
    assert!(!default_options.strict_props);
    let default_html = render_document(&invalid, &default_options);
    assert!(default_html.contains("<!DOCTYPE html>"));
    assert!(default_html.contains("grid-template-columns:repeat(12,minmax(0,1fr));"));
    assert!(!default_html.contains("data-trel-prop-diagnostics"));

    // Checked rendering returns the structured issue list instead of page HTML.
    let issues = render_document_checked(&invalid, &default_options).unwrap_err();
    let codes: Vec<_> = issues.iter().map(|issue| issue.diagnostic.code()).collect();
    assert!(codes.contains(&"props/out-of-range"));
    assert!(codes.contains(&"props/unknown-prop"));
    assert!(codes.contains(&"props/unknown-token"));
    assert!(codes.contains(&"props/missing-field"));

    // Strict mode renders a self-contained diagnostics document with escaped content.
    let strict_html = render_document(
        &invalid,
        &RenderOptions {
            strict_props: true,
            ..RenderOptions::default()
        },
    );
    assert!(strict_html.contains("data-trel-prop-diagnostics=\"true\""));
    assert!(strict_html.contains("data-code=\"props/out-of-range\""));
    assert!(strict_html.contains("data-code=\"props/unknown-prop\""));
    assert!(strict_html.contains("data-code=\"props/unknown-token\""));
    assert!(strict_html.contains("data-code=\"props/missing-field\""));
    assert!(!strict_html.contains("grid-template-columns:repeat(12"));
    assert!(!strict_html.contains("<script>alert(1)</script>"));
    assert!(strict_html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));

    let rendered_diagnostics = render_prop_diagnostics_html(&issues);
    assert!(rendered_diagnostics.contains("data-role=\"grid\""));
    assert!(rendered_diagnostics.contains("data-node-id=\"button\""));

    // Valid trees have identical default/strict output and pass checked rendering.
    let valid = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo")
                .child(node("grid", Role::Grid, "Grid").description("cols=3 gap=8")),
        ),
    );
    let default_valid = render_document(&valid, &RenderOptions::default());
    let strict_valid = render_document(
        &valid,
        &RenderOptions {
            strict_props: true,
            ..RenderOptions::default()
        },
    );
    assert_eq!(default_valid, strict_valid);
    assert_eq!(
        render_document_checked(&valid, &RenderOptions::default()).unwrap(),
        default_valid
    );
}

#[test]
fn strict_props_rejects_semantic_out_of_range_values() {
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo")
                .child(node("grid", Role::Grid, "Grid").value("20"))
                .child(node("scroll", Role::Scrollbar, "Scroll").value("1.5")),
        ),
    );
    // Default mode stays tolerant and clamps the grid fallback columns to 12.
    let default_html = render_document(&tree, &RenderOptions::default());
    assert!(default_html.contains("repeat(12,minmax(0,1fr))"));
    assert!(!default_html.contains("data-trel-prop-diagnostics"));

    let issues = render_document_checked(&tree, &RenderOptions::default()).unwrap_err();
    assert_eq!(issues.len(), 2);
    assert_eq!(issues[0].node_id, "grid");
    assert_eq!(issues[0].diagnostic.code(), "props/out-of-range");
    assert!(issues[0].diagnostic.message.contains("1..=12"));
    assert_eq!(issues[1].node_id, "scroll");
    assert_eq!(issues[1].diagnostic.code(), "props/out-of-range");
    assert!(issues[1].diagnostic.message.contains("0..=1"));

    let strict_html = render_document(
        &tree,
        &RenderOptions {
            strict_props: true,
            ..RenderOptions::default()
        },
    );
    assert!(strict_html.contains("data-trel-prop-diagnostics=\"true\""));
    assert!(strict_html.contains("data-code=\"props/out-of-range\""));
    assert!(strict_html.contains("1..=12"));
    assert!(strict_html.contains("0..=1"));
    assert!(!strict_html.contains("repeat(12,minmax(0,1fr))"));

    // In-range numeric boundaries pass checked and strict rendering.
    let valid = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo")
                .child(node("grid", Role::Grid, "Grid").value("12"))
                .child(node("scroll", Role::Scrollbar, "Scroll").value("1")),
        ),
    );
    assert!(render_document_checked(&valid, &RenderOptions::default()).is_ok());
    let strict_valid = render_document(
        &valid,
        &RenderOptions {
            strict_props: true,
            ..RenderOptions::default()
        },
    );
    assert!(!strict_valid.contains("data-trel-prop-diagnostics"));
    assert!(strict_valid.contains("repeat(12,minmax(0,1fr))"));
}

#[test]
fn renderer_token_parsing_matches_schema_flags_and_mixed_free_text() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo").child(
        node("screen", Role::Screen, "Demo").children(vec![
            node("button", Role::Button, "Small").description("small ⌘E"),
            node("list-item", Role::ListItem, "Row").description("swipe gap=8 detail copy"),
            node("card", Role::Card, "Card").description("wide"),
            node("separator", Role::Separator, "").description("vertical"),
        ]),
    ));
    assert!(validate_tree_props(&tree).is_empty());
    // `small` is a declared Button flag even when menu meta free text follows it.
    assert_eq!(
        node("button", Role::Button, "Small")
            .description("small ⌘E")
            .parse_props()
            .flags,
        vec!["small"]
    );
    let list_item_node =
        node("list-item", Role::ListItem, "Row").description("swipe gap=8 detail copy");
    let list_item = list_item_node.parse_props();
    assert_eq!(list_item.free_text, "detail copy");
    assert!(list_item.has_flag("swipe"));
    assert_eq!(list_item.u32("gap"), Some(8));

    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains("btn btn--secondary btn--sm"));
    assert!(html.contains("stack-item stack-item--swipe"));
    assert!(html.contains("<p class=\"stack-item-desc\">detail copy</p>"));
    assert!(html.contains("card card--wide"));
    assert!(html.contains("separator separator--v"));
}

#[test]
fn renders_real_widget_interaction_and_accessibility_contracts() {
    let upload_drag = node("upload-drag", Role::Upload, "Drop <files>")
        .description("or browse")
        .actions(&[Action::Drag, Action::Click]);
    let upload_click = node("upload-click", Role::Upload, "Choose").action(Action::Click);
    let upload_none = node("upload-none", Role::Upload, "Static");

    let tag = node("tag", Role::TagInput, "Labels")
        .value("alpha, beta")
        .description("Add label")
        .action(Action::SetText);
    let tag_none = node("tag-none", Role::TagInput, "Labels").value("alpha");

    let masked = node("masked", Role::MaskedInput, "Phone")
        .description("(XXX) XXX-XXXX")
        .action(Action::SetText);
    let masked_none = node("masked-none", Role::MaskedInput, "Phone");

    let otp = node("otp", Role::OtpInput, "Code")
        .value("123")
        .description("length=6")
        .action(Action::SetText);
    let otp_none = node("otp-none", Role::OtpInput, "Code");

    let mut collapsed = node("tree-root", Role::ListItem, "Root");
    collapsed.state.expanded = Some(false);
    collapsed.children = vec![node("tree-child", Role::ListItem, "Child")];
    let tree = node("tree", Role::TreeView, "Tree").child(collapsed);

    let popover = node("popover", Role::Popover, "Details").description("Popover body");
    let hovercard = node("hovercard", Role::HoverCard, "Preview").description("Hover body");
    let command = node("command", Role::CommandPalette, "")
        .description("Run a command")
        .child(node("command-item", Role::Button, "Create task").action(Action::Click));
    let context = node("context", Role::ContextMenu, "Actions")
        .child(node("ctx-item", Role::Button, "Rename").action(Action::Click));

    let mut multi_closed = node("multi", Role::MultiSelect, "Priority").action(Action::Click);
    multi_closed.state.expanded = Some(false);
    multi_closed.children = vec![node("multi-high", Role::Checkbox, "High")
        .checked(true)
        .action(Action::Click)];
    let mut multi_none = node("multi-none", Role::MultiSelect, "Priority");
    multi_none.state.expanded = Some(false);
    multi_none.children = vec![node("multi-low", Role::Checkbox, "Low")];

    let tabs = node("tabs", Role::TabList, "Sections").children(vec![
        node("tab-1", Role::Tab, "One").selected(true),
        node("tab-2", Role::Tab, "Two"),
    ]);
    let segmented = node("seg", Role::SegmentedButton, "View").children(vec![
        node("seg-1", Role::Button, "List").selected(true),
        node("seg-2", Role::Button, "Board"),
    ]);
    let rating = node("rating", Role::Rating, "Rating").value("3");
    let toast = node("toast", Role::Toast, "Saved");

    let tree_model = SemanticTree::new(node("app", Role::Window, "Demo").children(vec![
        node("screen", Role::Screen, "Demo").children(vec![
            upload_drag,
            upload_click,
            upload_none,
            tag,
            tag_none,
            masked,
            masked_none,
            otp,
            otp_none,
            tree,
            popover,
            hovercard,
            command,
            context,
            multi_closed,
            multi_none,
            tabs,
            segmented,
            rating,
        ]),
        toast,
    ]));
    let html = render_document(&tree_model, &RenderOptions::default());

    // Upload: declared Drag wins, Click falls back, no action means no picker/request hook.
    assert!(html.contains(
        r#"data-node="upload-drag" data-trel-upload data-trel-action="drag" tabindex="0""#
    ));
    assert!(html.contains(r#"<span class="trel-upload-title">Drop &lt;files&gt;</span>"#));
    assert!(html.contains(r#"type="file" multiple data-trel-upload-input"#));
    assert!(html.contains(
        r#"data-node="upload-click" data-trel-upload data-trel-action="click" tabindex="0""#
    ));
    assert!(html.contains(r#"data-node="upload-none" data-trel-upload>"#));
    assert!(!html.contains(r#"data-node="upload-none" data-trel-action="#));
    assert_eq!(html.matches("data-trel-upload-input").count(), 2);

    // TagInput: remove buttons carry the resulting comma list; field carries set-text only when declared.
    assert!(html.contains(r#"data-trel-tag-input data-tags="alpha, beta""#));
    assert!(html.contains(r#"data-tag="alpha""#));
    assert!(html.contains(r#"data-tag="beta""#));
    assert!(html.contains(r#"data-node="tag" data-trel-action="set-text" data-trel-arg="beta" aria-label="Remove alpha""#));
    assert!(html.contains(r#"data-node="tag" data-trel-action="set-text" data-trel-arg="alpha" aria-label="Remove beta""#));
    assert!(html.contains(r#"data-node="tag" data-trel-action="set-text"></div>"#));
    assert!(!html.contains(r#"data-node="tag-none" data-trel-action="#));
    assert!(!html.contains(r#"data-trel-arg="alpha" aria-label="Remove alpha""#));

    // MaskedInput / OtpInput expose formatting metadata and only emit declared set-text hooks.
    assert!(html.contains(
        r#"maxlength="14" inputmode="numeric" data-mask="(XXX) XXX-XXXX" data-trel-masked data-node="masked" data-trel-action="set-text""#
    ));
    assert!(html.contains(r#"data-trel-masked data-node="masked-none">"#));
    assert!(html.contains(
        r#"data-otp data-otp-length="6" data-trel-otp data-node="otp" data-trel-action="set-text""#
    ));
    assert!(html.contains(r#"data-trel-otp data-node="otp-none">"#));

    // TreeView: roving tabindex, aria-level and collapsed groups rendered hidden (still expandable locally).
    assert!(html.contains(
        r#"class="trel-tree" role="tree" aria-label="Tree" data-node="tree" data-trel-tree>"#
    ));
    assert!(html.contains(
        r#"id="n-tree-root" tabindex="0" aria-level="1" data-node="tree-root" data-trel-tree-item aria-expanded="false""#
    ));
    assert!(html.contains(r#"class="trel-tree-group" role="group" hidden>"#));
    assert!(html.contains(
        r#"id="n-tree-child" tabindex="-1" aria-level="2" data-node="tree-child" data-trel-tree-item>"#
    ));

    // Popover/HoverCard toggles and CommandPalette modal/combobox semantics.
    assert!(html.contains(
        r#"role="dialog" tabindex="0" data-trel-popover="click" data-trel-popover-open="false""#
    ));
    assert!(html.contains(
        r#"role="dialog" tabindex="0" data-trel-popover="hover" data-trel-popover-open="false""#
    ));
    assert!(html.contains(
        r#"class="trel-command" role="dialog" aria-modal="true" aria-label="Command palette" data-node="command" data-trel-command"#
    ));
    assert!(html.contains(
        r#"role="combobox" aria-expanded="true" aria-autocomplete="list" aria-controls="n-command-list" aria-activedescendant="""#
    ));
    assert!(html.contains(
        r#"class="trel-command-list" id="n-command-list" role="menu" aria-label="Command palette" data-trel-command-list"#
    ));
    assert!(html.contains(
        r#"id="n-command-item" type="button" role="menuitem" tabindex="-1" data-trel-command-item data-node="command-item""#
    ));
    assert!(
        html.contains(r#"class="trel-menu trel-menu--context" data-trel-context-menu role="menu""#)
    );

    // MultiSelect: closed trigger only emits click when declared; open list carries group semantics.
    assert!(html.contains(
        r#"data-node="multi" data-trel-action="click" aria-labelledby="n-multi-label" aria-haspopup="listbox" aria-expanded="false""#
    ));
    assert!(html.contains(
        r#"data-node="multi-none" aria-labelledby="n-multi-none-label" aria-haspopup="listbox" aria-expanded="false""#
    ));
    assert!(!html.contains(r#"data-node="multi-none" data-trel-action="#));

    // Roving tabindex on tablist, segmented control and rating; toast live region.
    assert!(html.contains(r#"role="tab" aria-selected="true" tabindex="0" data-node="tab-1""#));
    assert!(html.contains(r#"role="tab" aria-selected="false" tabindex="-1" data-node="tab-2""#));
    assert!(html.contains(r#"aria-pressed="true" tabindex="0" data-node="seg-1""#));
    assert!(html.contains(r#"aria-pressed="false" tabindex="-1" data-node="seg-2""#));
    assert!(html.contains(r#"aria-label="3 of 5" tabindex="0""#));
    assert!(html.contains(
        r#"class="toast" role="status" data-node="toast" aria-live="polite" aria-atomic="true""#
    ));
    assert!(html.contains(
        r#"class="toast-stack" role="region" aria-label="Notifications" aria-live="polite" aria-relevant="additions text""#
    ));
    assert!(html.contains("html.trel-scroll-lock, html.trel-scroll-lock body"));
    assert!(html.contains(".trel-upload.is-dragover"));
}

#[test]
fn fractional_rating_tab_stop_matches_the_last_active_star() {
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo").child(
                node("rating-half", Role::Rating, "Rating")
                    .value("2.5")
                    .action(Action::SetValue),
            ),
        ),
    );
    let html = render_document(&tree, &RenderOptions::default());
    // value=2.5 activates stars 1 and 2; the tab stop lands on the last active star (2).
    assert!(html.contains(
        r#"class="trel-star is-active" type="button" data-node="rating-half" data-trel-action="set-value" data-trel-arg="1" aria-label="1 of 5" tabindex="-1""#
    ));
    assert!(html.contains(
        r#"class="trel-star is-active" type="button" data-node="rating-half" data-trel-action="set-value" data-trel-arg="2" aria-label="2 of 5" tabindex="0""#
    ));
    assert!(html.contains(
        r#"class="trel-star" type="button" data-node="rating-half" data-trel-action="set-value" data-trel-arg="3" aria-label="3 of 5" tabindex="-1""#
    ));
    assert_eq!(
        html.matches(r#"data-node="rating-half" data-trel-action="set-value""#)
            .count(),
        5
    );
}

#[test]
fn disabled_and_undeclared_widgets_do_not_expose_interactive_hooks() {
    let mut table_header = node("table/header/title", Role::ColumnHeader, "Title");
    table_header.actions.push(Action::Click);
    let row = node("table/row/1", Role::Row, "Row")
        .action(Action::Select)
        .children(vec![
            node("table/row/1/done", Role::Checkbox, "Done").checked(true),
            node("table/row/1/title", Role::Cell, "Title")
                .value("Editable")
                .action(Action::SetText),
            node("table/row/1/locked", Role::Cell, "Locked")
                .value("Locked")
                .action(Action::SetText)
                .enabled(false),
            node("table/row/1/plain", Role::Cell, "Plain").value("Plain"),
        ]);
    let table = node("table", Role::Table, "Table").children(vec![table_header, row]);
    let table_tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(node("screen", Role::Screen, "Demo").child(table)),
    );
    let table_html = render_document(&table_tree, &RenderOptions::default());

    let mut disabled_upload = node("upload-disabled", Role::Upload, "Locked upload")
        .actions(&[Action::Drag, Action::Click])
        .enabled(false);
    disabled_upload.description = Some("CSV".into());
    let upload_none = node("upload-none", Role::Upload, "No upload action");

    let tag_disabled = node("tag-disabled", Role::TagInput, "Locked labels")
        .value("alpha, beta")
        .action(Action::SetText)
        .enabled(false);
    let tag_undeclared = node("tag-undeclared", Role::TagInput, "Static labels").value("alpha");

    let button_disabled = node("btn-disabled", Role::Button, "Disabled action")
        .action(Action::Click)
        .enabled(false);
    let button_plain = node("btn-plain", Role::Button, "Plain");
    let checkbox_plain = node("check-plain", Role::Checkbox, "Plain check").checked(true);
    let input_disabled = node("input-disabled", Role::TextInput, "Locked input")
        .value("locked")
        .action(Action::SetText)
        .enabled(false);
    let input_plain = node("input-plain", Role::TextInput, "Plain input").value("plain");
    let slider_plain = node("slider-plain", Role::Slider, "Plain slider").value("10");
    let row_plain = node("row-plain", Role::Row, "Plain row");
    let row_disabled = node("row-disabled", Role::Row, "Locked row")
        .action(Action::Select)
        .enabled(false);
    let row_select = node("row-select", Role::Row, "Selectable row").action(Action::Select);
    let date_plain = node("date-plain", Role::DatePicker, "Plain date").value("2026-12-25");
    let expansion_plain = node("expansion-plain", Role::ExpansionTile, "Plain expansion");
    let chip_disabled = node("chip-disabled", Role::Chip, "Locked chip")
        .description("filter")
        .action(Action::Click)
        .enabled(false);
    let toast_disabled = node("toast-disabled", Role::Toast, "Locked toast")
        .action(Action::Click)
        .enabled(false);

    let tree = SemanticTree::new(node("app", Role::Window, "Demo").child(
        node("screen", Role::Screen, "Demo").children(vec![
            disabled_upload,
            upload_none,
            tag_disabled,
            tag_undeclared,
            button_disabled,
            button_plain,
            checkbox_plain,
            input_disabled,
            input_plain,
            slider_plain,
            row_plain,
            row_disabled,
            row_select,
            date_plain,
            expansion_plain,
            chip_disabled,
            toast_disabled,
        ]),
    ));
    let html = render_document(&tree, &RenderOptions::default());

    // Disabled Upload drops its action/tabindex/picker input and carries aria-disabled.
    assert!(html.contains(
        r#"<div data-state="disabled" class="trel-upload is-disabled" role="group" aria-label="Locked upload" data-node="upload-disabled" data-trel-upload aria-disabled="true">"#
    ));
    assert!(!html.contains(r#"data-node="upload-disabled" data-trel-upload data-trel-action="#));
    assert!(!html.contains(
        r#"data-node="upload-disabled" data-trel-upload aria-disabled="true" data-trel-action="#
    ));
    assert!(!html.contains("data-trel-upload-input"));
    // Disabled TagInput renders non-interactive remove buttons and no field action hook.
    assert!(html.contains(
        r#"<div class="trel-tag-input" data-trel-tag-input data-tags="alpha, beta" aria-disabled="true">"#
    ));
    assert!(html.contains(
        r#"<button class="trel-tag-remove" type="button" disabled aria-label="Remove alpha">"#
    ));
    assert!(html.contains(
        r#"<button class="trel-tag-remove" type="button" disabled aria-label="Remove beta">"#
    ));
    assert!(!html.contains(r#"data-node="tag-disabled" data-trel-action="set-text""#));
    assert!(!html.contains(r#"data-node="tag-undeclared" data-trel-action="set-text""#));
    assert_eq!(
        html.matches(r#"<button class="trel-tag-remove""#).count(),
        2
    );
    // Disabled/undeclared buttons, inputs and plain controls emit no action hooks.
    assert!(html.contains(r#"data-node="btn-disabled" disabled>Disabled action</button>"#));
    assert!(!html.contains(r#"data-trel-action="click" data-node="btn-disabled""#));
    assert!(html.contains(r#"data-node="btn-plain">Plain</button>"#));
    assert!(html.contains(r#"data-node="input-disabled">"#));
    assert!(html.contains(r#"value="locked" disabled"#));
    assert!(html.contains(r#"data-node="input-plain">"#));
    assert!(!html.contains(r#"data-node="slider-plain" data-suffix="%" disabled"#));
    assert!(!html.contains(r#"data-node="slider-plain" data-trel-action="#));
    assert!(html.contains(r#"class="g-row" data-node="row-plain">"#));
    assert!(html
        .contains(r#"class="g-row is-disabled" data-node="row-disabled" aria-disabled="true">"#));
    assert!(html.contains(r#"class="g-row" data-trel-action="select" data-node="row-select">"#));
    assert!(!html.contains(r#"data-node="row-disabled" data-trel-action="#));
    // DatePicker/ExpansionTile only expose set-value/click when declared.
    assert!(html.contains(
        r#"class="trel-datepicker" role="group" aria-label="Plain date" data-node="date-plain""#
    ));
    assert!(!html.contains(r#"data-node="date-plain" data-trel-action="#));
    assert!(!html.contains(r#"data-node="expansion-plain" data-trel-action="#));
    // Disabled Chip/Toast and undeclared Checkbox stay non-requesting.
    assert!(html.contains(
        r#"<button data-state="disabled" class="trel-chip trel-chip--filter" type="button" data-node="chip-disabled""#
    ));
    assert!(html.contains(r#"data-node="chip-disabled" aria-pressed="false" disabled>"#));
    assert!(!html.contains(r#"data-node="chip-disabled" data-trel-action="#));
    assert!(html.contains(
        r#"class="toast is-disabled" role="status" data-node="toast-disabled" aria-live="polite" aria-atomic="true" aria-disabled="true">"#
    ));
    assert!(!html.contains(r#"data-node="toast-disabled" data-trel-action="#));
    assert!(!html.contains(r#"data-node="check-plain" data-trel-action="#));
    // Table rows/cells/headers follow the same declared+enabled contract.
    assert!(table_html.contains(
        r#"class="row" style="--i:0" data-trel-action="select" data-node="table/row/1""#
    ));
    assert!(table_html.contains(
        r#"class="cell-title" data-node="table/row/1/title" data-value="Editable" data-editable="true" data-trel-action="set-text""#
    ));
    assert!(table_html.contains(
        r#"class="cell-title is-disabled" data-node="table/row/1/locked" data-value="Locked" aria-disabled="true""#
    ));
    assert!(table_html
        .contains(r#"class="cell-title" data-node="table/row/1/plain" data-value="Plain">"#));
    assert!(
        !table_html.contains(r#"data-node="table/row/1/locked" data-value="Locked" data-editable"#)
    );
    assert!(
        !table_html.contains(r#"data-node="table/row/1/plain" data-value="Plain" data-editable"#)
    );
    assert!(table_html.contains(
        r#"class="th-btn" type="button" data-trel-action="click" data-node="table/header/title""#
    ));
    assert!(!table_html.contains(r#"data-node="table/row/1/done" data-trel-action="#));
}

#[test]
fn interactive_client_covers_new_widget_keyboard_state_and_robustness_hooks() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let live = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    // Behavioral coverage for these hooks (queue coalescing, upload child controls,
    // stale-response ownership, rating roving and CommandPalette Escape) executes the
    // extracted script in tests/js_harness.js through tests/interactive_js.rs.
    // Queue coalescing, stale-response ownership and deduped live errors.
    assert!(live.contains("function enqueueAction(node, action, arg)"));
    assert!(live.contains("queued.coalesceKey === key"));
    assert!(live.contains("queue.splice(i, 1);"));
    assert!(live.contains("function setPendingValue(node, value, committed)"));
    assert!(live.contains("pendingEntry.seq = seq;"));
    assert!(live.contains("function syncPendingControl(from, desired)"));
    assert!(live.contains("const owned = !!applyingSeq && entry.seq === applyingSeq;"));
    assert!(live.contains("let errorState = null;"));
    assert!(live.contains("const duplicate = !!(box && errorState"));
    assert!(live.contains("box.setAttribute('aria-atomic', 'true')"));

    // Morph preservation: native details/dialog/popover state, equal-subtree skip, explicit key and init hook.
    assert!(live.contains("function captureNativeState()"));
    assert!(live.contains("function restoreNativeState(items)"));
    assert!(live.contains(":popover-open"));
    assert!(live.contains("el.showPopover()"));
    assert!(live.contains("data-trel-key"));
    assert!(live.contains("from.isEqualNode(to)"));
    assert!(live.contains("initInteractiveState();"));
    assert!(live.contains("function syncScrollLock(modal)"));
    assert!(live.contains("trel-scroll-lock"));

    // Roving tabindex / aria-activedescendant management.
    assert!(live.contains("function setRoving(items, active)"));
    assert!(live.contains("function initRoving()"));
    assert!(live.contains("function visibleTreeItems(tree)"));
    assert!(live.contains("setRoving(items, items[nextIndex]);"));
    assert!(live.contains("aria-activedescendant"));
    assert!(live.contains("aria-activedescendant', item.id"));

    // Upload picker/drop and declared-action submission.
    assert!(live.contains("function describeFiles(files)"));
    assert!(live.contains("function openUploadPicker(root)"));
    assert!(live.contains("function submitUpload(root, files)"));
    assert!(live.contains("data-trel-upload-input"));
    assert!(live.contains("document.addEventListener('dragover'"));
    assert!(live.contains("document.addEventListener('drop'"));
    assert!(live.contains("upload.classList.add('is-dragover')"));

    // TagInput, MaskedInput and OtpInput pure helpers.
    assert!(live.contains("function handleTagKeys(event, input)"));
    assert!(live.contains("function submitTagList(container, tags)"));
    assert!(live.contains("function applyMask(mask, raw)"));
    assert!(live.contains("function formatMaskedInput(el)"));
    assert!(live.contains("function sanitizeOtpValue(value, length)"));
    assert!(live.contains("function handleOtpKey(event, el)"));
    assert!(live.contains("function handleOtpPaste(event, el)"));
    assert!(live.contains("document.addEventListener('paste'"));
    assert!(live.contains("event.key === 'Backspace'"));
    assert!(live.contains("target.matches('.trel-tag-field')"));
    assert!(live.contains("target.matches('.trel-command-input')"));

    // TreeView, CommandPalette, MultiSelect and Radio roving keyboard support.
    assert!(live.contains("function handleTreeKeys(event, target)"));
    assert!(live.contains("function setTreeExpanded(item, expanded)"));
    assert!(live.contains("function handleCommandKeys(event, input)"));
    assert!(live.contains("function filterCommands(command, preferred)"));
    assert!(live.contains("function commandVisibleItems(command)"));
    assert!(live.contains("function setCommandActive(command, item, scroll)"));
    assert!(live.contains("target.matches('.trel-multiselect-list .checkbox, .trel-multiselect-list [role=\"checkbox\"], .trel-multiselect-list button')"));
    assert!(live.contains("target.matches('.radio, [role=\"radio\"]')"));
    assert!(live.contains("items[nextIndex].click();"));

    // ContextMenu positioning/focus and Popover/HoverCard hover/focus toggles.
    assert!(live.contains("function openContextMenu(menu, x, y)"));
    assert!(live.contains("function closeContextMenu()"));
    assert!(live.contains("document.addEventListener('contextmenu'"));
    assert!(live.contains("event.key === 'ContextMenu'"));
    assert!(live.contains("function setPopoverOpen(popover, open)"));
    assert!(live.contains("function togglePopover(popover)"));
    assert!(live.contains("document.addEventListener('pointerover'"));
    assert!(live.contains("document.addEventListener('pointerout'"));
    assert!(live.contains("data-trel-popover-open"));
}

#[test]
fn submit_on_enter_defaults_false_and_keeps_legacy_enter_behavior() {
    assert!(!RenderOptions::default().submit_on_enter);
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo").child(
                node("title", Role::TextInput, "Title")
                    .value("Draft")
                    .actions(&[Action::SetText, Action::Press]),
            ),
        ),
    );
    let legacy = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    assert!(legacy.contains(r#"<body class="trel is-live">"#));
    assert!(!legacy.contains("data-trel-submit-on-enter=\"true\""));
    assert!(!legacy.contains("data-trel-submit-actions=\""));
    assert!(legacy.contains("target.blur();"));
    assert!(legacy.contains("submitOnEnter"));

    // Non-interactive pages never emit the interactive submit configuration, even when
    // the option is set, because there is no client script to honor it.
    let static_html = render_document(
        &tree,
        &RenderOptions {
            submit_on_enter: true,
            ..RenderOptions::default()
        },
    );
    assert!(!static_html.contains("data-trel-submit-on-enter"));
    assert!(!static_html.contains("data-trel-submit-actions"));
    assert!(!static_html.contains("<script>"));
}

#[test]
fn submit_on_enter_emits_press_preferred_action_map_for_editable_nodes() {
    let mut read_only = node("readonly", Role::TextInput, "Locked")
        .value("fixed")
        .actions(&[Action::Press]);
    read_only.state.read_only = true;
    let tree = SemanticTree::new(node("app", Role::Window, "Demo").child(
        node("screen", Role::Screen, "Demo").children(vec![
                // Both declared: press wins over click regardless of declaration order.
                node("prefer-press", Role::TextInput, "Press first")
                    .value("draft")
                    .actions(&[Action::Click, Action::Press]),
                node("click-fallback", Role::TextInput, "Fallback")
                    .value("x")
                    .actions(&[Action::Click]),
                node("search", Role::Search, "Search")
                    .value("query")
                    .actions(&[Action::SetText, Action::Press]),
                node("number", Role::NumberInput, "Count")
                    .value("3")
                    .actions(&[Action::SetValue, Action::Click]),
                node("masked", Role::MaskedInput, "Phone")
                    .value("")
                    .actions(&[Action::SetText, Action::Click]),
                node("otp", Role::OtpInput, "Code")
                    .value("")
                    .actions(&[Action::SetText, Action::Press]),
                node("notes", Role::Textarea, "Notes")
                    .value("line")
                    .actions(&[Action::SetText, Action::Press]),
                node("no-action", Role::TextInput, "Plain")
                    .value("x")
                    .actions(&[Action::SetText]),
                node("disabled", Role::TextInput, "Locked")
                    .value("x")
                    .actions(&[Action::Press])
                    .enabled(false),
                read_only,
                // Non-editable roles are excluded from Enter submit.
                node("tag", Role::TagInput, "Tags").actions(&[Action::Press]),
                node("area-repeat", Role::Textarea, "Echo").actions(&[Action::Click]),
            ]),
    ));
    let html = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            submit_on_enter: true,
            ..RenderOptions::default()
        },
    );
    assert!(html.contains("data-trel-submit-on-enter=\"true\""));
    assert!(html.contains(r#"data-trel-submit-actions="{&quot;prefer-press&quot;:&quot;press&quot;,&quot;click-fallback&quot;:&quot;click&quot;,&quot;search&quot;:&quot;press&quot;,&quot;number&quot;:&quot;click&quot;,&quot;masked&quot;:&quot;click&quot;,&quot;otp&quot;:&quot;press&quot;,&quot;notes&quot;:&quot;press&quot;,&quot;area-repeat&quot;:&quot;click&quot;}">"#));
    assert!(!html.contains("&quot;no-action&quot;"));
    assert!(!html.contains("&quot;disabled&quot;"));
    assert!(!html.contains("&quot;readonly&quot;"));
    assert!(!html.contains("&quot;tag&quot;"));
}

#[test]
fn interactive_client_covers_submit_on_enter_ime_and_textarea_guards() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let live = render_document(
        &tree,
        &RenderOptions {
            interactive: true,
            ..RenderOptions::default()
        },
    );
    assert!(live.contains("data-trel-submit-on-enter"));
    assert!(live.contains("data-trel-submit-actions"));
    assert!(live.contains("function readSubmitConfig()"));
    assert!(live.contains("JSON.parse(raw)"));
    assert!(live.contains("function isComposingEnter(event, target)"));
    assert!(live.contains("event.isComposing || event.keyCode === 229 || event.which === 229"));
    assert!(live.contains("document.addEventListener('compositionstart'"));
    assert!(live.contains("document.addEventListener('compositionend'"));
    assert!(live.contains("function flushDraftForSubmit(target, node)"));
    assert!(live.contains("function submitNodeOnEnter(target)"));
    assert!(live.contains("enqueueAction(node, editAction, value);"));
    assert!(live.contains("enqueue(() => postAction(node, action));"));
    assert!(
        live.contains("const wantsNewline = event.shiftKey && !event.metaKey && !event.ctrlKey;")
    );
    assert!(live.contains("target.matches('textarea.textarea[data-node]')"));
    assert!(live.contains("target.matches('.trel-command-input, .trel-tag-field')"));
}

#[test]
fn node_style_renders_inline_css_for_background_radius_padding_and_foreground() {
    let styled = node("styled", Role::Text, "Styled").style(
        trel_core::NodeStyle::new()
            .background(trel_core::ColorRef::hex("#123456"))
            .foreground(trel_core::ColorRef::hex("#FEDCBA"))
            .radius(trel_core::Radius::uniform(12.0))
            .padding(trel_core::Edges::all(trel_core::Dimension::px(16.0))),
    );
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(node("screen", Role::Screen, "Demo").child(styled)),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html
        .contains(r#"style="background:#123456;color:#FEDCBA;border-radius:12px;padding:16px;"#));
}

#[test]
fn positioned_offsets_render_absolute_css_and_alignment_still_works() {
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo").child(
                node("stack", Role::Stack, "Stack")
                    .description("top-left")
                    .child(
                        node("pos", Role::Positioned, "Badge")
                            .description("top=20 left=30 top-left")
                            .child(node("pos/text", Role::Text, "Badge")),
                    )
                    .child(
                        node("edge", Role::Positioned, "Corner")
                            .description("bottom=10 right=15")
                            .child(node("edge/text", Role::Text, "Corner")),
                    )
                    .child(
                        node("aligned", Role::Positioned, "Aligned").description("bottom-right"),
                    ),
            ),
        ),
    );
    assert!(
        validate_tree_props(&tree).is_empty(),
        "{:#?}",
        validate_tree_props(&tree)
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(
        r#"<div class="trel-positioned" style="position:absolute;top:20px;left:30px;align-self:start;justify-self:start;" data-node="pos">"#
    ));
    assert!(html.contains(
        r#"<div class="trel-positioned" style="position:absolute;right:15px;bottom:10px;align-self:start;justify-self:start;" data-node="edge">"#
    ));
    assert!(html.contains(
        r#"<div class="trel-positioned" style="align-self:end;justify-self:end;" data-node="aligned">"#
    ));

    // Tolerant offset parsing matches the native parser and strict schema:
    // `px` suffixes, percentages, negative values and x/y aliases all validate.
    let tolerant = SemanticTree::new(node("app", Role::Window, "Demo").child(
        node("screen", Role::Screen, "Demo").children(vec![
            node("offset", Role::Positioned, "Offset").description("top=8px right=10%"),
            node("aliases", Role::Positioned, "Aliases").description("x=12px y=-4"),
        ]),
    ));
    let issues = trel_core::validate_tree_props(&tolerant);
    assert!(issues.is_empty(), "{issues:#?}");
    let html = render_document(&tolerant, &RenderOptions::default());
    assert!(html.contains("position:absolute;top:8px;right:10%;"));
    assert!(html.contains("position:absolute;top:-4px;left:12px;"));
}

#[test]
fn z_index_renders_inline_css() {
    let stacked = node("overlay", Role::Stack, "Overlay").style(NodeStyle::new().z_index(25));
    let below = node("underlay", Role::Stack, "Underlay").style(NodeStyle::new().z_index(-5));
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo")
            .child(node("screen", Role::Screen, "Demo").children(vec![stacked, below])),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(r#"data-node="overlay">"#));
    assert!(html.contains("z-index:25;"));
    assert!(html.contains("z-index:-5;"));
    assert!(!html.contains("z-index:0;"));
}

#[test]
fn linear_gradient_angle_uses_css_convention_and_preserves_stops() {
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
    for (core_angle, css_angle) in cases {
        let gradient = node("gradient", Role::Row, "Gradient").style(NodeStyle {
            background: Some(Background::LinearGradient {
                angle: core_angle,
                stops: vec![
                    GradientStop {
                        color: ColorRef::hex("#112233"),
                        position: 0.0,
                    },
                    GradientStop {
                        color: ColorRef::hex("#445566"),
                        position: 35.5,
                    },
                    GradientStop {
                        color: ColorRef::hex("#778899"),
                        position: 100.0,
                    },
                ],
            }),
            ..NodeStyle::new()
        });
        let tree = SemanticTree::new(
            node("app", Role::Window, "Demo")
                .child(node("screen", Role::Screen, "Demo").child(gradient)),
        );
        let html = render_document(&tree, &RenderOptions::default());
        assert!(
            html.contains(&format!(
                "linear-gradient({}deg, #112233 0%, #445566 35.5%, #778899 100%)",
                crate::util::fmt_num(f64::from(css_angle))
            )),
            "core {core_angle} should serialize as CSS {css_angle}: missing gradient"
        );
    }
}

#[test]
fn node_variant_and_size_resolve_into_html_hooks_and_styles() {
    let destructive_lg = node("delete", Role::Button, "Delete")
        .variant("destructive")
        .size("lg");
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo")
            .child(node("screen", Role::Screen, "Demo").child(destructive_lg)),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(r#"<button data-variant="destructive" data-size="lg" style=""#));
    assert!(html.contains("background:#EF4444;"));
    assert!(html.contains("height:40px;"));

    let plain_tree =
        SemanticTree::new(node("app", Role::Window, "Demo").child(
            node("screen", Role::Screen, "Demo").child(node("plain", Role::Button, "Plain")),
        ));
    let plain_html = render_document(&plain_tree, &RenderOptions::default());
    assert!(!plain_html.contains(r#"<button data-variant="#));
    assert!(!plain_html.contains(r#"<button data-size="#));
}

#[test]
fn node_style_tokens_resolve_for_light_and_dark_schemes() {
    let card = node("card", Role::Card, "Card").style(
        trel_core::NodeStyle::new()
            .background(trel_core::ColorRef::token("surface.raised"))
            .foreground(trel_core::ColorRef::token("text.primary")),
    );
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(node("screen", Role::Screen, "Demo").child(card)),
    );
    let light = render_document(&tree, &RenderOptions::default());
    assert!(light.contains("background:#FFFFFF;color:#09090B;"));
    let dark = render_document(
        &tree,
        &RenderOptions {
            theme: Some("dark".into()),
            ..RenderOptions::default()
        },
    );
    assert!(dark.contains(r#"<body class="trel trel--dark">"#));
    assert!(dark.contains("background:#09090B;color:#FAFAFA;"));
}

#[test]
fn default_theme_is_shadcn_zinc() {
    let tree = SemanticTree::new(node("app", Role::Window, "Demo"));
    let options = RenderOptions::default();
    assert!(options.footer_right.contains("shadcn/ui"));
    let html = render_document(&tree, &options);
    assert!(html.contains("--bg-canvas: #FFFFFF;"));
    assert!(html.contains("--text-primary: #09090B;"));
    assert!(html.contains("--radius-base: 10px;"));
    assert!(html.contains("--btn-bg: #18181B;"));
    assert!(html.contains("--accent-dot: #18181B;"));
    assert!(!html.contains("--accent-dot: #0070F3;"));
    assert!(html.contains("body.trel--dark"));
    assert!(html.contains("--bg-canvas: #09090B;"));
}

#[test]
fn state_styles_resolve_active_states_and_emit_scoped_rules() {
    let hovered = node("hovered", Role::Button, "Hover").hovered(true);
    let declared = node("stated", Role::Button, "Stated").style(trel_core::NodeStyle::new().state(
        trel_core::StyleState::Hover,
        trel_core::NodeStyle::new().background(trel_core::ColorRef::hex("#ABCDEF")),
    ));
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo")
            .child(node("screen", Role::Screen, "Demo").children(vec![hovered, declared])),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(r#"<button data-state="hover" style=""#));
    assert!(html.contains("background:#27272A;"));
    assert!(html.contains("[data-node='hovered']:hover {"));
    assert!(html.contains("[data-node='stated']:hover { background:#ABCDEF !important; }"));
}

#[test]
fn inline_style_values_escape_html_and_css_metacharacters() {
    let styled = node("safe", Role::Text, "Safe").style(trel_core::NodeStyle::new().text(
        trel_core::TextStyle {
            font_family: Some("Bad\"; background:red; </style><script>".into()),
            ..trel_core::TextStyle::default()
        },
    ));
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(node("screen", Role::Screen, "Demo").child(styled)),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert_eq!(html.matches("</style>").count(), 1);
    assert!(!html.contains("</style><script>"));
    assert!(!html.contains("style=\"background:#123456\" onmouseover"));
    assert!(html.contains("font-family:Bad&quot;"));
}

#[test]
fn auto_theme_emits_dark_overrides_for_inline_token_styles() {
    let card = node("auto-card", Role::Card, "Card").style(
        trel_core::NodeStyle::new()
            .background(trel_core::ColorRef::token("surface.raised"))
            .foreground(trel_core::ColorRef::token("text.primary")),
    );
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo").child(node("screen", Role::Screen, "Demo").child(card)),
    );
    let html = render_document(
        &tree,
        &RenderOptions {
            theme: Some("auto".into()),
            ..RenderOptions::default()
        },
    );
    assert!(html.contains("style=\"background:#FFFFFF;color:#09090B;"));
    assert!(html.contains("@media (prefers-color-scheme: dark)"));
    assert!(html.contains(
        "[data-node='auto-card'] { background:#09090B !important; color:#FAFAFA !important;"
    ));
}

#[test]
fn persistent_role_states_inject_data_state_for_unstyled_nodes() {
    let selected = node("selected-item", Role::ListItem, "Item").selected(true);
    let disabled = node("disabled-check", Role::Checkbox, "Check").enabled(false);
    let tree = SemanticTree::new(
        node("app", Role::Window, "Demo")
            .child(node("screen", Role::Screen, "Demo").children(vec![selected, disabled])),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(r#"data-state="selected""#));
    assert!(html.contains("[data-node='selected-item'][data-state~=\"selected\"] {"));
    assert!(html.contains(r#"data-state="disabled""#));
    assert!(html.contains("[data-node='disabled-check'][data-state~=\"disabled\"] {"));
}
