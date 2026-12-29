use trel_core::{Node, Role, SemanticTree};
use trel_render_html::markdown::{
    render_inline_html, render_markdown_html, Block, Inline, ListBlock, ListItem, ListKind,
    MarkdownDocument, TableAlignment, TableBlock,
};
use trel_render_html::{render_document, RenderOptions};

fn text(value: &str) -> Inline {
    Inline::Text(value.to_string())
}

#[test]
fn parses_headings_and_horizontal_rule() {
    let doc = MarkdownDocument::parse(
        "# One\n## Two ##\n### Three\n#### Four\n##### Five\n###### Six\n\n---\n",
    );
    assert_eq!(
        doc.blocks,
        vec![
            Block::Heading {
                level: 1,
                content: vec![text("One")],
            },
            Block::Heading {
                level: 2,
                content: vec![text("Two")],
            },
            Block::Heading {
                level: 3,
                content: vec![text("Three")],
            },
            Block::Heading {
                level: 4,
                content: vec![text("Four")],
            },
            Block::Heading {
                level: 5,
                content: vec![text("Five")],
            },
            Block::Heading {
                level: 6,
                content: vec![text("Six")],
            },
            Block::HorizontalRule,
        ]
    );
}

#[test]
fn parses_paragraphs_and_inline_formatting() {
    let doc = MarkdownDocument::parse(
        "Text with *em*, **strong**, `code`, ~~gone~~, ***both***, **bold *nested***, and [link](https://example.com).\nSecond line with \\*literal\\* and snake_case_name.",
    );
    assert_eq!(
        doc.blocks,
        vec![Block::Paragraph {
            content: vec![
                text("Text with "),
                Inline::Emphasis(vec![text("em")]),
                text(", "),
                Inline::Strong(vec![text("strong")]),
                text(", "),
                Inline::Code("code".into()),
                text(", "),
                Inline::Strikethrough(vec![text("gone")]),
                text(", "),
                Inline::Strong(vec![Inline::Emphasis(vec![text("both")])]),
                text(", "),
                Inline::Strong(vec![text("bold "), Inline::Emphasis(vec![text("nested")])]),
                text(", and "),
                Inline::Link {
                    label: vec![text("link")],
                    href: "https://example.com".into(),
                },
                text("."),
                Inline::SoftBreak,
                text("Second line with *literal* and snake_case_name."),
            ],
        }]
    );
}

#[test]
fn parses_nested_lists_and_ordered_list_start() {
    let doc = MarkdownDocument::parse(
        "- one\n  - nested a\n  - nested b\n- two with **bold**\n\n3. third\n4. fourth\n",
    );
    assert_eq!(
        doc.blocks,
        vec![
            Block::List(ListBlock {
                kind: ListKind::Unordered,
                start: None,
                items: vec![
                    ListItem {
                        content: vec![text("one")],
                        blocks: vec![Block::List(ListBlock {
                            kind: ListKind::Unordered,
                            start: None,
                            items: vec![
                                ListItem {
                                    content: vec![text("nested a")],
                                    blocks: Vec::new(),
                                },
                                ListItem {
                                    content: vec![text("nested b")],
                                    blocks: Vec::new(),
                                },
                            ],
                        })],
                    },
                    ListItem {
                        content: vec![text("two with "), Inline::Strong(vec![text("bold")])],
                        blocks: Vec::new(),
                    },
                ],
            }),
            Block::List(ListBlock {
                kind: ListKind::Ordered,
                start: Some(3),
                items: vec![
                    ListItem {
                        content: vec![text("third")],
                        blocks: Vec::new(),
                    },
                    ListItem {
                        content: vec![text("fourth")],
                        blocks: Vec::new(),
                    },
                ],
            }),
        ]
    );
}

