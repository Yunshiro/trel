//! Builds the Trel component gallery semantic tree and renders it to HTML.
//!
//! ```bash
//! cargo run -p trel-render-html --example gallery -- examples/tasks/previews/components.html
//! cargo run -p trel-render-html --example gallery -- --drawer examples/tasks/previews/tasks-drawer.html
//! ```

use std::fs;
use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_html::{render_document, RenderOptions};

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

fn gallery_tree() -> SemanticTree {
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
fn drawer_tree() -> SemanticTree {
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let drawer_mode = args.iter().any(|arg| arg == "--drawer");
    let out = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .cloned()
        .unwrap_or_else(|| {
            if drawer_mode {
                "examples/tasks/previews/tasks-drawer.html".to_string()
            } else {
                "examples/tasks/previews/components.html".to_string()
            }
        });
    let html = if drawer_mode {
        let options = RenderOptions {
            status: "Drawer preview".into(),
            subtitle: "A right-side drawer sheet in the Geist Light language — hairline header, scrim, stacked filter controls and a clear primary action.".into(),
            footer_left: "Trel · drawer preview".into(),
            footer_right: "Geist Light · semantic tree → HTML".into(),
            interactive: false,
            preview_token: None,
        };
        render_document(&drawer_tree(), &options)
    } else {
        let options = RenderOptions {
            status: "Component gallery".into(),
            subtitle: "Buttons, inputs, selection controls, tags, progress, loading, tabs, banners, icon buttons, tooltips, scrollbars and empty states in the Geist Light language — every state painted straight from the semantic node state.".into(),
            footer_left: "Trel · component gallery".into(),
            footer_right: "Geist Light · semantic tree → HTML".into(),
            interactive: false,
            preview_token: None,
        };
        render_document(&gallery_tree(), &options)
    };
    if let Some(parent) = std::path::Path::new(&out).parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    match fs::write(&out, &html) {
        Ok(()) => println!("wrote {out} ({} bytes)", html.len()),
        Err(error) => {
            eprintln!("error: cannot write {out}: {error}");
            std::process::exit(1);
        }
    }
}
