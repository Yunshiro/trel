use trel_core::{Action, Node, Role, SemanticTree};
use trel_render_html::{escape_html, render_document, RenderOptions};

fn render_single(node: Node) -> String {
    let tree = SemanticTree::new(
        Node::new("app", Role::Window, "App")
            .child(Node::new("screen", Role::Screen, "Screen").child(node)),
    );
    render_document(&tree, &RenderOptions::default())
}

fn malicious_text() -> String {
    format!(
        "<script>alert(\"x\")</script> & 'single' \"double\" \u{0}\u{1b}[31m {} {}",
        "漢字🙂".repeat(32),
        "A".repeat(2048)
    )
}

fn malicious_id(role: Role) -> String {
    format!(
        "evil/{}<script>\" onmouseover=\"alert(1)\"/{}",
        role.as_str(),
        "x".repeat(128)
    )
}

fn malicious_node(role: Role) -> Node {
    let id = malicious_id(role);
    let label = malicious_text();
    let description = format!(
        "<img src=x onerror=alert(1)> </style><script>alert('d')</script> {}",
        "描述".repeat(200)
    );
    let mut node = Node::new(&id, role, &label)
        .description(description)
        .value("javascript:alert(1)")
        .child(Node::new(
            format!("{id}/child"),
            Role::Text,
            "child <script>alert('child')</script>",
        ))
        .origin(trel_core::Origin::user_content("external:<script>"));
    node.state.checked = Some(true);
    node.state.selected = true;
    node.state.expanded = Some(true);
    node.state.required = true;
    node.state.busy = true;
    node.state.invalid = Some("<img src=x onerror=alert(2)>".into());
    // A few components need at least one child to render their main container.
    if matches!(role, Role::Carousel) {
        node.children = vec![Node::new(
            format!("{id}/slide"),
            Role::Text,
            "slide <script>alert('slide')</script>",
        )];
    }
    node
}

fn assert_no_injection(html: &str, context: &str) {
    assert!(!html.contains("<script"), "{context}: raw script tag");
    assert!(
        !html.contains("</style><script"),
        "{context}: raw style breakout"
    );
    assert!(
        !html.contains("<img src=x"),
        "{context}: raw image injection"
    );
    assert!(
        !html.contains("\" onmouseover=\""),
        "{context}: attribute injection"
    );
    assert!(
        !html.contains("\" onerror=\""),
        "{context}: event handler injection"
    );
}

