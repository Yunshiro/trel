use trel_core::{Action, Node, Origin, Role, SemanticTree};
use trel_render_html::{render_document, RenderOptions};

/// Stable structural digest over the semantic tags/attributes of the rendered body.
///
/// The digest ignores `<style>` contents, text content and presentation-only `class`/`style`
/// attributes, so theme/CSS tweaks and copy edits do not change it. When component markup,
/// semantics, `data-node` hooks or ARIA attributes are changed intentionally, run this test
/// and update `STABLE_STRUCTURE_HASH` with the reported value from the assertion output.
const STABLE_STRUCTURE_HASH: &str = "b740862c843752e8";

fn node(id: &str, role: Role, label: &str) -> Node {
    Node::new(id, role, label)
}

fn stability_tree() -> SemanticTree {
    let toolbar = node("screens.Tasks/toolbar", Role::Toolbar, "Tasks toolbar")
        .child(node("screens.Tasks/toolbar/new", Role::Button, "Create task").action(Action::Click))
        .child(
            node(
                "screens.Tasks/toolbar/filter/done",
                Role::Combobox,
                "Filter: Done",
            )
            .value("All")
            .description("Options: All, Open, Done"),
        );

    let table = node("screens.Tasks/table", Role::Table, "Tasks")
        .description("sticky dense")
        .children(vec![
            node(
                "screens.Tasks/table/header/done",
                Role::ColumnHeader,
                "Done",
            ),
            node(
                "screens.Tasks/table/header/title",
                Role::ColumnHeader,
                "Title",
            )
            .action(Action::Click)
            .value("asc"),
            node("screens.Tasks/table/row/1", Role::Row, "Row one")
                .selected(true)
                .origin(Origin::app_data("store:tasks"))
                .child({
                    let mut checkbox =
                        node("screens.Tasks/table/row/1/done", Role::Checkbox, "Done")
                            .action(Action::Click);
                    checkbox.state.checked = Some(true);
                    checkbox
                })
                .child(
                    node("screens.Tasks/table/row/1/title", Role::Cell, "Title")
                        .value("Ship the component set")
                        .action(Action::SetText),
                )
                .child(
                    node(
                        "screens.Tasks/table/row/1/priority",
                        Role::Combobox,
                        "Priority",
                    )
                    .value("High")
                    .action(Action::SetValue),
                )
                .child(
                    node("screens.Tasks/table/row/1/edit", Role::Button, "Edit")
                        .description("small")
                        .action(Action::Click),
                ),
        ]);

    let card = node("screens.Tasks/card", Role::Card, "Controls")
        .description("wide")
        .children(vec![
            table,
            node("screens.Tasks/card/title", Role::TextInput, "Title")
                .value("Draft")
                .required(true)
                .action(Action::SetText),
            node("screens.Tasks/card/notes", Role::Textarea, "Notes")
                .value("Line one")
                .description("Optional details"),
            node("screens.Tasks/card/notify", Role::Switch, "Notify").checked(true),
            node("screens.Tasks/card/tags", Role::Row, "Tags").children(vec![
                node("screens.Tasks/card/tag-open", Role::Tag, "Open").selected(true),
                node("screens.Tasks/card/tag-high", Role::Tag, "High").description("ink"),
            ]),
            node("screens.Tasks/card/tabs", Role::TabList, "Sections").children(vec![
                node("screens.Tasks/card/tab-overview", Role::Tab, "Overview").selected(true),
                node("screens.Tasks/card/tab-activity", Role::Tab, "Activity").enabled(false),
            ]),
            node("screens.Tasks/card/progress", Role::Progress, "Build").value("64"),
            node("screens.Tasks/card/banner", Role::Banner, "Synced").value("All changes saved."),
            node("screens.Tasks/card/image", Role::Image, "Missing preview")
                .value("javascript:alert(1)"),
            node("screens.Tasks/card/avatar", Role::Avatar, "Ada Lovelace").description("lg"),
            node("screens.Tasks/card/badge", Role::Badge, "Unread").value("3"),
            node("screens.Tasks/card/icon", Role::Icon, "Search").value("search"),
        ]);

    let toast = node("screens.Tasks/toast", Role::Toast, "Deleted 1 task")
        .child(node("screens.Tasks/toast/undo", Role::Button, "Undo").action(Action::Click));
    let dialog = node("dialog.TaskForm", Role::Dialog, "Create task").children(vec![
        node("dialog.TaskForm/title", Role::TextInput, "Title").value("Draft"),
        node("dialog.TaskForm/cancel", Role::Button, "Cancel").action(Action::Click),
        node("dialog.TaskForm/primary", Role::Button, "Save").action(Action::Click),
    ]);

    SemanticTree::new(node("app", Role::Window, "Trel").children(vec![
            node("screens.Tasks", Role::Screen, "Tasks")
                .child(node("screens.Tasks/heading", Role::Heading, "Tasks"))
                .child(toolbar)
                .child(card),
            toast,
            dialog,
        ]))
}

