use trel_core::validate_tree_props;
use trel_render_html::showcase::pages;
use trel_render_html::{render_document_checked, RenderOptions};

#[test]
fn showcase_pages_validate_and_render_expected_sections() {
    let pages = pages();
    assert_eq!(pages.len(), 4);
    let expected = [
        ("dashboard", "Revenue overview"),
        ("settings", "Profile"),
        ("tasks", "Design review notes"),
        ("assistant", "Refactor billing page"),
    ];
    for ((stem, _title, tree), (expected_stem, marker)) in pages.iter().zip(expected) {
        assert_eq!(*stem, expected_stem);
        let issues = validate_tree_props(tree);
        assert!(
            issues.is_empty(),
            "showcase `{stem}` must pass schema validation: {issues:#?}"
        );
        let html = render_document_checked(tree, &RenderOptions::default())
            .expect("showcase tree must render with valid props");
        assert!(html.contains(marker), "`{stem}` missing marker `{marker}`");
        assert!(
            html.contains("data-node=\"showcase/"),
            "`{stem}` missing node hooks"
        );
        assert!(
            html.contains("--bg-canvas: #FFFFFF;"),
            "`{stem}` missing Trel Zinc tokens"
        );
        assert!(
            html.contains("Trel Zinc"),
            "`{stem}` missing Trel Zinc footer"
        );
    }
}