fn expected_aria_markers(role: Role) -> &'static [&'static str] {
    match role {
        Role::Window => &["<main class=\"page\""],
        Role::Screen => &["<section class=\"stage zone\""],
        Role::Toolbar => &["role=\"toolbar\"", "aria-label=\""],
        Role::Heading => &["<h1 class=\"display\""],
        Role::Text => &["class=\"body-text\""],
        Role::Button => &["<button", "type=\"button\""],
        Role::IconButton => &["<button", "aria-label=\""],
        Role::TextInput => &["<label", "<input", "aria-invalid=\"true\""],
        Role::Textarea => &["<textarea", "aria-invalid=\"true\""],
        Role::Combobox => &["class=\"select", "aria-labelledby=\""],
        Role::Checkbox => &["role=\"checkbox\"", "aria-checked=\"true\""],
        Role::Radio => &["role=\"radio\"", "aria-checked=\"true\""],
        Role::Switch => &["role=\"switch\"", "aria-checked=\"true\""],
        Role::Table => &["role=\"grid\""],
        Role::ColumnHeader => &["gen-node", "data-role=\"column_header\""],
        Role::Row => &["class=\"g-row\""],
        Role::Cell => &["gen-node", "data-role=\"cell\""],
        Role::Tag => &["aria-pressed=\"true\""],
        Role::Avatar => &["role=\"img\"", "aria-label=\""],
        Role::Progress => &["role=\"progressbar\"", "aria-label=\""],
        Role::Spinner => &["role=\"progressbar\"", "aria-label=\""],
        Role::Skeleton => &["aria-hidden=\"true\""],
        Role::Scrollbar => &["role=\"scrollbar\"", "aria-orientation="],
        Role::Card => &["<section class=\"card", "<h3 class=\"card-title\""],
        Role::Banner => &["role=\"status\""],
        Role::Tooltip => &["role=\"tooltip\""],
        Role::Dialog => &["role=\"dialog\"", "aria-modal=\"true\"", "aria-label=\""],
        Role::Drawer => &["role=\"dialog\"", "aria-modal=\"true\"", "drawer-eyebrow"],
        Role::Status => &["class=\"inline-status\""],
        Role::Empty => &["role=\"status\""],
        Role::Toast => &["role=\"status\""],
        Role::List => &["role=\"list\""],
        Role::ListItem => &["role=\"listitem\""],
        Role::TabList => &["role=\"tablist\"", "aria-label=\""],
        Role::Tab => &["role=\"tab\"", "aria-selected=\"true\""],
        Role::Separator => &["role=\"separator\""],
        Role::Stack => &["role=\"group\""],
        Role::Positioned => &["class=\"trel-positioned\""],
        Role::Grid => &["role=\"group\"", "class=\"trel-grid\""],
        Role::Wrap => &["role=\"group\"", "class=\"trel-wrap\""],
        Role::Padding => &["class=\"trel-padding\""],
        Role::Spacer => &["aria-hidden=\"true\""],
        Role::Scroll => &["role=\"group\"", "tabindex=\"0\""],
        Role::Icon => &["role=\"img\"", "aria-label=\""],
        Role::Image => &["trel-image--fallback\"", "role=\"img\""],
        Role::Badge => &["trel-badge-"],
        Role::Slider => &["type=\"range\""],
        Role::NumberInput => &["type=\"number\""],
        Role::Search => &["type=\"search\""],
        Role::MultiSelect => &["trel-multiselect", "aria-labelledby=\""],
        Role::SegmentedButton => &["role=\"group\"", "trel-segmented"],
        Role::DatePicker => &["role=\"group\"", "trel-datepicker"],
        Role::TimePicker => &["type=\"time\""],
        Role::PopupMenu => &["role=\"menu\""],
        Role::BottomSheet => &["role=\"dialog\"", "aria-modal=\"true\"", "sheet-scrim"],
        Role::LoadingOverlay => &["role=\"status\"", "aria-live=\"polite\""],
        Role::ConfirmDialog => &["role=\"alertdialog\"", "aria-modal=\"true\""],
        Role::Form => &["role=\"form\""],
        Role::FormField => &["trel-form-field", "role=\"alert\""],
        Role::Pagination => &["role=\"navigation\""],
        Role::ExpansionTile => &["aria-expanded=\"true\""],
        Role::Breadcrumb => &["role=\"navigation\"", "trel-breadcrumb"],
        Role::TreeView => &["role=\"tree\"", "aria-label=\""],
        Role::Stepper => &["class=\"trel-stepper\""],
        Role::Chip => &["trel-chip"],
        Role::Upload => &["role=\"group\"", "trel-upload"],
        Role::ColorPicker => &["type=\"color\""],
        Role::Rating => &["role=\"group\"", "trel-rating"],
        Role::TagInput => &["trel-tag-input"],
        Role::MaskedInput => &["trel-masked"],
        Role::OtpInput => &["trel-otp"],
        Role::Timeline => &["trel-timeline"],
        Role::Carousel => &[
            "role=\"group\"",
            "aria-roledescription=\"carousel\"",
            "aria-label=\"",
        ],
        Role::Calendar => &["role=\"group\"", "trel-datepicker"],
        Role::Statistic => &["trel-stat"],
        Role::Chart => &["role=\"img\"", "trel-chart"],
        Role::Heatmap => &["role=\"img\"", "trel-heatmap"],
        Role::CodeViewer => &["<pre class=\"trel-code\"", "aria-label=\""],
        Role::RichText => &["class=\"trel-richtext\""],
        Role::TabPanel => &["role=\"tabpanel\""],
        Role::Popover => &["role=\"dialog\"", "trel-popover"],
        Role::HoverCard => &["role=\"dialog\"", "trel-hovercard"],
        Role::CommandPalette => &["role=\"dialog\"", "trel-command"],
        Role::ContextMenu => &["role=\"menu\"", "trel-menu--context"],
        Role::RefreshIndicator => &["role=\"status\"", "aria-live=\"polite\""],
        Role::AppBar => &["role=\"banner\""],
        Role::NavigationBar => &["role=\"navigation\""],
        Role::NavigationRail => &["role=\"navigation\""],
        Role::NavigationDrawer => &["role=\"navigation\"", "trel-navdrawer"],
        Role::Scaffold => &["trel-scaffold"],
        Role::Map => &["role=\"img\"", "trel-map"],
        Role::WebView => &["trel-webview--fallback\"", "Blocked or missing URL"],
        Role::Video => &["trel-video--fallback\"", "Blocked or missing media URL"],
        Role::Canvas => &["<canvas", "role=\"img\"", "aria-label=\""],
    }
}

