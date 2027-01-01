//! Deterministic render fixtures for the wgpu backend.
//!
//! Unlike the GPUI software fallback snapshots, these fixtures exercise the
//! real layout + text rasterization + wgpu paint path (`LayoutEngine` →
//! `SceneBuilder` → `WgpuRenderer`). They are intended for golden PNG tests
//! and manual visual checks on machines with a GPU or a software adapter.

use trel_core::recipes::chat;
use trel_core::{
    schema, Action, Align, Background, Border, ColorRef, Dimension, Edges, GradientStop, Node,
    NodeStyle, Overflow, Role, SemanticTree, StateField,
};

use crate::layout::LayoutEngine;
use crate::overlay::is_overlay_role;
use crate::paint::{render_scene_to_image, PaintError, RgbaImage};
use crate::role_matrix::{role_parity, RoleWave};
use crate::scene::SceneBuilder;
use crate::text::TextEngine;
use crate::theme::WgpuTheme;
use crate::types::Size;

/// One deterministic render fixture.
pub struct Fixture {
    pub name: &'static str,
    pub tree: SemanticTree,
    pub size: Size,
}

/// Returns the built-in render fixtures.
///
/// All fixtures are plain semantic trees without host state; rendering the
/// same fixture with the same theme/scale is deterministic.
pub fn fixtures() -> Vec<Fixture> {
    vec![
        Fixture {
            name: "dashboard_light",
            tree: dashboard_tree(),
            size: Size::new(960.0, 680.0),
        },
        Fixture {
            name: "form_states",
            tree: form_tree(),
            size: Size::new(720.0, 800.0),
        },
        Fixture {
            name: "chat_workspace",
            tree: chat_tree(),
            size: Size::new(1180.0, 820.0),
        },
    ]
}

/// Renders `fixture` with `theme` at `scale` into an RGBA8 image.
pub fn render_fixture(
    fixture: &Fixture,
    theme: &WgpuTheme,
    scale: f32,
) -> Result<RgbaImage, PaintError> {
    let mut text = TextEngine::new();
    let mut layout_engine = LayoutEngine::new();
    let layout = layout_engine.layout(&fixture.tree, theme, &mut text, fixture.size);
    let scene = SceneBuilder::build(&fixture.tree, &layout, theme, &mut text, scale);
    render_scene_to_image(&scene, &mut text, scale)
}

/// Returns true when the image contains more than a single uniform pixel value
/// (i.e. something was actually painted).
pub fn verify_fixture_has_ink(image: &RgbaImage) -> bool {
    if image.width == 0 || image.height == 0 || image.pixels.len() < 4 {
        return false;
    }
    let first: [u8; 4] = [
        image.pixels[0],
        image.pixels[1],
        image.pixels[2],
        image.pixels[3],
    ];
    let (pixels, _) = image.pixels.as_chunks::<4>();
    pixels.iter().any(|pixel| *pixel != first)
}

fn px(value: f32) -> Dimension {
    Dimension::Px(value)
}

fn fixed_style(width: f32, height: f32) -> NodeStyle {
    NodeStyle::new()
        .with_width(Dimension::Px(width))
        .with_height(Dimension::Px(height))
}

fn sample_text(id: &str, label: &str) -> Node {
    Node::new(id, Role::Text, label)
}

fn sample_button(id: &str, label: &str) -> Node {
    Node::new(id, Role::Button, label).action(Action::Click)
}

fn sample_list_item(id: &str, label: &str, description: &str) -> Node {
    Node::new(id, Role::ListItem, label).description(description)
}

fn margin_top_style(top: f32) -> NodeStyle {
    NodeStyle::new().margin(Edges {
        top: Some(px(top)),
        right: None,
        bottom: None,
        left: None,
    })
}

/// Raises descendants of an overlay role to the overlay's z-layer so children
/// paint above the overlay surface rather than beneath it.
fn elevate_overlay_descendants(node: &mut Node, z_index: i32) {
    for child in &mut node.children {
        elevate_overlay_descendants(child, z_index);
        let mut style = child.style.clone().unwrap_or_default();
        style = style.z_index(z_index);
        child.style = Some(style);
    }
}