fn fnv1a_64(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn parse_tag(inner: &str) -> (String, Vec<(String, String)>) {
    let mut chars = inner.char_indices().peekable();
    let mut name = String::new();
    while let Some(&(_, ch)) = chars.peek() {
        if ch.is_whitespace() || ch == '/' {
            break;
        }
        name.push(ch);
        chars.next();
    }
    let mut attrs = Vec::new();
    while let Some(&(index, ch)) = chars.peek() {
        if ch.is_whitespace() || ch == '/' {
            chars.next();
            let _ = index;
            continue;
        }
        let mut key = String::new();
        let mut value = String::new();
        let mut has_value = false;
        while let Some(&(_, ch)) = chars.peek() {
            chars.next();
            if ch.is_whitespace() {
                break;
            }
            if ch == '=' {
                has_value = true;
                break;
            }
            key.push(ch);
        }
        if has_value {
            if let Some(&(_, quote)) = chars.peek() {
                if quote == '"' || quote == '\'' {
                    chars.next();
                    while let Some(&(_, ch)) = chars.peek() {
                        chars.next();
                        if ch == quote {
                            break;
                        }
                        value.push(ch);
                    }
                } else {
                    while let Some(&(_, ch)) = chars.peek() {
                        if ch.is_whitespace() {
                            break;
                        }
                        chars.next();
                        value.push(ch);
                    }
                }
            }
        }
        if !key.is_empty() {
            attrs.push((key, value));
        }
    }
    (name, attrs)
}

fn semantic_attrs(attrs: &[(String, String)]) -> Vec<(&str, &str)> {
    let mut selected: Vec<(&str, &str)> = attrs
        .iter()
        .filter(|(name, _)| {
            name.starts_with("aria-")
                || name.starts_with("data-")
                || matches!(
                    name.as_str(),
                    "role" | "type" | "name" | "href" | "src" | "disabled" | "required" | "checked"
                )
        })
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    selected.sort_unstable();
    selected
}

fn structural_projection(html: &str) -> String {
    let body_start = html.find("<body").expect("body tag");
    let body = &html[body_start..];
    let bytes = body.as_bytes();
    let mut index = 0usize;
    let mut out = String::new();
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }
        let Some(close_rel) = body[index + 1..].find('>') else {
            break;
        };
        let inner = &body[index + 1..index + 1 + close_rel];
        index += close_rel + 2;
        if inner.starts_with('/') || inner.starts_with('!') {
            continue;
        }
        let (tag, attrs) = parse_tag(inner);
        if tag.is_empty() || tag == "style" || tag == "script" {
            continue;
        }
        out.push('<');
        out.push_str(&tag);
        for (name, value) in semantic_attrs(&attrs) {
            out.push(' ');
            out.push_str(name);
            out.push('=');
            out.push_str(value);
        }
        out.push('>');
    }
    out
}

fn data_node_ids(html: &str) -> Vec<String> {
    let marker = "data-node=\"";
    let mut ids = Vec::new();
    let mut rest = html;
    while let Some(index) = rest.find(marker) {
        rest = &rest[index + marker.len()..];
        if let Some(end) = rest.find('"') {
            ids.push(rest[..end].to_string());
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }
    ids.sort();
    ids.dedup();
    ids
}

#[test]
fn stable_key_component_structure_is_deterministic_and_semantic() {
    let tree = stability_tree();
    let html = render_document(&tree, &RenderOptions::default());
    let again = render_document(&tree, &RenderOptions::default());
    assert_eq!(html, again, "static rendering must be deterministic");
    assert!(!html.contains("<script"));
    assert!(!html.contains("javascript:alert"));
    assert!(html.contains("trel-image--fallback\""));

    // Key semantics and accessibility attributes.
    assert!(html.contains("<h1 class=\"display\" data-node=\"screens.Tasks/heading\">Tasks</h1>"));
    assert!(html.contains("role=\"toolbar\" aria-label=\"Tasks toolbar\""));
    assert!(html.contains("role=\"grid\""));
    assert!(html.contains("class=\"btn btn--primary\""));
    assert!(html.contains("role=\"checkbox\" aria-checked=\"true\""));
    assert!(html.contains("class=\"select-inline\""));
    assert!(html.contains("class=\"tabs\""));
    assert!(html.contains("role=\"dialog\" aria-modal=\"true\" aria-label=\"Create task\""));
    assert!(html.contains("class=\"toast\" role=\"status\""));
    assert!(html.contains("class=\"table table--sticky table--dense\""));

    let expected_ids = [
        "app",
        "dialog.TaskForm",
        "dialog.TaskForm/cancel",
        "dialog.TaskForm/primary",
        "dialog.TaskForm/title",
        "screens.Tasks",
        "screens.Tasks/card",
        "screens.Tasks/card/avatar",
        "screens.Tasks/card/badge",
        "screens.Tasks/card/banner",
        "screens.Tasks/card/icon",
        "screens.Tasks/card/image",
        "screens.Tasks/card/notes",
        "screens.Tasks/card/notify",
        "screens.Tasks/card/progress",
        "screens.Tasks/card/tab-activity",
        "screens.Tasks/card/tab-overview",
        "screens.Tasks/card/tabs",
        "screens.Tasks/card/tag-high",
        "screens.Tasks/card/tag-open",
        "screens.Tasks/card/tags",
        "screens.Tasks/card/title",
        "screens.Tasks/heading",
        "screens.Tasks/table",
        "screens.Tasks/table/header/done",
        "screens.Tasks/table/header/title",
        "screens.Tasks/table/row/1",
        "screens.Tasks/table/row/1/done",
        "screens.Tasks/table/row/1/edit",
        "screens.Tasks/table/row/1/priority",
        "screens.Tasks/table/row/1/title",
        "screens.Tasks/toast",
        "screens.Tasks/toast/undo",
        "screens.Tasks/toolbar",
        "screens.Tasks/toolbar/filter/done",
        "screens.Tasks/toolbar/new",
    ];
    let actual_ids = data_node_ids(&html);
    assert_eq!(actual_ids, expected_ids);

    let projection = structural_projection(&html);
    assert!(!projection.is_empty());
    let digest = fnv1a_64(&projection);
    assert_eq!(
        digest, STABLE_STRUCTURE_HASH,
        "semantic structure changed. If this was intentional, update STABLE_STRUCTURE_HASH \
         in crates/trel-render-html/tests/html_stability.rs to {digest:?}. Projection:\n{projection}"
    );
}