#[test]
fn all_94_roles_escape_malicious_text_and_emit_data_node() {
    assert_eq!(Role::ALL.len(), 94);
    for role in Role::ALL {
        let node = malicious_node(role);
        let id = node.id.clone();
        let escaped_id = escape_html(&id);
        let context = format!("role {}", role.as_str());
        let html = match role {
            Role::Window => {
                let root = Node::new(&id, Role::Window, malicious_text())
                    .description(malicious_text())
                    .child(Node::new("screen", Role::Screen, "Screen"));
                render_document(&SemanticTree::new(root), &RenderOptions::default())
            }
            Role::Screen => {
                let root = Node::new("app", Role::Window, "App").child(Node::new(
                    &id,
                    Role::Screen,
                    malicious_text(),
                ));
                render_document(&SemanticTree::new(root), &RenderOptions::default())
            }
            _ => render_single(node),
        };
        assert_no_injection(&html, &context);
        assert!(
            html.contains(&format!("data-node=\"{escaped_id}\"")),
            "{context}: missing escaped data-node for malicious id"
        );
        for marker in expected_aria_markers(role) {
            assert!(
                html.contains(marker),
                "{context}: missing semantic marker {marker:?}"
            );
        }
        let again = match role {
            Role::Window => {
                let root = Node::new(&id, Role::Window, malicious_text())
                    .description(malicious_text())
                    .child(Node::new("screen", Role::Screen, "Screen"));
                render_document(&SemanticTree::new(root), &RenderOptions::default())
            }
            Role::Screen => {
                let root = Node::new("app", Role::Window, "App").child(Node::new(
                    &id,
                    Role::Screen,
                    malicious_text(),
                ));
                render_document(&SemanticTree::new(root), &RenderOptions::default())
            }
            _ => render_single(malicious_node(role)),
        };
        assert_eq!(html, again, "{context}: rendering must be deterministic");
    }
}

fn url_node(id: &str, role: Role, raw: Option<&str>) -> Node {
    let mut node = Node::new(id, role, "Safe label");
    if let Some(raw) = raw {
        node = node.value(raw);
    }
    node
}

fn render_url_case(raw: Option<&str>, role: Role, suffix: &str) -> String {
    render_single(url_node(&format!("url/{suffix}"), role, raw))
}