/// Returns a deterministic, valid sample node for one of the 94 roles.
///
/// The sample exercises the role's default visual anatomy and natural child
/// structure. It passes `validate_tree_props` with zero diagnostics; where the
/// schema does not accept a token that a renderer reads from the description
/// (for example `Scrollbar` offset or `Calendar` selected date), the sample
/// uses the schema-valid field instead.
pub fn role_sample_node(role: Role) -> Node {
    use Role::*;
    let sample = match role {
        Window => Node::new("sample", Window, "Window")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(px(120.0)),
            )
            .child(sample_text("sample/content", "Window content")),
        Screen => Node::new("sample", Screen, "Screen")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(px(120.0)),
            )
            .child(sample_text("sample/content", "Screen content")),
        Scaffold => Node::new("sample", Scaffold, "Scaffold")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(px(140.0)),
            )
            .child(
                Node::new("sample/appbar", AppBar, "Workspace")
                    .child(sample_text("sample/appbar/title", "Workspace"))
                    .child(sample_button("sample/appbar/new", "New")),
            )
            .child(sample_text("sample/content", "Scaffold content")),
        Stack => Node::new("sample", Stack, "Stack")
            .description("stretch")
            .style(NodeStyle::new().gap(px(6.0)))
            .child(Node::new("sample/heading", Heading, "Stack heading"))
            .child(sample_text("sample/body", "Stacked content")),
        Positioned => Node::new("sample", Positioned, "")
            .description("top-right")
            .child(sample_text("sample/content", "Positioned")),
        Grid => Node::new("sample", Grid, "Grid")
            .description("cols=3 gap=8")
            .children(vec![
                sample_text("sample/cell-1", "One"),
                sample_text("sample/cell-2", "Two"),
                sample_text("sample/cell-3", "Three"),
            ]),
        Wrap => Node::new("sample", Wrap, "Tags")
            .description("gap=8")
            .children(vec![
                Node::new("sample/tag-1", Tag, "Alpha"),
                Node::new("sample/tag-2", Tag, "Beta"),
                Node::new("sample/tag-3", Tag, "Gamma"),
            ]),
        Padding => Node::new("sample", Padding, "")
            .description("p=12")
            .child(sample_text("sample/content", "Padded content")),
        Spacer => Node::new("sample", Spacer, ""),
        Scroll => Node::new("sample", Scroll, "Scrollable")
            .description("max-h=120")
            .children(
                (1..=6)
                    .map(|index| {
                        sample_text(&format!("sample/row-{index}"), &format!("Row {index}"))
                    })
                    .collect(),
            ),
        Separator => Node::new("sample", Separator, ""),
        Heading => Node::new("sample", Heading, "Release notes"),
        Text => Node::new("sample", Text, "Plain body copy for the role sample."),
        Status => Node::new("sample", Status, "All changes saved"),
        Button => sample_button("sample", "Save changes"),
        IconButton => Node::new("sample", IconButton, "Settings")
            .value("settings")
            .action(Action::Click),
        Icon => Node::new("sample", Icon, "Settings").value("settings"),
        TextInput => Node::new("sample", TextInput, "Display name")
            .value("Ada Lovelace")
            .action(Action::SetText),
        Textarea => Node::new("sample", Textarea, "Bio")
            .description("Tell teammates what you work on")
            .value("Building accessible interfaces.")
            .action(Action::SetText),
        Search => Node::new("sample", Search, "Search")
            .value("Design review")
            .action(Action::SetText),
        NumberInput => Node::new("sample", NumberInput, "Quantity")
            .description("min=0 max=100 step=1")
            .value("12")
            .action(Action::SetValue),
        Checkbox => Node::new("sample", Checkbox, "Email notifications").checked(true),
        Radio => Node::new("sample", Radio, "Weekly summary").checked(true),
        Switch => Node::new("sample", Switch, "Two-factor auth").checked(true),
        Slider => Node::new("sample", Slider, "Volume")
            .description("min=0 max=100 step=5 suffix=%")
            .value("65")
            .action(Action::SetValue),
        Progress => Node::new("sample", Progress, "Storage used").value("72"),
        Spinner => Node::new("sample", Spinner, "Loading"),
        RefreshIndicator => Node::new("sample", RefreshIndicator, "Refreshing"),
        Skeleton => Node::new("sample", Skeleton, "").description("block"),
        Row => Node::new("sample", Row, "")
            .child(Node::new("sample/cell-1", Cell, "").value("Ada Lovelace"))
            .child(Node::new("sample/cell-2", Cell, "").value("Engineer")),
        Card => Node::new("sample", Card, "Card title").child(
            sample_text("sample/body", "Card body copy").style(NodeStyle::new().margin(Edges {
                top: Some(px(28.0)),
                right: None,
                bottom: None,
                left: None,
            })),
        ),
        List => Node::new("sample", List, "Inbox")
            .description("max-h=120")
            .children(vec![
                sample_list_item("sample/item-1", "Design review", "10:30").selected(true),
                sample_list_item("sample/item-2", "API integration", "12:15"),
                sample_list_item("sample/item-3", "Release notes", "14:00"),
            ]),
        ListItem => sample_list_item("sample", "Design review", "10:30")
            .selected(true)
            .action(Action::Click),
        TabList => Node::new("sample", TabList, "Views").children(vec![
            Node::new("sample/tab-1", Tab, "Overview")
                .selected(true)
                .action(Action::Click),
            Node::new("sample/tab-2", Tab, "Activity").action(Action::Click),
        ]),
        Tab => Node::new("sample", Tab, "Overview")
            .selected(true)
            .action(Action::Click),
        TabPanel => Node::new("sample", TabPanel, "Overview")
            .selected(true)
            .child(sample_text("sample/body", "Tab panel content")),
        Badge => Node::new("sample", Badge, "Pro"),
        Tag => Node::new("sample", Tag, "Beta").description("live"),
        Chip => Node::new("sample", Chip, "Filter")
            .description("filter")
            .selected(true),
        Avatar => Node::new("sample", Avatar, "Ada Lovelace").description("md online"),
        Toolbar => Node::new("sample", Toolbar, "Toolbar")
            .child(sample_button("sample/new", "New"))
            .child(Node::new("sample/archive", Button, "Archive").variant("outline")),
        AppBar => Node::new("sample", AppBar, "Workspace")
            .child(sample_text("sample/title", "Workspace"))
            .child(sample_button("sample/new", "New")),
        NavigationBar => Node::new("sample", NavigationBar, "Main").children(vec![
            Node::new("sample/home", Button, "Home")
                .selected(true)
                .action(Action::Click),
            Node::new("sample/explore", Button, "Explore").action(Action::Click),
            Node::new("sample/profile", Button, "Profile").action(Action::Click),
        ]),
        NavigationRail => Node::new("sample", NavigationRail, "Rail")
            .style(NodeStyle::new().with_height(px(160.0)))
            .children(vec![
                Node::new("sample/home", IconButton, "Home")
                    .value("home")
                    .action(Action::Click),
                Node::new("sample/search", IconButton, "Search")
                    .value("search")
                    .action(Action::Click),
                Node::new("sample/settings", IconButton, "Settings")
                    .value("settings")
                    .action(Action::Click),
            ]),
        NavigationDrawer => Node::new("sample", NavigationDrawer, "Navigation")
            .style(NodeStyle::new().with_height(px(160.0)))
            .children(vec![
                Node::new("sample/overview", Button, "Overview")
                    .selected(true)
                    .action(Action::Click),
                Node::new("sample/reports", Button, "Reports").action(Action::Click),
                Node::new("sample/settings", Button, "Settings").action(Action::Click),
            ]),
        Banner => Node::new("sample", Banner, "Security notice")
            .value("Review active sessions and enable two-factor authentication."),
        Empty => Node::new("sample", Empty, "No results")
            .description("Try adjusting your search")
            .child(sample_button("sample/clear", "Clear filters")),
        ExpansionTile => Node::new("sample", ExpansionTile, "Advanced settings")
            .description("Optional configuration")
            .expanded(true)
            .child(sample_text("sample/body", "Expanded content")),
        Combobox => Node::new("sample", Combobox, "Plan")
            .value("Pro — monthly")
            .action(Action::Click),
        Dialog => Node::new("sample", Dialog, "Confirm changes")
            .action(Action::Close)
            .style(fixed_style(360.0, 170.0))
            .child(
                sample_text("sample/body", "Save changes to this workspace?")
                    .style(margin_top_style(26.0)),
            )
            .child(
                Node::new("sample/actions", Row, "")
                    .style(row_style(8.0).align(Align::End))
                    .child(sample_button("sample/cancel", "Cancel"))
                    .child(sample_button("sample/save", "Save")),
            ),
        ConfirmDialog => Node::new("sample", ConfirmDialog, "Delete workspace")
            .expanded(true)
            .style(fixed_style(340.0, 160.0))
            .child(sample_text("sample/body", "This action cannot be undone."))
            .child(
                Node::new("sample/actions", Row, "")
                    .style(row_style(8.0).align(Align::End))
                    .child(sample_button("sample/cancel", "Cancel"))
                    .child(
                        Node::new("sample/delete", Button, "Delete")
                            .variant("destructive")
                            .action(Action::Click),
                    ),
            ),
        Drawer => Node::new("sample", Drawer, "Filters")
            .description("left")
            .action(Action::Close)
            .style(NodeStyle::new().with_width(Dimension::Px(320.0)))
            .child(sample_text("sample/body", "Filter options").style(margin_top_style(26.0)))
            .child(sample_button("sample/apply", "Apply")),
        BottomSheet => Node::new("sample", BottomSheet, "Filters")
            .expanded(true)
            .style(fixed_style(420.0, 160.0))
            .child(sample_text("sample/body", "Sheet body copy").style(margin_top_style(26.0)))
            .child(sample_button("sample/apply", "Apply")),
        Toast => Node::new("sample", Toast, "Changes saved")
            .description("success")
            .action(Action::Close)
            .style(fixed_style(320.0, 56.0)),
        Popover => Node::new("sample", Popover, "Details")
            .action(Action::Close)
            .style(fixed_style(210.0, 80.0))
            .child(
                sample_text("sample/body", "Anchored popover body").style(margin_top_style(22.0)),
            ),
        HoverCard => Node::new("sample", HoverCard, "Ada Lovelace")
            .action(Action::Close)
            .style(fixed_style(220.0, 80.0))
            .child(
                sample_text("sample/body", "Design engineer at Acme").style(margin_top_style(22.0)),
            ),
        PopupMenu => Node::new("sample", PopupMenu, "")
            .expanded(true)
            .style(fixed_style(170.0, 84.0))
            .child(sample_button("sample/rename", "Rename"))
            .child(sample_button("sample/delete", "Delete")),
        ContextMenu => Node::new("sample", ContextMenu, "")
            .expanded(true)
            .style(fixed_style(170.0, 84.0))
            .child(sample_button("sample/copy", "Copy"))
            .child(sample_button("sample/delete", "Delete")),
        CommandPalette => Node::new("sample", CommandPalette, "Commands")
            .style(fixed_style(460.0, 180.0))
            .child(Node::new("sample/search", Search, "Search commands").value(""))
            .child(sample_button("sample/theme", "Toggle theme"))
            .child(sample_button("sample/settings", "Open settings")),
        LoadingOverlay => {
            Node::new("sample", LoadingOverlay, "Loading data").description("Fetching records")
        }
        Tooltip => Node::new("sample", Tooltip, "More info")
            .value("Tooltip detail")
            .description("bottom")
            .style(fixed_style(180.0, 52.0)),
        Form => Node::new("sample", Form, "Profile form")
            .child(
                Node::new("sample/field", FormField, "Email")
                    .description("We never share your email")
                    .child(
                        Node::new("sample/input", TextInput, "Email address")
                            .value("ada@example.com")
                            .style(NodeStyle::new().margin(Edges {
                                top: Some(px(34.0)),
                                right: None,
                                bottom: None,
                                left: None,
                            })),
                    ),
            )
            .child(sample_button("sample/submit", "Submit")),
        FormField => Node::new("sample", FormField, "Email")
            .description("We never share your email")
            .child(
                Node::new("sample/input", TextInput, "Email address")
                    .value("ada@example.com")
                    .style(NodeStyle::new().margin(Edges {
                        top: Some(px(34.0)),
                        right: None,
                        bottom: None,
                        left: None,
                    })),
            ),
        MultiSelect => Node::new("sample", MultiSelect, "Tags")
            .value("Alpha, Beta")
            .action(Action::Click),
        DatePicker => Node::new("sample", DatePicker, "Due date")
            .description("month=2027-01")
            .value("2027-01-15")
            .action(Action::Click),
        TimePicker => Node::new("sample", TimePicker, "Start time")
            .description("step=60")
            .value("09:30")
            .action(Action::Click),
        ColorPicker => Node::new("sample", ColorPicker, "Accent color")
            .value("#2563EB")
            .action(Action::Click),
        TagInput => Node::new("sample", TagInput, "Tags")
            .value("alpha, beta, gamma")
            .action(Action::SetText),
        MaskedInput => Node::new("sample", MaskedInput, "Card number")
            .description("mask=999-99-9999")
            .value("123456789")
            .action(Action::SetText),
        OtpInput => Node::new("sample", OtpInput, "One-time code")
            .description("length=6")
            .value("123456")
            .action(Action::SetText),
        Rating => Node::new("sample", Rating, "Rating")
            .description("max=5")
            .value("4")
            .style(fixed_style(140.0, 28.0))
            .action(Action::SetValue),
        SegmentedButton => Node::new("sample", SegmentedButton, "View").children(vec![
            Node::new("sample/day", Button, "Day")
                .selected(true)
                .action(Action::Click),
            Node::new("sample/week", Button, "Week").action(Action::Click),
            Node::new("sample/month", Button, "Month").action(Action::Click),
        ]),
        Calendar => Node::new("sample", Calendar, "Due date")
            .description("month=2027-01")
            .value("2027-01-15")
            .action(Action::Click),
        Upload => Node::new("sample", Upload, "Drop files here")
            .description("PNG or JPG up to 5 MB")
            .action(Action::Click),
        Table => Node::new("sample", Table, "Team").children(vec![
            Node::new("sample/header", Row, "")
                .child(
                    Node::new("sample/header/name", ColumnHeader, "Name")
                        .value("asc")
                        .action(Action::Click),
                )
                .child(Node::new("sample/header/role", ColumnHeader, "Role")),
            Node::new("sample/row-1", Row, "")
                .child(Node::new("sample/row-1/name", Cell, "").value("Ada Lovelace"))
                .child(Node::new("sample/row-1/role", Cell, "").value("Engineer")),
            Node::new("sample/row-2", Row, "")
                .child(Node::new("sample/row-2/name", Cell, "").value("Grace Hopper"))
                .child(Node::new("sample/row-2/role", Cell, "").value("Admiral")),
        ]),
        ColumnHeader => Node::new("sample", ColumnHeader, "Name")
            .value("asc")
            .action(Action::Click),
        Cell => Node::new("sample", Cell, "").value("Ada Lovelace"),
        TreeView => Node::new("sample", TreeView, "Workspace")
            .child(
                Node::new("sample/src", ListItem, "src")
                    .expanded(true)
                    .child(Node::new("sample/main", ListItem, "main.rs"))
                    .child(
                        Node::new("sample/render", ListItem, "render")
                            .expanded(false)
                            .child(Node::new("sample/mod", ListItem, "mod.rs")),
                    ),
            )
            .child(Node::new("sample/readme", ListItem, "README.md")),
        Timeline => Node::new("sample", Timeline, "Activity").children(vec![
            sample_list_item("sample/created", "Created", "09:00").selected(true),
            sample_list_item("sample/updated", "Updated", "10:15"),
            sample_list_item("sample/deployed", "Deployed", "11:30"),
        ]),
        Carousel => Node::new("sample", Carousel, "Gallery")
            .value("1")
            .children(vec![
                sample_text("sample/slide-1", "Slide one").style(fixed_style(240.0, 120.0)),
                sample_text("sample/slide-2", "Slide two").style(fixed_style(240.0, 120.0)),
                sample_text("sample/slide-3", "Slide three").style(fixed_style(240.0, 120.0)),
            ]),
        Statistic => Node::new("sample", Statistic, "Weekly active")
            .value("12,480")
            .description("+8.2% this week")
            .style(fixed_style(220.0, 92.0)),
        Heatmap => Node::new("sample", Heatmap, "Contributions")
            .description("cols=4")
            .value("1,2,3,4,5,6,7,8,9,10,11,12"),
        Chart => Node::new("sample", Chart, "Activity")
            .description("bar labels=Mon,Tue,Wed,Thu,Fri,Sat")
            .value("3,5,4,8,6,9"),
        CodeViewer => Node::new("sample", CodeViewer, "main.rs")
            .description("lang=rust")
            .value("fn main() {\n    let roles = 94;\n    println!(\"{roles}\");\n}\n")
            .style(NodeStyle::new().with_height(px(100.0))),
        RichText => Node::new("sample", RichText, "Release notes")
            .value("# Release notes\n\n- Native renderer\n- 94 roles\n\n`cargo check`")
            .style(NodeStyle::new().with_height(px(150.0))),
        Image => Node::new("sample", Image, "Product screenshot").description("contain"),
        Scrollbar => Node::new("sample", Scrollbar, "Scroll")
            .value("0.45")
            .style(fixed_style(12.0, 96.0))
            .action(Action::Drag),
        Breadcrumb => Node::new("sample", Breadcrumb, "Breadcrumb").children(vec![
            sample_text("sample/home", "Home"),
            sample_text("sample/docs", "Docs"),
            sample_text("sample/current", "Current"),
        ]),
        Pagination => Node::new("sample", Pagination, "Pagination")
            .description("pages=5")
            .value("2")
            .style(fixed_style(260.0, 32.0))
            .action(Action::Click),
        Stepper => Node::new("sample", Stepper, "Checkout").children(vec![
            Node::new("sample/account", ListItem, "Account").style(fixed_style(80.0, 28.0)),
            Node::new("sample/profile", ListItem, "Profile")
                .selected(true)
                .style(fixed_style(80.0, 28.0)),
            Node::new("sample/done", ListItem, "Done").style(fixed_style(80.0, 28.0)),
        ]),
        Map => Node::new("sample", Map, "Office")
            .value("37.77,-122.42")
            .style(fixed_style(240.0, 140.0)),
        WebView => {
            Node::new("sample", WebView, "Embedded documentation").style(fixed_style(240.0, 140.0))
        }
        Video => Node::new("sample", Video, "Demo video · 0:42").style(fixed_style(240.0, 140.0)),
        Canvas => Node::new("sample", Canvas, "Custom canvas").description("w=220 h=120"),
    };
    let mut sample = sample;
    if is_overlay_role(role) {
        let base_z = i32::from(crate::overlay::z_order(role));
        if base_z > 0 {
            elevate_overlay_descendants(&mut sample, base_z);
        }
    }
    debug_assert_eq!(sample.role, role);
    sample
}

