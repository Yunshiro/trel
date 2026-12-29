//! Builds the Trel component gallery semantic tree and renders it to HTML.
//!
//! ```bash
//! cargo run -p trel-render-html --example gallery -- examples/tasks/previews/components.html
//! cargo run -p trel-render-html --example gallery -- --drawer examples/tasks/previews/tasks-drawer.html
//! ```

use std::fs;
use trel_render_html::gallery::{confirm_tree, drawer_tree, gallery_tree, sheet_tree};
use trel_render_html::{render_document, RenderOptions};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let drawer_mode = args.iter().any(|arg| arg == "--drawer");
    let sheet_mode = args.iter().any(|arg| arg == "--sheet");
    let confirm_mode = args.iter().any(|arg| arg == "--confirm");
    let out = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .cloned()
        .unwrap_or_else(|| {
            if drawer_mode {
                "examples/tasks/previews/tasks-drawer.html".to_string()
            } else if sheet_mode {
                "examples/tasks/previews/tasks-sheet.html".to_string()
            } else if confirm_mode {
                "examples/tasks/previews/tasks-confirm.html".to_string()
            } else {
                "examples/tasks/previews/components.html".to_string()
            }
        });
    let html = if confirm_mode {
        let options = RenderOptions {
            status: "Confirm dialog preview".into(),
            subtitle: "A compact alertdialog asking to confirm a destructive action before invoking the task delete intent.".into(),
            footer_left: "Trel · confirm dialog preview".into(),
            footer_right: "Geist Light · semantic tree → HTML".into(),
            interactive: false,
            preview_token: None,
            theme: None,
            theme_tokens: None,
            extra_css: String::new(),
            external_fonts: false,
            direction: None,
            lang: None,
            strict_props: true,
            submit_on_enter: false,
        };
        render_document(&confirm_tree(), &options)
    } else if sheet_mode {
        let options = RenderOptions {
            status: "Bottom sheet preview".into(),
            subtitle: "A bottom-anchored sheet with scrim and stacked filter controls, rendered from the same semantic tree as the Tasks table.".into(),
            footer_left: "Trel · bottom sheet preview".into(),
            footer_right: "Geist Light · semantic tree → HTML".into(),
            interactive: false,
            preview_token: None,
            theme: None,
            theme_tokens: None,
            extra_css: String::new(),
            external_fonts: false,
            direction: None,
            lang: None,
            strict_props: true,
            submit_on_enter: false,
        };
        render_document(&sheet_tree(), &options)
    } else if drawer_mode {
        let options = RenderOptions {
            status: "Drawer preview".into(),
            subtitle: "A right-side drawer sheet in the Geist Light language — hairline header, scrim, stacked filter controls and a clear primary action.".into(),
            footer_left: "Trel · drawer preview".into(),
            footer_right: "Geist Light · semantic tree → HTML".into(),
            interactive: false,
            preview_token: None,
            theme: None,
            theme_tokens: None,
            extra_css: String::new(),
            external_fonts: false,
            direction: None,
            lang: None,
            strict_props: true,
            submit_on_enter: false,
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
            theme: None,
            theme_tokens: None,
            extra_css: String::new(),
            external_fonts: false,
            direction: None,
            lang: None,
            strict_props: true,
            submit_on_enter: false,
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