#[test]
fn url_allowlists_fall_back_safely_for_every_media_role() {
    // (raw URL, image ok, avatar ok, web_view ok, video ok, rich_text link ok)
    let cases: &[(&str, bool, bool, bool, bool, bool)] = &[
        ("javascript:alert(1)", false, false, false, false, false),
        ("JaVaScRiPt:alert(1)", false, false, false, false, false),
        ("  javascript:alert(1)  ", false, false, false, false, false),
        ("java\nscript:alert(1)", false, false, false, false, false),
        ("\tjavascript:alert(1)", false, false, false, false, false),
        (
            "data:text/html,<script>alert(1)</script>",
            false,
            false,
            false,
            false,
            false,
        ),
        (
            "data:image/png;base64,AAAA",
            true,
            true,
            false,
            false,
            false,
        ),
        (
            "data:image/svg+xml;base64,AAAA",
            true,
            true,
            false,
            false,
            false,
        ),
        (
            "data:image/bmp;base64,AAAA",
            false,
            false,
            false,
            false,
            false,
        ),
        (
            "data:video/mp4;base64,AAAA",
            false,
            false,
            false,
            true,
            false,
        ),
        (
            "data:audio/mpeg;base64,AAAA",
            false,
            false,
            false,
            true,
            false,
        ),
        ("vbscript:msgbox", false, false, false, false, false),
        ("file:///etc/passwd", false, false, false, false, false),
        (
            "blob:https://example.com/id",
            false,
            false,
            false,
            false,
            false,
        ),
        ("//evil.example/x", false, false, false, false, false),
        ("/relative/path.png", true, true, false, true, true),
        ("assets/logo.png", true, true, false, true, true),
        ("../secrets.txt", true, true, false, true, true),
        ("#section-1", true, true, false, true, true),
        (
            "https://example.com/image.png",
            true,
            true,
            true,
            true,
            true,
        ),
        ("HTTP://EXAMPLE.COM/a.png", true, true, true, true, true),
        ("http://example.com/a.mp4", true, true, true, true, true),
        ("mailto:ada@example.com", false, false, false, false, true),
        (
            "https://example.com/\" onload=\"alert",
            true,
            true,
            true,
            true,
            true,
        ),
    ];

    for (index, &(raw, image_ok, avatar_ok, webview_ok, video_ok, link_ok)) in
        cases.iter().enumerate()
    {
        let escaped = escape_html(raw.trim());
        let context = format!("url case {index}: {raw:?}");

        let image_html = render_url_case(Some(raw), Role::Image, &format!("image-{index}"));
        assert_no_injection(&image_html, &context);
        if image_ok {
            assert!(
                image_html.contains(&format!("src=\"{escaped}\"")),
                "{context}: image should allow escaped src"
            );
            assert!(!image_html.contains("trel-image--fallback\""), "{context}");
        } else {
            assert!(
                image_html.contains("trel-image--fallback\""),
                "{context}: image must fall back"
            );
            assert!(
                !image_html.contains("<img "),
                "{context}: image emitted <img>"
            );
        }

        let avatar_html = render_url_case(Some(raw), Role::Avatar, &format!("avatar-{index}"));
        assert_no_injection(&avatar_html, &context);
        if avatar_ok {
            assert!(
                avatar_html.contains(&format!("src=\"{escaped}\"")),
                "{context}: avatar should allow escaped src"
            );
        } else {
            assert!(
                !avatar_html.contains("<img "),
                "{context}: avatar emitted <img> for unsafe URL"
            );
        }

        let webview_html = render_url_case(Some(raw), Role::WebView, &format!("webview-{index}"));
        assert_no_injection(&webview_html, &context);
        if webview_ok {
            assert!(
                webview_html.contains(&format!("src=\"{escaped}\"")),
                "{context}: web_view should allow escaped src"
            );
            assert!(webview_html.contains("sandbox=\"allow-scripts allow-forms allow-popups\""));
            assert!(webview_html.contains("referrerpolicy=\"no-referrer\""));
        } else {
            assert!(
                webview_html.contains("trel-webview--fallback\""),
                "{context}: web_view must fall back"
            );
            assert!(
                !webview_html.contains("<iframe "),
                "{context}: web_view emitted <iframe>"
            );
        }

        let video_html = render_url_case(Some(raw), Role::Video, &format!("video-{index}"));
        assert_no_injection(&video_html, &context);
        if video_ok {
            assert!(
                video_html.contains(&format!("src=\"{escaped}\"")),
                "{context}: video should allow escaped src"
            );
            assert!(video_html.contains("class=\"trel-video\""));
        } else {
            assert!(
                video_html.contains("trel-video--fallback\""),
                "{context}: video must fall back"
            );
            assert!(
                !video_html.contains("<video "),
                "{context}: video emitted <video>"
            );
        }

        // RichText Markdown links use the same link href allowlist.
        let link_tree = SemanticTree::new(Node::new("app", Role::Window, "App").child(
            Node::new("screen", Role::Screen, "Screen").child(
                Node::new("rich", Role::RichText, "").value(format!("before [docs]({raw}) after")),
            ),
        ));
        let link_html = render_document(&link_tree, &RenderOptions::default());
        assert_no_injection(&link_html, &context);
        if link_ok {
            assert!(
                link_html.contains(&format!(
                    "<a href=\"{escaped}\" rel=\"noopener noreferrer\">docs</a>"
                )),
                "{context}: rich_text link should allow escaped href"
            );
        } else {
            assert!(
                !link_html.contains("<a "),
                "{context}: rich_text emitted an unsafe link"
            );
            assert!(link_html.contains("before"), "{context}");
            assert!(link_html.contains("after"), "{context}");
        }
    }

    // Missing or empty URLs fall back without emitting dangerous elements.
    for role in [Role::Image, Role::Avatar, Role::WebView, Role::Video] {
        for raw in [None, Some(""), Some("   ")] {
            let html = render_url_case(raw, role, &format!("missing-{}", role.as_str()));
            assert_no_injection(&html, &format!("missing url {role:?} {raw:?}"));
            match role {
                Role::Image => assert!(html.contains("trel-image--fallback\"")),
                Role::WebView => assert!(html.contains("trel-webview--fallback\"")),
                Role::Video => assert!(html.contains("trel-video--fallback\"")),
                Role::Avatar => assert!(!html.contains("<img ")),
                _ => {}
            }
        }
    }

    // Quotes and markup inside an allowed URL are escaped as attribute text.
    let quoted = "https://example.com/<script>alert(1)</script>";
    for role in [Role::Image, Role::WebView, Role::Video] {
        let html = render_url_case(Some(quoted), role, &format!("quoted-{}", role.as_str()));
        assert!(!html.contains("<script"), "{role:?}");
        assert!(html.contains("&lt;script&gt;"), "{role:?}");
        assert!(
            html.contains("src=\"https://example.com/&lt;script&gt;"),
            "{role:?}"
        );
    }
}