/// Builds a bounded preview tree for a single role sample.
///
/// The tree is `Window -> Screen -> host Stack -> sample`. Overlay samples are
/// hosted in a fixed-height stack so anchor placement and viewport clamping
/// have deterministic geometry.
pub fn role_sample_tree(role: Role) -> SemanticTree {
    let overlay = is_overlay_role(role);
    let mut host_style = NodeStyle::new()
        .with_width(Dimension::Percent(100.0))
        .max_width(px(420.0))
        .gap(px(8.0));
    if overlay {
        host_style = host_style.with_height(px(180.0));
    }
    let host = Node::new("role-sample/host", Role::Stack, "")
        .description("stretch")
        .style(host_style)
        .child(role_sample_node(role));
    let screen = Node::new("role-sample/screen", Role::Screen, "")
        .style(
            NodeStyle::new()
                .padding(Edges::all(Dimension::px(16.0)))
                .gap(px(8.0)),
        )
        .child(host);
    let window = Node::new(
        "role-sample/window",
        Role::Window,
        format!("Role sample: {}", role.as_str()),
    )
    .style(
        NodeStyle::new()
            .with_width(Dimension::Percent(100.0))
            .with_height(Dimension::Percent(100.0)),
    )
    .child(screen);
    SemanticTree::new(window)
}

