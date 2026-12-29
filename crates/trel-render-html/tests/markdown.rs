use trel_core::{Node, Role, SemanticTree};
use trel_render_html::highlight::{highlight_code, CodeTokenKind};
use trel_render_html::markdown::{
    render_inline_html, render_markdown_html, Block, ChatBlock, ChatStatus, FilePatchBlock, Inline,
    ListBlock, ListItem, ListKind, MarkdownDocument, MarkdownStream, ReasoningBlock,
    TableAlignment, TableBlock, ToolCallBlock,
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
        "<h1>Title</h1><p>Text <strong>bold</strong> <em>em</em> <code>code</code> <del>del</del> <a href=\"https://example.com\" rel=\"noopener noreferrer\">link</a>.</p><ul><li>one<ul><li>nested</li></ul></li><li>two</li></ul><ol start=\"3\"><li>three</li></ol><blockquote><p>quoted</p></blockquote><div class=\"trel-codeblock\" data-trel-codeblock><div class=\"trel-codeblock-head\"><span class=\"trel-codeblock-lang\">rust</span><button class=\"trel-codeblock-copy\" type=\"button\" data-trel-copy-code aria-label=\"Copy code\">Copy</button></div><pre class=\"trel-codeblock-pre\"><code class=\"language-rust\"><span class=\"trel-tok-keyword\">fn</span> <span class=\"trel-tok-function\">main</span><span class=\"trel-tok-punct\">(</span><span class=\"trel-tok-punct\">)</span> <span class=\"trel-tok-punct\">{</span><span class=\"trel-tok-punct\">}</span></code></pre></div><div class=\"trel-codeblock\" data-trel-codeblock><div class=\"trel-codeblock-head\"><button class=\"trel-codeblock-copy\" type=\"button\" data-trel-copy-code aria-label=\"Copy code\">Copy</button></div><pre class=\"trel-codeblock-pre\"><code>plain</code></pre></div><div class=\"trel-md-tablewrap\"><table class=\"trel-md-table\"><thead><tr><th data-align=\"left\">Name</th><th data-align=\"right\">Score</th></tr></thead><tbody><tr><td data-align=\"left\">Ada</td><td data-align=\"right\">10</td></tr></tbody></table></div><hr>"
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
    assert!(html.contains(
        r#"<code class="language-rust"><span class="trel-tok-keyword">let</span> x <span class="trel-tok-operator">=</span> <span class="trel-tok-number">1</span><span class="trel-tok-punct">;</span></code>"#
    ));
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

#[test]
fn fenced_code_highlights_common_languages_and_falls_back_to_plain() {
    let cases: &[(&str, &str, &[CodeTokenKind])] = &[
        (
            "rust",
            "fn main() { let n = 1; /* c */ }",
            &[
                CodeTokenKind::Keyword,
                CodeTokenKind::Function,
                CodeTokenKind::Number,
                CodeTokenKind::Comment,
            ],
        ),
        (
            "json",
            "{\"key\": \"value\", \"ok\": true, \"n\": 12}",
            &[
                CodeTokenKind::Property,
                CodeTokenKind::String,
                CodeTokenKind::Keyword,
                CodeTokenKind::Number,
                CodeTokenKind::Punctuation,
            ],
        ),
        (
            "typescript",
            "const f = (x: number) => x; // c",
            &[
                CodeTokenKind::Keyword,
                CodeTokenKind::Type,
                CodeTokenKind::Operator,
                CodeTokenKind::Comment,
            ],
        ),
        (
            "javascript",
            "function f() { return \"<script>\"; }",
            &[
                CodeTokenKind::Keyword,
                CodeTokenKind::Function,
                CodeTokenKind::String,
            ],
        ),
        (
            "python",
            "def run(x):\n    return \"s\" # comment",
            &[
                CodeTokenKind::Keyword,
                CodeTokenKind::Function,
                CodeTokenKind::String,
                CodeTokenKind::Comment,
            ],
        ),
        (
            "bash",
            "#!/bin/sh\nname=$USER\nif [ -f x ]; then echo --flag \"hi\"; fi",
            &[
                CodeTokenKind::Comment,
                CodeTokenKind::Variable,
                CodeTokenKind::String,
                CodeTokenKind::Keyword,
                CodeTokenKind::Meta,
            ],
        ),
        (
            "toml",
            "[pkg]\nname = \"trel\"\ncount = 1 # c\nok = true",
            &[
                CodeTokenKind::Meta,
                CodeTokenKind::Property,
                CodeTokenKind::String,
                CodeTokenKind::Number,
                CodeTokenKind::Comment,
                CodeTokenKind::Keyword,
            ],
        ),
        (
            "html",
            "<!-- c --><div class=\"x\">hi &amp; bye</div>",
            &[
                CodeTokenKind::Comment,
                CodeTokenKind::Tag,
                CodeTokenKind::Attribute,
                CodeTokenKind::String,
            ],
        ),
        (
            "css",
            ".btn { color: #fff; padding: 10px; } /* c */",
            &[
                CodeTokenKind::Type,
                CodeTokenKind::Property,
                CodeTokenKind::Number,
                CodeTokenKind::Comment,
            ],
        ),
        (
            "diff",
            "--- a/file\n+++ b/file\n@@ -1 +1 @@\n-old\n+new\n context",
            &[
                CodeTokenKind::Meta,
                CodeTokenKind::DiffHunk,
                CodeTokenKind::DiffDel,
                CodeTokenKind::DiffAdd,
            ],
        ),
    ];
    for (language, source, expected_kinds) in cases {
        let tokens = highlight_code(Some(language), source);
        let joined: String = tokens.iter().map(|token| token.text).collect();
        assert_eq!(joined, *source, "{language} tokens must round-trip source");
        for kind in *expected_kinds {
            assert!(
                tokens.iter().any(|token| token.kind == *kind),
                "{language} should produce {:?}, got {:?}",
                kind,
                tokens.iter().map(|token| token.kind).collect::<Vec<_>>()
            );
        }
        let html = render_markdown_html(&format!("```{language}\n{source}\n```"));
        for kind in *expected_kinds {
            let class = kind.css_class().expect("non-plain token has class");
            assert!(
                html.contains(&format!("class=\"{class}\"")),
                "{language} HTML should include {class}: {html}"
            );
        }
    }

    let plain = render_markdown_html("```unknown\n<b>plain</b> & text\n```");
    assert_eq!(
        plain,
        "<div class=\"trel-codeblock\" data-trel-codeblock><div class=\"trel-codeblock-head\"><span class=\"trel-codeblock-lang\">unknown</span><button class=\"trel-codeblock-copy\" type=\"button\" data-trel-copy-code aria-label=\"Copy code\">Copy</button></div><pre class=\"trel-codeblock-pre\"><code class=\"language-unknown\">&lt;b&gt;plain&lt;/b&gt; &amp; text</code></pre></div>"
    );
    assert!(!plain.contains("trel-tok-"));
}

#[test]
fn highlighted_code_escapes_xss_in_tokens_and_markup_languages() {
    let html = render_markdown_html(
        "```rust\nlet s = \"<script>alert(1)</script>\"; // <img src=x onerror=alert(2)>\n```\n\n```html\n<script>alert(3)</script><img src=x onerror=alert(4)>\n```\n\n```rust\"><svg onload=alert(5)>\n<b>text</b>\n```",
    );
    assert!(!html.contains("<script"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("<svg"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html.contains("&lt;img src=x onerror=alert(2)&gt;"));
    assert!(html.contains("alert(3)"));
    assert!(html.contains("&lt;/script&gt;"));
    assert!(html.contains("alert(4)"));
    assert!(html.contains("&lt;b&gt;text&lt;/b&gt;"));
    assert!(html.contains("trel-tok-keyword"));
    assert!(html.contains("trel-tok-tag"));
    assert!(html.contains("trel-tok-comment"));
}

fn stream_chunks_match_one_shot(source: &str, chunks: &[&str]) {
    let mut stream = MarkdownStream::new();
    let mut fed = String::new();
    let mut previous = MarkdownDocument::default();
    for chunk in chunks {
        let delta = stream.feed(chunk);
        fed.push_str(chunk);
        let expected = MarkdownDocument::parse(&fed);
        assert_eq!(
            stream.document(),
            &expected,
            "stream document diverged after chunk {chunk:?}"
        );
        assert_eq!(
            previous.patch(&delta),
            Some(expected.clone()),
            "delta must patch previous document after chunk {chunk:?}"
        );
        assert_eq!(delta.is_empty(), &previous == stream.document());
        previous = expected;
    }
    let expected = MarkdownDocument::parse(source);
    assert_eq!(&fed, source);
    assert_eq!(stream.document(), &expected);
    assert_eq!(stream.document().render_html(), expected.render_html());
    assert_eq!(stream.document().block_hashes(), expected.block_hashes());
}

#[test]
fn streaming_matches_one_shot_char_by_char_and_with_random_chunks() {
    let source = "# Title\r\n\r\nParagraph with **bold** and partial *em\r\nand [link](https://example.com).\r\n\r\n- one\r\n- two\r\n  - nested\r\n\r\n- three after blank\r\n\r\n> quote **x**\r\n> second\r\n\r\n| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n\r\n```rust\r\nfn main() {\r\n    println!(\"hi <script>\");\r\n}\r\n```\r\n\r\n```reasoning title=\"Think\" status=running\r\nstep 1\r\nstep 2\r\n```\r\n\r\n```file_patch path=\"a.rs\"\r\n--- a/a.rs\r\n+++ b/a.rs\r\n@@ -1 +1 @@\r\n-old\r\n+new\r\n```\r\n";

    let char_chunks: Vec<String> = source.chars().map(|ch| ch.to_string()).collect();
    let refs: Vec<&str> = char_chunks.iter().map(String::as_str).collect();
    stream_chunks_match_one_shot(source, &refs);

    // Fixed-seed random chunking (including 1..=5 char slices and empty deltas).
    let chars: Vec<char> = source.chars().collect();
    let mut state = 0x9e3779b97f4a7c15u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut chunks: Vec<String> = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let take = if next() % 11 == 0 {
            0
        } else {
            (next() % 5 + 1) as usize
        };
        if take == 0 {
            chunks.push(String::new());
            continue;
        }
        let end = (index + take).min(chars.len());
        chunks.push(chars[index..end].iter().collect());
        index = end;
    }
    let refs: Vec<&str> = chunks.iter().map(String::as_str).collect();
    stream_chunks_match_one_shot(source, &refs);

    // Partial/unclosed fence at EOF stays tolerant through the streaming API.
    stream_chunks_match_one_shot(
        "```rust\nlet x = 1;\nlet y = \"unterminated",
        &["```", "rust\n", "let x = 1;\n", "let y = \"unterminated"],
    );
}

#[test]
fn streaming_reports_tail_deltas_retains_finalized_blocks_and_clears() {
    let mut stream = MarkdownStream::new();
    let first = stream.feed("# A\n\nHello");
    assert_eq!(first.prefix, 0);
    assert_eq!(first.removed, 0);
    assert_eq!(first.inserted.len(), 2);
    assert_eq!(first.suffix, 0);

    let second = stream.feed(" world");
    assert_eq!(second.prefix, 1, "heading stays finalized");
    assert_eq!(second.removed, 1, "only the last paragraph is replaced");
    assert_eq!(second.inserted.len(), 1);
    assert_eq!(second.suffix, 0);
    assert_eq!(
        stream.document().blocks[1],
        Block::Paragraph {
            content: vec![text("Hello world")]
        }
    );

    let third = stream.feed("\n\nNext");
    assert_eq!(third.prefix, 2);
    assert_eq!(third.removed, 0);
    assert_eq!(third.inserted.len(), 1);
    assert_eq!(third.suffix, 0);

    let empty = stream.feed("");
    assert!(empty.is_empty());
    assert_eq!(empty.prefix, stream.document().blocks.len());

    let mut many = String::new();
    for index in 0..200 {
        many.push_str(&format!(
            "Paragraph number {index} with some trailing text.\n\n"
        ));
    }
    let mut large_stream = MarkdownStream::from_source(&many);
    assert!(
        large_stream.pending_source().len() < many.len() / 10,
        "finalized blocks should not remain in the pending tail: {} vs {}",
        large_stream.pending_source().len(),
        many.len()
    );
    assert_eq!(large_stream.document(), &MarkdownDocument::parse(&many));

    // Clear and reset start from scratch.
    large_stream.clear();
    assert!(large_stream.document().blocks.is_empty());
    assert!(large_stream.pending_source().is_empty());
    let delta = large_stream.feed("# Fresh");
    assert_eq!(delta.inserted.len(), 1);
    assert_eq!(large_stream.document(), &MarkdownDocument::parse("# Fresh"));

    large_stream.reset();
    large_stream.feed("# Other\n\n- item");
    assert_eq!(
        large_stream.into_document(),
        MarkdownDocument::parse("# Other\n\n- item")
    );
}

#[test]
fn document_diff_patch_and_stable_block_hashes() {
    let old = MarkdownDocument::parse("# A\n\nOne\n\nTwo\n\nThree");
    let new = MarkdownDocument::parse("# A\n\nOne\n\nChanged\n\nAdded\n\nThree");
    let delta = old.diff(&new);
    assert_eq!(delta.prefix, 2);
    assert_eq!(delta.removed, 1);
    assert_eq!(delta.suffix, 1);
    assert_eq!(delta.inserted.len(), 2);
    assert_eq!(old.patch(&delta), Some(new.clone()));
    assert!(!delta.is_empty());
    assert!(old.diff(&old).is_empty());
    assert_eq!(old.patch(&old.diff(&old)), Some(old.clone()));

    // Mismatched deltas are rejected instead of panicking.
    let bad = trel_render_html::markdown::MarkdownDelta {
        prefix: 5,
        removed: 0,
        inserted: Vec::new(),
        suffix: 0,
    };
    assert_eq!(old.patch(&bad), None);

    let hashes = new.block_hashes();
    assert_eq!(hashes.len(), new.blocks.len());
    assert_eq!(
        hashes,
        MarkdownDocument::parse("# A\n\nOne\n\nChanged\n\nAdded\n\nThree").block_hashes()
    );
    let repeated = MarkdownDocument::parse("Same\n\nOther\n\nSame");
    let repeated_hashes = repeated.block_hashes();
    assert_eq!(
        repeated_hashes[0], repeated_hashes[2],
        "identical blocks have matching hashes"
    );
    assert_ne!(repeated_hashes[1], repeated_hashes[2]);
    assert_eq!(
        Block::Paragraph {
            content: vec![text("x")]
        }
        .stable_hash(),
        Block::Paragraph {
            content: vec![text("x")]
        }
        .stable_hash()
    );
    assert_ne!(
        Block::Paragraph {
            content: vec![text("x")]
        }
        .stable_hash(),
        Block::Heading {
            level: 1,
            content: vec![text("x")]
        }
        .stable_hash()
    );
}

#[test]
fn parses_and_renders_chat_fence_extensions() {
    let source = "```reasoning title=\"Thinking through <script>alert(1)</script>\" status=running open\nUse **markdown** literally <img src=x onerror=alert(2)>\n```\n\n```tool_call name=\"read_file\" id=\"call-1\" status=\"done\"\n{\"path\": \"a<b>.rs\", \"note\": \"</code><script>alert(3)</script>\"}\n```\n\n```file_patch status=error\n--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,2 @@\n-old <script>alert(4)</script>\n+new <img src=x onerror=alert(5)>\n context\n```\n\n```thinking\nplain thought\n```";
    let doc = MarkdownDocument::parse(source);
    assert_eq!(
        doc.blocks,
        vec![
            Block::Chat(ChatBlock::Reasoning(ReasoningBlock {
                title: Some("Thinking through <script>alert(1)</script>".into()),
                status: Some(ChatStatus::Running),
                open: true,
                content: "Use **markdown** literally <img src=x onerror=alert(2)>".into(),
            })),
            Block::Chat(ChatBlock::ToolCall(ToolCallBlock {
                id: Some("call-1".into()),
                name: Some("read_file".into()),
                status: Some(ChatStatus::Done),
                open: false,
                content: "{\"path\": \"a<b>.rs\", \"note\": \"</code><script>alert(3)</script>\"}"
                    .into(),
            })),
            Block::Chat(ChatBlock::FilePatch(FilePatchBlock {
                path: None,
                status: Some(ChatStatus::Error),
                open: false,
                patch: "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -1,2 +1,2 @@\n-old <script>alert(4)</script>\n+new <img src=x onerror=alert(5)>\n context"
                    .into(),
            })),
            Block::Chat(ChatBlock::Reasoning(ReasoningBlock {
                title: None,
                status: None,
                open: false,
                content: "plain thought".into(),
            })),
        ]
    );

    let html = doc.render_html();
    assert!(!html.contains("<script"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("<svg"));
    assert!(html.contains(
        r#"<details class="trel-chat-block trel-chat--reasoning" data-trel-chat="reasoning" data-status="running" open><summary class="trel-chat-summary"><span class="trel-chat-kind">Reasoning</span><span class="trel-chat-title">Thinking through &lt;script&gt;alert(1)&lt;/script&gt;</span><span class="trel-chat-status" data-status="running">Running</span></summary>"#
    ));
    assert!(html.contains(
        r#"<details class="trel-chat-block trel-chat--tool-call" data-trel-chat="tool_call" data-status="done"><summary class="trel-chat-summary"><span class="trel-chat-kind">Tool call</span><span class="trel-chat-title">read_file</span><span class="trel-chat-id">call-1</span><span class="trel-chat-status" data-status="done">Done</span></summary>"#
    ));
    assert!(html.contains(
        r#"<details class="trel-chat-block trel-chat--file-patch" data-trel-chat="file_patch" data-status="error"><summary class="trel-chat-summary"><span class="trel-chat-kind">File patch</span><span class="trel-chat-title">src/lib.rs</span><span class="trel-chat-status" data-status="error">Error</span></summary>"#
    ));
    assert!(html.contains(
        r#"<span class="trel-code-line is-del">-old &lt;script&gt;alert(4)&lt;/script&gt;</span>"#
    ));
    assert!(html.contains(
        r#"<span class="trel-code-line is-add">+new &lt;img src=x onerror=alert(5)&gt;</span>"#
    ));
    assert!(html.contains(r#"<span class="trel-code-line is-hunk">@@ -1,2 +1,2 @@</span>"#));
    assert!(html.contains(r#"<span class="trel-code-line is-meta">+++ b/src/lib.rs</span>"#));
    assert!(html.contains("Use **markdown** literally &lt;img src=x onerror=alert(2)&gt;"));
    assert!(html.contains(
        "{&quot;path&quot;: &quot;a&lt;b&gt;.rs&quot;, &quot;note&quot;: &quot;&lt;/code&gt;&lt;script&gt;alert(3)&lt;/script&gt;&quot;}"
    ));
    assert!(html.contains(r#"<span class="trel-chat-kind">Reasoning</span>"#));
    assert!(html.contains("plain thought"));
}

#[test]
fn chat_block_attributes_and_hand_built_labels_are_escaped() {
    let parsed = MarkdownDocument::parse(
        "```patch path='\"><img src=x onerror=alert(1)>' status=evil open=false\n+x\n```",
    );
    let html = parsed.render_html();
    assert!(!html.contains("<script"));
    assert!(!html.contains("<img"));
    assert!(html.contains("&quot;&gt;&lt;img src=x onerror=alert(1)&gt;"));
    assert!(!html.contains("data-status="), "unknown status is dropped");
    assert!(!html.contains(" open>"), "open=false keeps details closed");

    let malicious = Block::Chat(ChatBlock::Reasoning(ReasoningBlock {
        title: Some("\"><svg onload=alert(1)></svg>".into()),
        status: Some(ChatStatus::Error),
        open: false,
        content: "<iframe src=javascript:alert(2)></iframe>".into(),
    }));
    let tool = Block::Chat(ChatBlock::ToolCall(ToolCallBlock {
        id: Some("<img src=x onerror=alert(3)>".into()),
        name: Some("</summary><script>alert(4)</script>".into()),
        status: Some(ChatStatus::Running),
        open: true,
        content: "<script>alert(5)</script>".into(),
    }));
    let patch = Block::Chat(ChatBlock::FilePatch(FilePatchBlock {
        path: Some("\" onmouseover=\"alert(6)".into()),
        status: None,
        open: false,
        patch: "+<script>alert(7)</script>\n-<img src=x onerror=alert(8)>".into(),
    }));
    let doc = MarkdownDocument {
        blocks: vec![malicious, tool, patch],
    };
    let html = doc.render_html();
    assert!(!html.contains("<script"));
    assert!(!html.contains("<img"));
    assert!(!html.contains("<svg"));
    assert!(!html.contains("<iframe"));
    assert!(html.contains("&lt;svg onload=alert(1)&gt;&lt;/svg&gt;"));
    assert!(html.contains("&lt;iframe src=javascript:alert(2)&gt;&lt;/iframe&gt;"));
    assert!(html.contains("&lt;img src=x onerror=alert(3)&gt;"));
    assert!(html.contains("&lt;/summary&gt;&lt;script&gt;alert(4)&lt;/script&gt;"));
    assert!(html.contains("&quot; onmouseover=&quot;alert(6)"));
    assert!(html.contains("+&lt;script&gt;alert(7)&lt;/script&gt;"));
    assert!(html.contains(r#"data-status="error""#));
    assert!(html.contains(r#"data-status="running""#));
}