#[test]
fn duplicate_node_ids_and_labels_render_deterministically_without_injection() {
    let label = "<b>Same</b> & \"quoted\" 'single'";
    let tree = SemanticTree::new(Node::new("app", Role::Window, "App").child(
        Node::new("screen", Role::Screen, "Screen").children(vec![
            Node::new("dup", Role::Button, label).action(Action::Click),
            Node::new("dup", Role::Button, label).action(Action::Click),
            Node::new("dup-input", Role::TextInput, label).value("first"),
            Node::new("dup-input", Role::TextInput, label).value("second"),
            Node::new("dup-text", Role::Text, label).value(label),
            Node::new("dup-text", Role::Text, label).value(label),
        ]),
    ));
    let first = render_document(&tree, &RenderOptions::default());
    let second = render_document(&tree, &RenderOptions::default());
    assert_eq!(first, second);
    assert_no_injection(&first, "duplicate nodes");
    assert_eq!(first.matches("data-node=\"dup\"").count(), 2);
    assert_eq!(first.matches("data-node=\"dup-input\"").count(), 2);
    assert_eq!(first.matches("data-node=\"dup-text\"").count(), 2);
    let escaped_label = escape_html(label);
    assert!(first.matches(&escaped_label).count() >= 6);
    assert!(!first.contains("<b>"));
    assert!(!first.contains("<b "));
    assert!(first.contains("value=\"first\""));
    assert!(first.contains("value=\"second\""));
}