fn rewrite_sample_ids(node: &mut Node, prefix: &str) {
    if node.id == "sample" {
        node.id = prefix.to_string();
    } else if let Some(rest) = node.id.strip_prefix("sample/") {
        node.id = format!("{prefix}/{rest}");
    } else {
        node.id = format!("{prefix}/{}", node.id.replace('/', "-"));
    }
    for child in &mut node.children {
        rewrite_sample_ids(child, prefix);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StateVariant {
    Hovered,
    Selected,
    Checked,
    Focused,
    Disabled,
}

impl StateVariant {
    fn as_str(self) -> &'static str {
        match self {
            StateVariant::Hovered => "hovered",
            StateVariant::Selected => "selected",
            StateVariant::Checked => "checked",
            StateVariant::Focused => "focused",
            StateVariant::Disabled => "disabled",
        }
    }
}

fn state_variants(role: Role) -> Vec<StateVariant> {
    let schema = schema(role);
    let mut variants = Vec::new();
    if schema.supports_state(StateField::Hovered) {
        variants.push(StateVariant::Hovered);
    }
    if schema.supports_state(StateField::Selected) {
        variants.push(StateVariant::Selected);
    } else if schema.supports_state(StateField::Checked) {
        variants.push(StateVariant::Checked);
    }
    if schema.supports_state(StateField::Focused) {
        variants.push(StateVariant::Focused);
    }
    if schema.supports_state(StateField::Enabled) {
        variants.push(StateVariant::Disabled);
    }
    // Purely static roles have nothing meaningful to strip besides `enabled`.
    if variants.len() <= 1 {
        return Vec::new();
    }
    variants.truncate(3);
    variants
}

fn compact_state_clone(base: &Node, variant: StateVariant, prefix: &str) -> Node {
    let mut node = base.clone();
    rewrite_sample_ids(&mut node, prefix);
    match variant {
        StateVariant::Hovered => node.state.hovered = true,
        StateVariant::Selected => node.state.selected = true,
        StateVariant::Checked => node.state.checked = Some(true),
        StateVariant::Focused => node.state.focused = true,
        StateVariant::Disabled => node.state.enabled = false,
    }
    let mut style = node.style.clone().unwrap_or_default();
    style.merge_from(
        &NodeStyle::new()
            .max_width(px(96.0))
            .max_height(px(64.0))
            .overflow(Overflow::Hidden),
    );
    node.style = Some(style);
    node
}

fn sheet_card_style(card_height: Option<f32>) -> NodeStyle {
    let mut style = NodeStyle::new()
        .background(ColorRef::token("surface.raised"))
        .foreground(ColorRef::token("text.primary"))
        .border(Border::all(1.0, ColorRef::token("border.default")))
        .radius(12.0)
        .padding(Edges::all(Dimension::px(12.0)))
        .gap(px(8.0));
    if let Some(height) = card_height {
        style = style.with_height(px(height));
    }
    style
}

fn role_card(role: Role, key: &str, card_height: Option<f32>) -> Node {
    let prefix = format!("{key}/sample");
    let mut sample = role_sample_node(role);
    rewrite_sample_ids(&mut sample, &prefix);
    let mut children = vec![Node::new(
        format!("{key}/title"),
        Role::Heading,
        role.as_str(),
    )];
    children.push(sample);
    if !is_overlay_role(role) {
        let variants = state_variants(role);
        if !variants.is_empty() {
            let base = role_sample_node(role);
            let clones: Vec<Node> = variants
                .into_iter()
                .map(|variant| {
                    compact_state_clone(
                        &base,
                        variant,
                        &format!("{key}/state-{}", variant.as_str()),
                    )
                })
                .collect();
            children.push(
                Node::new(format!("{key}/states"), Role::Wrap, "")
                    .description("gap=6")
                    .style(NodeStyle::new().with_width(Dimension::Percent(100.0)))
                    .children(clones),
            );
        }
    }
    Node::new(key, Role::Stack, "")
        .description("stretch")
        .style(sheet_card_style(card_height))
        .children(children)
}

fn role_sheet(
    name: &'static str,
    cols: u32,
    gap: u32,
    roles: &[Role],
    size: Size,
    card_height: Option<f32>,
) -> Fixture {
    let cards: Vec<Node> = roles
        .iter()
        .enumerate()
        .map(|(index, role)| {
            role_card(
                *role,
                &format!("{name}/card-{index}-{}", role.as_str()),
                card_height,
            )
        })
        .collect();
    let grid = Node::new(format!("{name}/grid"), Role::Grid, "")
        .description(format!("cols={cols} gap={gap}"))
        .children(cards);
    let screen = Node::new(format!("{name}/screen"), Role::Screen, "")
        .style(
            NodeStyle::new()
                .padding(Edges::all(Dimension::px(16.0)))
                .gap(px(12.0)),
        )
        .child(grid);
    let window = Node::new(
        format!("{name}/window"),
        Role::Window,
        format!("Trel wgpu role sheet: {name}"),
    )
    .style(
        NodeStyle::new()
            .with_width(Dimension::Percent(100.0))
            .with_height(Dimension::Percent(100.0)),
    )
    .child(screen);
    Fixture {
        name,
        tree: SemanticTree::new(window),
        size,
    }
}

fn overlay_preview_fixture(role: Role, name: &'static str) -> Fixture {
    let host = Node::new("overlay-preview/host", Role::Stack, "")
        .description("stretch")
        .style(
            NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .max_width(px(420.0))
                .with_height(px(160.0))
                .gap(px(8.0)),
        )
        .child(role_sample_node(role));
    let screen = Node::new("overlay-preview/screen", Role::Screen, "")
        .style(
            NodeStyle::new()
                .padding(Edges::all(Dimension::px(16.0)))
                .gap(px(12.0)),
        )
        .child(Node::new(
            "overlay-preview/title",
            Role::Heading,
            role.as_str(),
        ))
        .child(sample_text(
            "overlay-preview/body",
            "Overlay preview over page content",
        ))
        .child(host);
    let window = Node::new(
        "overlay-preview/window",
        Role::Window,
        format!("Overlay preview: {}", role.as_str()),
    )
    .style(
        NodeStyle::new()
            .with_width(Dimension::Percent(100.0))
            .with_height(Dimension::Percent(100.0)),
    )
    .child(screen);
    Fixture {
        name,
        tree: SemanticTree::new(window),
        size: Size::new(640.0, 400.0),
    }
}

/// Returns one fixture per role wave sheet (plus separate fixtures for
/// viewport-positioned modal overlays, which would otherwise stack on top of
/// each other in a single grid).
pub fn role_sheets() -> Vec<Fixture> {
    let wave_roles = |wave: RoleWave| -> Vec<Role> {
        Role::ALL
            .iter()
            .copied()
            .filter(|role| role_parity(*role).wave == wave)
            .collect()
    };
    let core = wave_roles(RoleWave::Core);
    let split = core.len() / 2;
    let form = wave_roles(RoleWave::Form);
    let data = wave_roles(RoleWave::Data);
    let placeholder = wave_roles(RoleWave::Placeholder);
    let anchored_overlays = [
        Role::Tooltip,
        Role::Popover,
        Role::HoverCard,
        Role::PopupMenu,
        Role::ContextMenu,
        Role::Toast,
    ];
    let mut sheets = vec![
        role_sheet(
            "roles_core",
            4,
            12,
            &core[..split],
            Size::new(1400.0, 1320.0),
            None,
        ),
        role_sheet(
            "roles_core_2",
            4,
            12,
            &core[split..],
            Size::new(1400.0, 1480.0),
            None,
        ),
        role_sheet(
            "roles_overlay",
            3,
            96,
            &anchored_overlays,
            Size::new(1400.0, 520.0),
            Some(100.0),
        ),
    ];
    for (role, name) in [
        (Role::Dialog, "roles_overlay_dialog"),
        (Role::ConfirmDialog, "roles_overlay_confirm_dialog"),
        (Role::Drawer, "roles_overlay_drawer"),
        (Role::BottomSheet, "roles_overlay_bottom_sheet"),
        (Role::CommandPalette, "roles_overlay_command_palette"),
        (Role::LoadingOverlay, "roles_overlay_loading_overlay"),
    ] {
        sheets.push(overlay_preview_fixture(role, name));
    }
    sheets.push(role_sheet(
        "roles_form",
        4,
        12,
        &form,
        Size::new(1400.0, 1100.0),
        None,
    ));
    sheets.push(role_sheet(
        "roles_data",
        4,
        12,
        &data,
        Size::new(1400.0, 1180.0),
        None,
    ));
    sheets.push(role_sheet(
        "roles_placeholders",
        4,
        12,
        &placeholder,
        Size::new(1400.0, 300.0),
        None,
    ));
    sheets
}

fn gradient_style(angle: f32, from: &str, to: &str, radius: f32, padding: f32) -> NodeStyle {
    let mut style = NodeStyle::new()
        .radius(radius)
        .padding(Edges::all(Dimension::Px(padding)));
    style.background = Some(Background::LinearGradient {
        angle,
        stops: vec![
            GradientStop {
                color: ColorRef::hex(from),
                position: 0.0,
            },
            GradientStop {
                color: ColorRef::hex(to),
                position: 100.0,
            },
        ],
    });
    style
}

fn white_text() -> NodeStyle {
    NodeStyle::new().foreground(ColorRef::hex("#FFFFFF"))
}

fn muted_text() -> NodeStyle {
    NodeStyle::new().foreground(ColorRef::token("text.secondary"))
}

/// Horizontal layout row without the table `Role::Row` bottom hairline.
fn row_style(gap: f32) -> NodeStyle {
    NodeStyle::new()
        .gap(px(gap))
        .border(Border::all(0.0, ColorRef::hex("#00000000")))
}

fn row(id: &str, gap: f32, children: Vec<Node>) -> Node {
    Node::new(id, Role::Row, "")
        .style(row_style(gap))
        .children(children)
}

fn full_width_row(id: &str, gap: f32, children: Vec<Node>) -> Node {
    Node::new(id, Role::Row, "")
        .style(row_style(gap).with_width(Dimension::Percent(100.0)))
        .children(children)
}

/// Card with a visible title and a stretched body stack.
///
/// The `Card` label is reserved for the title, so the wrapped body gets a
/// top margin to leave room for the painted title line.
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

fn field(id: &str, label: &str, input: Node) -> Node {
    Node::new(id, Role::Stack, "")
        .description("stretch")
        .style(NodeStyle::new().gap(px(6.0)))
        .child(Node::new(format!("{id}/label"), Role::Text, label))
        .child(input)
}

fn inline_field(id: &str, label: &str, input: Node) -> Node {
    Node::new(id, Role::Stack, "")
        .description("stretch")
        .style(
            NodeStyle::new()
                .gap(px(6.0))
                .flex_1(true)
                .min_width(px(0.0)),
        )
        .child(Node::new(format!("{id}/label"), Role::Text, label))
        .child(input)
}

fn control_label_row(id: &str, control: Node, label: &str) -> Node {
    row(
        id,
        8.0,
        vec![control, Node::new(format!("{id}/label"), Role::Text, label)],
    )
}

fn stat_card(
    id: &str,
    title: &str,
    meta: &str,
    avatar_label: &str,
    value: &str,
    progress: &str,
    delta: &str,
) -> Node {
    panel_card(
        id,
        title,
        NodeStyle::new().grow(1.0).min_width(px(220.0)),
        vec![
            row(
                &format!("{id}/meta"),
                8.0,
                vec![
                    Node::new(format!("{id}/avatar"), Role::Avatar, avatar_label).description("sm"),
                    Node::new(format!("{id}/meta-label"), Role::Text, meta).style(muted_text()),
                ],
            ),
            Node::new(format!("{id}/value"), Role::Heading, value),
            Node::new(
                format!("{id}/progress"),
                Role::Progress,
                format!("{title} progress"),
            )
            .value(progress),
            Node::new(format!("{id}/delta"), Role::Status, delta),
        ],
    )
}

fn chat_clear_border() -> Border {
    Border::all(0.0, ColorRef::token("border.default").with_alpha(0.0))
}

fn assistant_with_blocks(id: &str, content: &str, blocks: Vec<Node>) -> Node {
    let mut message = chat::assistant_message(id, content);
    if let Some(bubble) = message.children.first_mut() {
        bubble.children.extend(blocks);
    }
    message
}

fn chat_tree() -> SemanticTree {
    let conversations = vec![
        Node::new("conversation-1", Role::ListItem, "Chat workspace shell")
            .description("Streaming · 2m")
            .selected(true)
            .action(Action::Click),
        Node::new("conversation-2", Role::ListItem, "Composer toolbar polish")
            .description("Model picker · 1h")
            .action(Action::Click),
        Node::new("conversation-3", Role::ListItem, "Markdown fences review")
            .description("Reasoning · yesterday")
            .action(Action::Click),
        Node::new("conversation-4", Role::ListItem, "Theme token audit")
            .description("Dark mode · yesterday")
            .action(Action::Click),
    ];
    let mut sidebar = chat::sidebar("sidebar", "Conversations", conversations);
    // Rows inside the sidebar need to span the full sidebar content width.
    let workspace_row = full_width_row(
        "sidebar/workspace",
        8.0,
        vec![
            Node::new("sidebar/workspace/avatar", Role::Avatar, "Ada Lovelace"),
            Node::new("sidebar/workspace/name", Role::Text, "Ada Lovelace"),
            Node::new("sidebar/workspace/spacer", Role::Spacer, ""),
            Node::new("sidebar/workspace/badge", Role::Badge, "Pro"),
        ],
    );
    let new_chat = Node::new("sidebar/new", Role::Button, "New chat")
        .style(NodeStyle::new().with_width(Dimension::Percent(100.0)));
    let sidebar_footer = Node::new("sidebar/usage", Role::Stack, "")
        .description("stretch")
        .style(
            NodeStyle::new()
                .gap(px(6.0))
                .with_width(Dimension::Percent(100.0)),
        )
        .child(Node::new("sidebar/usage/progress", Role::Progress, "Plan usage").value("62"))
        .child(
            Node::new(
                "sidebar/usage/caption",
                Role::Status,
                "Pro plan · 62% of monthly tokens",
            )
            .style(muted_text()),
        );
    sidebar.children.insert(0, workspace_row);
    sidebar.children.insert(1, new_chat);
    sidebar.children.push(sidebar_footer);

    let header = full_width_row(
        "thread/header",
        8.0,
        vec![
            Node::new("thread/title", Role::Heading, "Chat workspace shell"),
            Node::new(
                "thread/status",
                Role::Status,
                "Connected · streaming response",
            )
            .style(muted_text()),
            Node::new("thread/spacer", Role::Spacer, ""),
            Node::new("thread/avatar", Role::Avatar, "Ada Lovelace").description("sm"),
            Node::new("thread/more", Role::IconButton, "Thread actions").value("more"),
        ],
    );

    let messages = vec![
        chat::user_message(
            "message-1",
            "Turn the streaming chat demo into a reusable full-window workspace.",
        ),
        assistant_with_blocks(
            "message-2",
            "The semantic tree already models the chat primitives; the workspace only needs a Scaffold shell, a sidebar and a bottom composer that fill the native window.",
            vec![
                chat::reasoning_block(
                    "message-2/reasoning",
                    "Reasoning",
                    "Keep the shell stateless and pin the composer to the trailing edge.",
                    false,
                ),
                chat::tool_call_block(
                    "message-2/tool",
                    "Tool call · write_file",
                    "src/app.rs · updated",
                    "install_workspace();",
                    true,
                ),
            ],
        ),
        chat::user_message(
            "message-3",
            "Add a composer with a model picker, attachment button and stop state.",
        ),
        chat::assistant_streaming_message(
            "message-4",
            "Streaming the final polish — the composer pins its toolbar under the textarea and keeps send aligned to the trailing edge.",
        ),
    ];
    let mut message_list = chat::message_list("messages", messages);
    // Let the virtualized list fill the tall fixture so the composer stays
    // anchored to the bottom of the main panel.
    message_list.description = Some("virtual max-h=600".to_string());
    let composer = chat::composer_with_attachments(
        "composer",
        "Outline the remaining composer tests.",
        vec![chat::attachment_item(
            "composer/attachment/1",
            "src/recipes.rs",
            "modified · 12 lines",
        )],
        chat::ComposerState::idle(),
    );
    let main_panel = Node::new("thread", Role::Stack, "Chat thread")
        .style(
            NodeStyle::new()
                .background(ColorRef::token("surface.canvas"))
                .foreground(ColorRef::token("text.primary"))
                .border(chat_clear_border())
                .padding(Edges::all(Dimension::px(16.0)))
                .gap(Dimension::px(12.0))
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0))
                .min_width(Dimension::px(0.0))
                .flex_1(true)
                .align(Align::Stretch),
        )
        .child(header)
        .child(message_list)
        .child(composer);
    let layout = Node::new("workspace/layout", Role::Row, "Workspace layout")
        .style(
            NodeStyle::new()
                .background(ColorRef::token("surface.canvas"))
                .border(chat_clear_border())
                .padding(Edges::all(Dimension::Px(0.0)))
                .gap(Dimension::Px(0.0))
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0))
                .flex_1(true)
                .align(Align::Stretch),
        )
        .child(sidebar)
        .child(main_panel);
    let shell = Node::new("workspace", Role::Scaffold, "T3 Code chat workspace")
        .style(
            NodeStyle::new()
                .background(ColorRef::token("surface.canvas"))
                .border(chat_clear_border())
                .padding(Edges::all(Dimension::Px(0.0)))
                .gap(Dimension::Px(0.0))
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0)),
        )
        .child(layout);
    SemanticTree::new(
        Node::new("app", Role::Window, "T3 Code — Trel chat workspace")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(shell),
    )
}