#[test]
fn parses_blockquotes_and_fenced_code_blocks() {
    let doc = MarkdownDocument::parse(
        "> Quoted **text**\n>\n> - quoted item\n\n```rust\nfn main() {\n    println!(\"hi <script>\");\n}\n```\n\n```\nplain\n```\n",
    );
    assert_eq!(
        doc.blocks,
        vec![
            Block::BlockQuote {
                blocks: vec![
                    Block::Paragraph {
                        content: vec![text("Quoted "), Inline::Strong(vec![text("text")]),],
                    },
                    Block::List(ListBlock {
                        kind: ListKind::Unordered,
                        start: None,
                        items: vec![ListItem {
                            content: vec![text("quoted item")],
                            blocks: Vec::new(),
                        }],
                    }),
                ],
            },
            Block::CodeBlock {
                language: Some("rust".into()),
                code: "fn main() {\n    println!(\"hi <script>\");\n}".into(),
            },
            Block::CodeBlock {
                language: None,
                code: "plain".into(),
            },
        ]
    );
}

#[test]
fn parses_tables_with_alignments_and_normalized_rows() {
    let doc = MarkdownDocument::parse(
        "| Name | Score | Notes |\n| :--- | ---: | :---: |\n| Ada | **10** | [profile](https://example.com) |\n| Bob | 8 |\n| Extra | 1 | 2 | ignored |\n",
    );
    assert_eq!(
        doc.blocks,
        vec![Block::Table(TableBlock {
            header: vec![vec![text("Name")], vec![text("Score")], vec![text("Notes")]],
            alignments: vec![
                TableAlignment::Left,
                TableAlignment::Right,
                TableAlignment::Center,
            ],
            rows: vec![
                vec![
                    vec![text("Ada")],
                    vec![Inline::Strong(vec![text("10")])],
                    vec![Inline::Link {
                        label: vec![text("profile")],
                        href: "https://example.com".into(),
                    }],
                ],
                vec![vec![text("Bob")], vec![text("8")], Vec::new()],
                vec![vec![text("Extra")], vec![text("1")], vec![text("2")]],
            ],
        })]
    );
}

#[test]
fn table_cells_keep_pipes_inside_code_and_unescape_escaped_pipes() {
    let doc =
        MarkdownDocument::parse("| Code | Escaped |\n| --- | --- |\n| `a|b` | left \\| right |\n");
    assert_eq!(
        doc.blocks,
        vec![Block::Table(TableBlock {
            header: vec![vec![text("Code")], vec![text("Escaped")]],
            alignments: vec![TableAlignment::None, TableAlignment::None],
            rows: vec![vec![
                vec![Inline::Code("a|b".into())],
                vec![text("left | right")],
            ]],
        })]
    );
}

#[test]
fn renders_structured_blocks_to_escaped_html() {
    let html = render_markdown_html(
        "# Title\n\nText **bold** *em* `code` ~~del~~ [link](https://example.com).\n\n- one\n  - nested\n- two\n\n3. three\n\n> quoted\n\n```rust\nfn main() {}\n```\n\n```\nplain\n```\n\n| Name | Score |\n| :--- | ---: |\n| Ada | 10 |\n\n---\n",
    );
    assert_eq!(
        html,
        "<h1>Title</h1><p>Text <strong>bold</strong> <em>em</em> <code>code</code> <del>del</del> <a href=\"https://example.com\" rel=\"noopener noreferrer\">link</a>.</p><ul><li>one<ul><li>nested</li></ul></li><li>two</li></ul><ol start=\"3\"><li>three</li></ol><blockquote><p>quoted</p></blockquote><div class=\"trel-codeblock\" data-trel-codeblock><div class=\"trel-codeblock-head\"><span class=\"trel-codeblock-lang\">rust</span><button class=\"trel-codeblock-copy\" type=\"button\" data-trel-copy-code aria-label=\"Copy code\">Copy</button></div><pre class=\"trel-codeblock-pre\"><code class=\"language-rust\">fn main() {}</code></pre></div><div class=\"trel-codeblock\" data-trel-codeblock><div class=\"trel-codeblock-head\"><button class=\"trel-codeblock-copy\" type=\"button\" data-trel-copy-code aria-label=\"Copy code\">Copy</button></div><pre class=\"trel-codeblock-pre\"><code>plain</code></pre></div><div class=\"trel-md-tablewrap\"><table class=\"trel-md-table\"><thead><tr><th data-align=\"left\">Name</th><th data-align=\"right\">Score</th></tr></thead><tbody><tr><td data-align=\"left\">Ada</td><td data-align=\"right\">10</td></tr></tbody></table></div><hr>"
    );
}