fn representative_node(role: Role, id: &str) -> Node {
    let label = format!("Label {}", role.as_str());
    let mut node = Node::new(id, role, label);
    match role {
        Role::Image | Role::Avatar => node.value = Some("data:image/png;base64,AAAA".into()),
        Role::WebView => node.value = Some("https://example.com/embed".into()),
        Role::Video => node.value = Some("https://example.com/demo.mp4".into()),
        Role::Slider => {
            node.value = Some("40".into());
            node.description = Some("min=0 max=100 step=5 suffix=%".into());
        }
        Role::NumberInput => {
            node.value = Some("20".into());
            node.description = Some("min=1 max=100 step=5".into());
        }
        Role::DatePicker | Role::Calendar => node.value = Some("2026-12-25".into()),
        Role::TimePicker => node.value = Some("09:30".into()),
        Role::ColorPicker => node.value = Some("#0070F3".into()),
        Role::Progress => node.value = Some("60".into()),
        Role::Rating => node.value = Some("3".into()),
        Role::Skeleton => node.value = Some("120px".into()),
        Role::Scrollbar => node.value = Some("0.5".into()),
        Role::Pagination => {
            node.value = Some("1".into());
            node.description = Some("pages=2".into());
        }
        Role::OtpInput => {
            node.value = Some("123".into());
            node.description = Some("length=6".into());
        }
        Role::CodeViewer => {
            node.value = Some("let x = 1;".into());
            node.description = Some("code lang=rust".into());
        }
        Role::RichText => node.value = Some("# Title\n\nHello **world**".into()),
        Role::Chart | Role::Heatmap => node.value = Some("1,2,3,4".into()),
        Role::Carousel => {
            node.value = Some("0".into());
            node = node.child(Node::new(format!("{id}/slide"), Role::Text, "Slide"));
        }
        Role::Table => {
            node = node
                .child(Node::new(
                    format!("{id}/header"),
                    Role::ColumnHeader,
                    "Name",
                ))
                .child(
                    Node::new(format!("{id}/row"), Role::Row, "Row")
                        .child(Node::new(format!("{id}/cell"), Role::Cell, "Name").value("Alpha")),
                );
        }
        Role::Map => node.value = Some("37.7749, -122.4194".into()),
        Role::Canvas => node.description = Some("w=240 h=140".into()),
        Role::Grid => node.description = Some("cols=2 gap=8".into()),
        _ => {}
    }
    node
}

#[test]
fn gallery_style_tree_renders_every_role() {
    let mut children = vec![Node::new("all/page-heading", Role::Heading, "All roles")];
    let mut card = Node::new("all/card", Role::Card, "Gallery");
    for role in Role::ALL {
        if matches!(role, Role::Window | Role::Screen) {
            continue;
        }
        let id = format!("all/{}", role.as_str());
        card = card.child(representative_node(role, &id));
    }
    children.push(card);
    let tree = SemanticTree::new(
        Node::new("all/window", Role::Window, "Gallery")
            .child(Node::new("all/screen", Role::Screen, "Gallery").children(children)),
    );
    let html = render_document(&tree, &RenderOptions::default());
    assert!(!html.contains("<script"));
    for role in Role::ALL {
        let id = match role {
            Role::Window => "all/window".to_string(),
            Role::Screen => "all/screen".to_string(),
            other => format!("all/{}", other.as_str()),
        };
        assert!(
            html.contains(&format!("data-node=\"{}\"", escape_html(&id))),
            "gallery missing role {} with id {id}",
            role.as_str()
        );
    }
    assert!(html.contains("role=\"grid\""));
    assert!(html.contains("role=\"dialog\""));
    assert!(html.contains("role=\"navigation\""));
    assert!(html.contains("trel-richtext"));
}