fn dashboard_tree() -> SemanticTree {
    let header = row(
        "dashboard/header",
        12.0,
        vec![
            Node::new("dashboard/header/avatar", Role::Avatar, "Ada Lovelace"),
            Node::new("dashboard/header/title", Role::Heading, "Acme Workspace"),
            Node::new("dashboard/header/badge", Role::Badge, "Pro"),
            Node::new("dashboard/header/spacer", Role::Spacer, ""),
            Node::new("dashboard/header/search", Role::IconButton, "Search").value("search"),
            Node::new("dashboard/header/more", Role::IconButton, "More actions").value("more"),
            Node::new("dashboard/header/new", Role::Button, "New project"),
            Node::new("dashboard/header/invite", Role::Button, "Invite team").variant("outline"),
        ],
    );

    let tabs = Node::new("dashboard/tabs", Role::TabList, "Workspace views").children(vec![
        Node::new("dashboard/tabs/overview", Role::Tab, "Overview").selected(true),
        Node::new("dashboard/tabs/activity", Role::Tab, "Activity"),
        Node::new("dashboard/tabs/reports", Role::Tab, "Reports"),
        Node::new("dashboard/tabs/settings", Role::Tab, "Settings"),
    ]);

    let hero = Node::new("dashboard/hero", Role::Stack, "Release banner")
        .description("stretch")
        .style(gradient_style(135.0, "#4F46E5", "#0EA5E9", 16.0, 24.0).gap(px(8.0)))
        .child(
            Node::new(
                "dashboard/hero/title",
                Role::Heading,
                "Ship faster with Trel",
            )
            .style(white_text()),
        )
        .child(
            Node::new(
                "dashboard/hero/subtitle",
                Role::Text,
                "One semantic tree for web previews, native windows and tests.",
            )
            .style(white_text()),
        );

    let cards = row(
        "dashboard/cards",
        16.0,
        vec![
            stat_card(
                "dashboard/card/active",
                "Weekly active",
                "Last 7 days",
                "Ada Lovelace",
                "12,480",
                "72",
                "Up 8.2% vs last week",
            ),
            stat_card(
                "dashboard/card/tasks",
                "Tasks completed",
                "This sprint",
                "Grace Hopper",
                "1,284",
                "64",
                "Up 4.1% vs last week",
            ),
            stat_card(
                "dashboard/card/focus",
                "Focus time",
                "This week",
                "Linus Torvalds",
                "32h 15m",
                "48",
                "Steady across the team",
            ),
        ],
    );

    let activity_card = panel_card(
        "dashboard/activity",
        "Recent activity",
        NodeStyle::new().grow(1.0).min_width(px(280.0)),
        vec![Node::new(
            "dashboard/activity/list",
            Role::List,
            "Recent activity list",
        )
        .children(vec![
            Node::new("dashboard/activity/1", Role::ListItem, "Design review").value("10:30"),
            Node::new("dashboard/activity/2", Role::ListItem, "API integration").value("12:15"),
            Node::new("dashboard/activity/3", Role::ListItem, "Release notes").value("14:00"),
        ])],
    );

    let actions_card = panel_card(
        "dashboard/actions",
        "Quick actions",
        NodeStyle::new().grow(1.0).min_width(px(280.0)),
        vec![
            row(
                "dashboard/actions/filters",
                8.0,
                vec![
                    Node::new("dashboard/actions/search", Role::Search, "Search projects")
                        .value("Search projects..."),
                    Node::new("dashboard/actions/project", Role::Combobox, "Project")
                        .value("All projects"),
                ],
            ),
            row(
                "dashboard/actions/buttons",
                8.0,
                vec![
                    Node::new("dashboard/actions/create", Role::Button, "Create task"),
                    Node::new("dashboard/actions/archive", Role::Button, "Archive")
                        .variant("outline")
                        .enabled(false),
                ],
            ),
            row(
                "dashboard/actions/sync",
                8.0,
                vec![
                    Node::new(
                        "dashboard/actions/sync/spinner",
                        Role::Spinner,
                        "Syncing workspace",
                    ),
                    Node::new(
                        "dashboard/actions/sync/status",
                        Role::Status,
                        "All changes saved",
                    )
                    .style(muted_text()),
                ],
            ),
        ],
    );

    let body = row("dashboard/body", 16.0, vec![activity_card, actions_card]);

    let screen = Node::new("dashboard/screen", Role::Screen, "")
        .style(NodeStyle::new().gap(Dimension::Px(16.0)))
        .child(header)
        .child(tabs)
        .child(hero)
        .child(cards)
        .child(body);

    let root = Node::new(
        "dashboard/window",
        Role::Window,
        "Acme Workspace — Trel dashboard",
    )
    .style(
        NodeStyle::new()
            .with_width(Dimension::Percent(100.0))
            .with_height(Dimension::Percent(100.0)),
    )
    .child(screen);

    SemanticTree::new(root)
}