#[test]
fn richtext_role_renders_through_the_structured_model() {
    let tree = SemanticTree::new(Node::new("app", Role::Window, "App").child(
        Node::new("screen", Role::Screen, "App").child(
            Node::new("rich", Role::RichText, "").value(
                "## Notes\n\n```rust\nlet x = 1;\n```\n\n| A | B |\n| --- | --- |\n| 1 | 2 |",
            ),
        ),
    ));
    let html = render_document(&tree, &RenderOptions::default());
    assert!(html.contains(
        r#"<div class="trel-richtext" data-node="rich"><h2>Notes</h2><div class="trel-codeblock" data-trel-codeblock>"#
    ));
    assert!(html.contains(r#"data-trel-copy-code aria-label="Copy code">Copy</button>"#));
    assert!(html.contains(r#"<code class="language-rust">let x = 1;</code>"#));
    assert!(html.contains(r#"<table class="trel-md-table">"#));
    assert!(!html.contains("<script"));
}

#[test]
fn partial_and_unclosed_markdown_is_tolerated() {
    let doc = MarkdownDocument::parse("```rust\nlet x = 1;");
    assert_eq!(
        doc.blocks,
        vec![Block::CodeBlock {
            language: Some("rust".into()),
            code: "let x = 1;".into(),
        }]
    );

    let html = render_markdown_html("**bold [link](https://example.com");
    assert_eq!(html, "<p>**bold [link](https://example.com</p>");
    assert!(!html.contains("<a "));
    assert_eq!(render_markdown_html(""), "");
    assert_eq!(
        MarkdownDocument::parse("# A\r\n\r\n- x\r\n"),
        MarkdownDocument::parse("# A\n\n- x\n")
    );
}

#[test]
fn deeply_nested_input_is_bounded_and_does_not_panic() {
    let quote = format!("{}deep", "> ".repeat(64));
    let html = render_markdown_html(&quote);
    assert!(html.contains("deep"));

    let mut list = String::new();
    for level in 0..64 {
        if level > 0 {
            list.push('\n');
        }
        list.push_str(&"  ".repeat(level));
        list.push_str("- item\n");
    }
    let html = render_markdown_html(&list);
    assert!(html.contains("item"));
}

#[test]
fn escapes_untrusted_content_in_every_element() {
    let html = render_markdown_html(
        "# <script>alert(\"h\")</script>\n\nPara <img src=x onerror=alert(1)> **bold <svg onload=alert(2)>** *em <iframe>* `code <script>alert(3)</script>` ~~strike <script>~~ [click me <script>](https://example.com/<script>alert(4)</script>) [bad](javascript:alert(5)) [data](data:text/html,<script>alert(6)</script>)\n\n- item <script>alert(7)</script>\n  - nested <img src=x onerror=alert(8)>\n\n> quote <script>alert(9)</script>\n\n```rust\"><script>alert(10)</script>\ncode <script>alert(11)</script> & \"quotes\"\n```\n\n| <script>H</script> | `a|b` |\n| --- | --- |\n| <img src=x onerror=alert(12)> | cell <script>alert(13)</script> |\n",
    );
    assert!(!html.contains("<script"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("<svg"));
    assert!(!html.contains("<iframe"));
    assert_eq!(html.matches("<a ").count(), 1, "only the safe link renders");
    assert!(html.contains(
        r#"<a href="https://example.com/&lt;script&gt;alert(4)&lt;/script&gt;" rel="noopener noreferrer">click me &lt;script&gt;</a>"#
    ));
    assert!(html.contains("&lt;script&gt;alert(&quot;h&quot;)&lt;/script&gt;"));
    assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;"));
    assert!(html.contains("bold &lt;svg onload=alert(2)&gt;"));
    assert!(html.contains("em &lt;iframe&gt;"));
    assert!(html.contains("code &lt;script&gt;alert(3)&lt;/script&gt;"));
    assert!(html.contains("strike &lt;script&gt;"));
    assert!(html.contains("data:text/html,&lt;script&gt;alert(6)&lt;/script&gt;"));
    assert!(html.contains("nested &lt;img src=x onerror=alert(8)&gt;"));
    assert!(html.contains("quote &lt;script&gt;alert(9)&lt;/script&gt;"));
    assert!(html.contains("code &lt;script&gt;alert(11)&lt;/script&gt; &amp; &quot;quotes&quot;"));
    assert!(html.contains("&lt;script&gt;H&lt;/script&gt;"));
    assert!(html.contains("<code>a|b</code>"));
    assert!(html.contains("&lt;img src=x onerror=alert(12)&gt;"));
    assert!(html.contains("cell &lt;script&gt;alert(13)&lt;/script&gt;"));
    assert!(html.contains(r#"class="language-rustscriptalert10script""#));
}

#[test]
fn hand_built_malicious_model_is_sanitized_when_rendered() {
    let doc = MarkdownDocument {
        blocks: vec![
            Block::Heading {
                level: 99,
                content: vec![text("<script>x</script>")],
            },
            Block::Paragraph {
                content: vec![
                    Inline::Link {
                        label: vec![text("<b>bad</b>")],
                        href: "javascript:alert(1)".into(),
                    },
                    Inline::Code("<img src=x>".into()),
                    Inline::Emphasis(vec![text("<svg onload=1>")]),
                    Inline::Strong(vec![text("<em onclick=1>")]),
                    Inline::Strikethrough(vec![text("<iframe>")]),
                ],
            },
            Block::BlockQuote {
                blocks: vec![Block::Paragraph {
                    content: vec![Inline::Link {
                        label: vec![text("quote")],
                        href: "data:text/html,<script>".into(),
                    }],
                }],
            },
            Block::List(ListBlock {
                kind: ListKind::Unordered,
                start: None,
                items: vec![ListItem {
                    content: vec![Inline::Link {
                        label: vec![text("item")],
                        href: "//evil.example/x".into(),
                    }],
                    blocks: Vec::new(),
                }],
            }),
            Block::CodeBlock {
                language: Some("\"><script>alert(1)</script>".into()),
                code: "<script>alert(2)</script>".into(),
            },
            Block::Table(TableBlock {
                header: vec![vec![text("<script>h</script>")]],
                alignments: vec![TableAlignment::None],
                rows: vec![vec![vec![Inline::Link {
                    label: vec![text("cell")],
                    href: "vbscript:msgbox".into(),
                }]]],
            }),
            Block::HorizontalRule,
        ],
    };
    let html = doc.render_html();
    assert!(!html.contains("<script"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("<svg"));
    assert!(!html.contains("<iframe"));
    assert!(
        !html.contains("<a "),
        "unsafe hand-built links never emit anchors"
    );
    assert!(html.starts_with("<h6>&lt;script&gt;x&lt;/script&gt;</h6>"));
    assert!(html.contains(
        "<p>&lt;b&gt;bad&lt;/b&gt;<code>&lt;img src=x&gt;</code><em>&lt;svg onload=1&gt;</em><strong>&lt;em onclick=1&gt;</strong><del>&lt;iframe&gt;</del></p>"
    ));
    assert!(html.contains("<blockquote><p>quote</p></blockquote>"));
    assert!(html.contains("<li>item</li>"));
    assert!(html.contains(r#"class="language-scriptalert1script""#));
    assert!(html.contains("&lt;script&gt;alert(2)&lt;/script&gt;"));
    assert!(html.contains("<th>&lt;script&gt;h&lt;/script&gt;</th>"));
    assert!(html.contains("<td>cell</td>"));
    assert!(html.ends_with("<hr>"));
}

#[test]
fn render_inline_html_escapes_text_and_revalidates_links() {
    let html = render_inline_html(&[
        text("<b>x</b>"),
        Inline::Link {
            label: vec![text("ok")],
            href: "https://example.com/a?b=1&c=2".into(),
        },
        Inline::Link {
            label: vec![text("bad")],
            href: "javascript:alert(1)".into(),
        },
    ]);
    assert_eq!(
        html,
        "&lt;b&gt;x&lt;/b&gt;<a href=\"https://example.com/a?b=1&amp;c=2\" rel=\"noopener noreferrer\">ok</a>bad"
    );
}