fn form_tree() -> SemanticTree {
    let header = row(
        "form/header",
        12.0,
        vec![
            Node::new("form/header/avatar", Role::Avatar, "Ada Lovelace"),
            Node::new("form/heading", Role::Heading, "Account settings"),
            Node::new("form/header/spacer", Role::Spacer, ""),
            Node::new("form/header/badge", Role::Badge, "Pro"),
            Node::new("form/header/more", Role::IconButton, "More actions").value("more"),
        ],
    );
    let subheading = Node::new(
        "form/subheading",
        Role::Text,
        "Manage your profile, preferences and security.",
    )
    .style(muted_text());
    let tabs = Node::new("form/tabs", Role::TabList, "Settings sections").children(vec![
        Node::new("form/tabs/profile", Role::Tab, "Profile").selected(true),
        Node::new("form/tabs/notifications", Role::Tab, "Notifications"),
        Node::new("form/tabs/security", Role::Tab, "Security"),
        Node::new("form/tabs/billing", Role::Tab, "Billing"),
    ]);

    let profile_card = panel_card(
        "form/profile",
        "Profile",
        NodeStyle::new().with_width(px(400.0)),
        vec![
            field(
                "form/profile/name",
                "Display name",
                Node::new("form/profile/name/input", Role::TextInput, "Display name")
                    .value("Ada Lovelace"),
            ),
            row(
                "form/profile/contact",
                12.0,
                vec![
                    inline_field(
                        "form/profile/email",
                        "Email",
                        Node::new("form/profile/email/input", Role::TextInput, "Email")
                            .value("ada@example.com"),
                    ),
                    inline_field(
                        "form/profile/role",
                        "Role",
                        Node::new("form/profile/role/input", Role::TextInput, "Role")
                            .value("Design engineer"),
                    ),
                ],
            ),
            field(
                "form/profile/bio",
                "Bio",
                Node::new("form/profile/bio/input", Role::Textarea, "Bio")
                    .description("Tell teammates what you work on")
                    .value("Building accessible interfaces for every platform."),
            ),
            field(
                "form/profile/plan",
                "Plan",
                Node::new("form/profile/plan/input", Role::Combobox, "Plan").value("Pro — monthly"),
            ),
            field(
                "form/profile/url",
                "Workspace URL",
                Node::new("form/profile/url/input", Role::TextInput, "Workspace URL")
                    .value("acme.trel.app"),
            ),
        ],
    );

    let preferences_card = panel_card(
        "form/preferences",
        "Preferences",
        NodeStyle::new().with_width(px(256.0)),
        vec![
            field(
                "form/preferences/volume",
                "Notification volume",
                Node::new(
                    "form/preferences/volume/input",
                    Role::Slider,
                    "Notification volume",
                )
                .description("min=0 max=100 step=5 suffix=%")
                .value("65"),
            ),
            field(
                "form/preferences/density",
                "Interface density",
                Node::new(
                    "form/preferences/density/input",
                    Role::Slider,
                    "Interface density",
                )
                .description("min=0 max=100 step=5 suffix=%")
                .value("30"),
            ),
            control_label_row(
                "form/preferences/email-digest",
                Node::new(
                    "form/preferences/email-digest/input",
                    Role::Checkbox,
                    "Email notifications",
                )
                .checked(true),
                "Email notifications",
            ),
            control_label_row(
                "form/preferences/digest",
                Node::new(
                    "form/preferences/digest/input",
                    Role::Radio,
                    "Weekly summary",
                )
                .checked(true),
                "Weekly summary",
            ),
            control_label_row(
                "form/preferences/twofa",
                Node::new(
                    "form/preferences/twofa/input",
                    Role::Switch,
                    "Two-factor auth",
                )
                .checked(true),
                "Two-factor auth",
            ),
            Node::new("form/preferences/storage", Role::Stack, "")
                .description("stretch")
                .style(NodeStyle::new().gap(px(6.0)))
                .child(
                    Node::new(
                        "form/preferences/storage/progress",
                        Role::Progress,
                        "Storage used",
                    )
                    .value("68"),
                )
                .child(
                    Node::new(
                        "form/preferences/storage/caption",
                        Role::Status,
                        "6.8 GB of 10 GB used",
                    )
                    .style(muted_text()),
                ),
            row(
                "form/preferences/sync",
                8.0,
                vec![
                    Node::new(
                        "form/preferences/sync/spinner",
                        Role::Spinner,
                        "Syncing preferences",
                    ),
                    Node::new(
                        "form/preferences/sync/status",
                        Role::Status,
                        "Syncing preferences",
                    )
                    .style(muted_text()),
                ],
            ),
        ],
    );

    let main = Node::new("form/main", Role::Row, "")
        .style(row_style(16.0).align(Align::Start))
        .child(profile_card)
        .child(preferences_card);

    let banner = Node::new("form/banner", Role::Banner, "Security recommendations")
        .value("Review your active sessions and enable two-factor authentication.");

    let actions = row(
        "form/actions",
        8.0,
        vec![
            Node::new("form/actions/save", Role::Button, "Save changes"),
            Node::new("form/actions/cancel", Role::Button, "Cancel").variant("outline"),
            Node::new("form/actions/spacer", Role::Spacer, ""),
            Node::new("form/actions/delete", Role::Button, "Delete account").variant("destructive"),
        ],
    );

    let screen = Node::new("form/screen", Role::Screen, "")
        .style(NodeStyle::new().gap(Dimension::Px(12.0)))
        .child(header)
        .child(subheading)
        .child(tabs)
        .child(main)
        .child(banner)
        .child(actions);

    let root = Node::new("form/window", Role::Window, "Account settings — Trel form")
        .style(
            NodeStyle::new()
                .with_width(Dimension::Percent(100.0))
                .with_height(Dimension::Percent(100.0)),
        )
        .child(screen);

    SemanticTree::new(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::WgpuRenderer;
    use trel_core::{validate_tree_props, Role};

    fn fixture(name: &str) -> Fixture {
        fixtures()
            .into_iter()
            .find(|fixture| fixture.name == name)
            .unwrap_or_else(|| panic!("missing fixture {name}"))
    }

    fn has_role(tree: &SemanticTree, role: Role) -> bool {
        tree.flatten().iter().any(|(node, _)| node.role == role)
    }

    #[test]
    fn fixtures_are_named_and_non_empty() {
        let fixtures = fixtures();
        assert!(fixtures.len() >= 3);
        let mut names: Vec<&str> = fixtures.iter().map(|fixture| fixture.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            fixtures.len(),
            "fixture names must be distinct"
        );
        for fixture in &fixtures {
            assert!(!fixture.name.is_empty());
            assert!(!fixture.tree.root.children.is_empty());
            assert!(!fixture.size.is_empty());
        }
        assert!(fixtures
            .iter()
            .any(|fixture| fixture.name == "dashboard_light"));
    }

    #[test]
    fn fixtures_pass_strict_prop_validation() {
        for fixture in fixtures() {
            let issues = validate_tree_props(&fixture.tree);
            assert!(
                issues.is_empty(),
                "fixture {} has prop issues: {:?}",
                fixture.name,
                issues
            );
        }
    }

    #[test]
    fn fixtures_showcase_expected_component_roles() {
        let dashboard = fixture("dashboard_light").tree;
        for role in [
            Role::TabList,
            Role::Tab,
            Role::Avatar,
            Role::Progress,
            Role::Card,
            Role::Combobox,
            Role::Search,
            Role::IconButton,
        ] {
            assert!(
                has_role(&dashboard, role),
                "dashboard fixture is missing {role:?}"
            );
        }

        let form = fixture("form_states").tree;
        for role in [
            Role::TabList,
            Role::Avatar,
            Role::TextInput,
            Role::Textarea,
            Role::Combobox,
            Role::Slider,
            Role::Progress,
            Role::Spinner,
            Role::Checkbox,
            Role::Radio,
            Role::Switch,
            Role::Banner,
        ] {
            assert!(has_role(&form, role), "form fixture is missing {role:?}");
        }
        assert!(form.flatten().iter().any(|(node, _)| {
            node.role == Role::Button && node.variant.as_deref() == Some("destructive")
        }));

        let chat = fixture("chat_workspace").tree;
        for role in [
            Role::Scaffold,
            Role::List,
            Role::Avatar,
            Role::Progress,
            Role::Spinner,
            Role::ExpansionTile,
            Role::CodeViewer,
            Role::RichText,
            Role::Textarea,
            Role::Combobox,
        ] {
            assert!(has_role(&chat, role), "chat fixture is missing {role:?}");
        }
    }

    #[test]
    fn fixtures_lay_out_all_boxes_within_bounds() {
        for fixture in fixtures() {
            for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
                let mut text = TextEngine::new();
                let mut engine = LayoutEngine::new();
                let layout = engine.layout(&fixture.tree, &theme, &mut text, fixture.size);
                assert_eq!(layout.viewport, fixture.size);
                assert_eq!(layout.order.len(), fixture.tree.flatten().len());
                let root = &layout.boxes[&fixture.tree.root.id];
                assert_eq!(root.rect.x, 0.0);
                assert_eq!(root.rect.y, 0.0);
                assert_eq!(root.rect.width, fixture.size.width);
                assert_eq!(root.rect.height, fixture.size.height);
                for (id, layout_box) in &layout.boxes {
                    assert!(
                        layout_box.rect.width.is_finite()
                            && layout_box.rect.height.is_finite()
                            && layout_box.rect.x.is_finite()
                            && layout_box.rect.y.is_finite(),
                        "fixture {} node {id} has non-finite layout",
                        fixture.name
                    );
                }
            }
        }
    }

    #[test]
    fn renders_dashboard_fixture() {
        if WgpuRenderer::new().is_err() {
            return;
        }
        let fixture = fixture("dashboard_light");
        let theme = WgpuTheme::light();
        let image = render_fixture(&fixture, &theme, 1.0).expect("render dashboard");
        assert_eq!((image.width, image.height), (960, 680));
        assert_eq!(image.pixels.len(), 960 * 680 * 4);
        assert!(verify_fixture_has_ink(&image));
    }

    #[test]
    fn renders_form_fixture_dark_and_light() {
        if WgpuRenderer::new().is_err() {
            return;
        }
        let fixture = fixture("form_states");
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let image = render_fixture(&fixture, &theme, 1.0).expect("render form");
            assert_eq!((image.width, image.height), (720, 800));
            assert_eq!(image.pixels.len(), 720 * 800 * 4);
            assert!(verify_fixture_has_ink(&image));
        }
    }

    #[test]
    fn renders_chat_fixture_dark_and_light() {
        if WgpuRenderer::new().is_err() {
            return;
        }
        let fixture = fixture("chat_workspace");
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let image = render_fixture(&fixture, &theme, 1.0).expect("render chat");
            assert_eq!((image.width, image.height), (1180, 820));
            assert_eq!(image.pixels.len(), 1180 * 820 * 4);
            assert!(verify_fixture_has_ink(&image));
        }
    }

    #[test]
    fn fixture_scale_factor_doubles_extent() {
        if WgpuRenderer::new().is_err() {
            return;
        }
        let fixtures = fixtures();
        let fixture = &fixtures[0];
        let theme = WgpuTheme::light();
        let image = render_fixture(fixture, &theme, 2.0).expect("render scaled");
        assert_eq!(
            (image.width, image.height),
            (
                (fixture.size.width * 2.0) as u32,
                (fixture.size.height * 2.0) as u32
            )
        );
    }

    #[test]
    fn ink_helper_rejects_uniform_image() {
        let uniform = RgbaImage::new(4, 4, vec![255; 4 * 4 * 4]);
        assert!(!verify_fixture_has_ink(&uniform));
        let mut pixels = vec![255; 4 * 4 * 4];
        pixels[0] = 0;
        let varied = RgbaImage::new(4, 4, pixels);
        assert!(verify_fixture_has_ink(&varied));
        assert!(!verify_fixture_has_ink(&RgbaImage::default()));
    }
}
