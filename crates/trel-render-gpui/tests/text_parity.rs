//! W2 text/font/input parity tests.
//!
//! Deterministic, runtime-independent checks for theme font stacks, CJK
//! fallbacks, line-height/wrapping metrics, grapheme-safe truncation and
//! password/masked/IME editor behavior on GPUI's mock platform.

mod support;

use std::sync::Arc;

use gpui::{
    px, EntityInputHandler, FontStyle, FontWeight, NoopTextSystem, SharedString, TextRun,
    TextSystem, WindowTextSystem,
};
use support::Driver;
use trel_core::{Node, Role, SemanticTree, TextInputBuilder};
use trel_render_gpui::text::{clamp_lines, NOTO_SANS_SC, SYSTEM_UI_FONT};
use trel_render_gpui::{
    ellipsize, font_resource_policy, FontKind, FontStack, RenderOptions, ResolvedTheme,
    TextChangeEvent, TypeScale,
};

#[test]
fn theme_font_stacks_cover_latin_cjk_and_mono_fallbacks() {
    for theme in [ResolvedTheme::light(), ResolvedTheme::dark()] {
        let body = &theme.fonts.body;
        assert_eq!(body.primary, "Geist");
        assert!(body.contains(NOTO_SANS_SC), "{:?}", body.fallbacks);
        assert!(body.contains(SYSTEM_UI_FONT), "{:?}", body.fallbacks);
        assert!(body.contains("Helvetica Neue"), "{:?}", body.fallbacks);
        assert!(body.contains("PingFang SC"), "{:?}", body.fallbacks);
        assert!(!body.contains("-apple-system"));
        assert!(!body.contains("sans-serif"));
        assert!(!body.contains("system-ui"));
        // No duplicate family names (case-insensitive) anywhere in the stack.
        let mut seen = vec![body.primary.clone()];
        for family in &body.fallbacks {
            assert!(
                !seen
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(family)),
                "duplicate fallback {family} in {:?}",
                body.fallbacks
            );
            seen.push(family.clone());
        }

        let mono = &theme.fonts.mono;
        assert_eq!(mono.primary, "Geist Mono");
        for family in ["SF Mono", "Menlo", "Consolas", NOTO_SANS_SC] {
            assert!(
                mono.contains(family),
                "mono missing {family}: {:?}",
                mono.fallbacks
            );
        }
        assert!(!mono.contains("ui-monospace"));
        assert!(!mono.contains("monospace"));
        assert_eq!(theme.fonts.stack(FontKind::Display).primary, "Geist");

        if cfg!(target_os = "macos") {
            assert!(body.contains("PingFang SC"));
        }
        if cfg!(target_os = "windows") {
            assert!(body.contains(trel_render_gpui::text::MICROSOFT_YAHEI));
        }
    }
}

#[test]
fn macos_font_kit_feature_is_enabled_in_crate_manifest() {
    let manifest = include_str!("../Cargo.toml");
    let gpui_platform_line = manifest
        .lines()
        .find(|line| line.trim_start().starts_with("gpui_platform"))
        .expect("gpui_platform dependency line");
    assert!(
        gpui_platform_line.contains("font-kit"),
        "macOS text rendering requires gpui_platform's font-kit feature; dependency line is: {gpui_platform_line}"
    );
    assert!(
        font_resource_policy().contains("CJK fallbacks")
            && font_resource_policy().contains("no bundled or network font assets"),
        "font policy should document platform/CJK fallbacks: {}",
        font_resource_policy()
    );
}

#[test]
fn font_stacks_resolve_aliases_styles_and_missing_families_without_panicking() {
    let stack = FontStack::parse(
        "'Geist', 'Noto Sans SC', -apple-system, 'Helvetica Neue', system-ui, sans-serif",
    );
    assert_eq!(stack.primary, "Geist");
    assert!(stack.contains(NOTO_SANS_SC));
    assert!(stack.contains(SYSTEM_UI_FONT));
    let font = stack.font_with_style(650, FontStyle::Italic);
    assert_eq!(font.family.as_ref(), "Geist");
    assert_eq!(font.weight, FontWeight(650.0));
    assert_eq!(font.style, FontStyle::Italic);
    assert_eq!(stack.font(400).style, FontStyle::Normal);
    assert!(font
        .fallbacks
        .as_ref()
        .expect("fallback list")
        .fallback_list()
        .iter()
        .any(|family| family == NOTO_SANS_SC));

    // Missing families still produce a valid descriptor with CJK fallbacks,
    // and shaping through GPUI's text system must not panic.
    let missing = FontStack::parse("'Definitely Missing Sans', 'Also Missing', sans-serif");
    assert_eq!(missing.primary, "Definitely Missing Sans");
    assert!(missing.contains("Also Missing"));
    assert!(missing.contains(NOTO_SANS_SC));
    let text_system =
        WindowTextSystem::new(Arc::new(TextSystem::new(Arc::new(NoopTextSystem::new()))));
    let font = missing.font(400);
    let text = "Hello 世界\n第二行 👨‍👩‍👧‍👦";
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let lines = text_system
        .shape_text(
            SharedString::from(text),
            px(14.0),
            &[run],
            Some(px(80.0)),
            Some(2),
        )
        .expect("shape mixed CJK/Latin/emoji text");
    assert!(!lines.is_empty());
    let total_height: f32 = lines
        .iter()
        .map(|line| line.size(px(21.0)).height.as_f32())
        .sum();
    assert!(total_height > 0.0);
    assert!(lines.iter().any(|line| line.width() > px(0.0)));
}

#[test]
fn type_scale_line_heights_are_positive_and_multiline_ready() {
    for scale in [
        TypeScale::Display,
        TypeScale::Heading,
        TypeScale::Subheading,
        TypeScale::Title,
        TypeScale::Body,
        TypeScale::Label,
        TypeScale::Small,
        TypeScale::Caption,
        TypeScale::Mono,
    ] {
        let spec = scale.spec();
        assert!(spec.size > 0.0, "{scale:?}");
        assert!(spec.line_height >= spec.size, "{scale:?}");
        assert!(spec.line_height.is_finite());
        assert!((400..=700).contains(&spec.weight), "{scale:?}");
    }
    assert_eq!(TypeScale::Body.spec().line_height, 21.0);
    assert_eq!(TypeScale::Mono.spec().line_height, 19.0);
}

#[test]
fn ellipsize_and_clamp_lines_are_grapheme_safe() {
    assert_eq!(ellipsize("hello", 10), "hello");
    assert_eq!(ellipsize("hello world", 8), "hello w…");
    assert_eq!(ellipsize("abcdef", 1), "…");
    assert_eq!(ellipsize("abcdef", 0), "");
    assert_eq!(ellipsize("e\u{301}xy", 2), "e\u{301}…");
    let family = "👨‍👩‍👧‍👦";
    assert_eq!(ellipsize(family, 1), family);
    assert_eq!(ellipsize(&format!("{family}abc"), 2), format!("{family}…"));
    let flag = "🇨🇳";
    assert_eq!(ellipsize(&format!("{flag}{flag}z"), 2), format!("{flag}…"));

    assert_eq!(clamp_lines("one\ntwo\nthree", 2), "one\ntwo…");
    assert_eq!(clamp_lines("one\ntwo", 2), "one\ntwo");
    assert_eq!(clamp_lines("one", 0), "");
    let cjk = format!("中文{family}\n第二行\n第三行");
    let clamped = clamp_lines(&cjk, 2);
    assert_eq!(clamped, format!("中文{family}\n第二行…"));
}

#[test]
fn password_input_masks_length_selection_and_ime_composition() {
    let changes: Arc<std::sync::Mutex<Vec<TextChangeEvent>>> = Arc::new(Default::default());
    let sink = Arc::clone(&changes);
    let options = RenderOptions::default().on_text_change(move |event| {
        sink.lock().expect("changes lock").push(event);
    });
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Password")
            .child(
                TextInputBuilder::new("pw", "Password")
                    .password()
                    .max_length(5)
                    .into(),
            )
            .child(
                Node::new("masked", Role::MaskedInput, "Code")
                    .value("")
                    .description("XX-XX"),
            ),
    );
    let mut driver = Driver::open(tree, &options);
    driver.draw_until_settled();
    driver.click_node("pw");
    assert_eq!(driver.focused().as_deref(), Some("pw"));
    driver.keystrokes("secret");
    assert_eq!(
        driver.text_value("pw").as_deref(),
        Some("secre"),
        "maxlength=5 applies to password drafts"
    );

    // Copy exposes raw text, not the visual mask.
    let primary = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    driver.keystrokes(&format!("{primary}-a {primary}-c"));
    assert_eq!(
        driver.cx.read_from_clipboard().and_then(|item| item.text()),
        Some("secre".to_string())
    );

    // IME composition replaces the selection, enforces maxlength=5 and keeps
    // UTF-16 marked/selection ranges aligned with the masked display unit.
    let view = driver.view.clone();
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(Some(0..5), "中文", Some(0..2), window, cx);
        });
    });
    driver.draw();
    assert_eq!(driver.text_value("pw").as_deref(), Some("中文"));
    let marked = driver
        .cx
        .update(|window, cx| view.update(cx, |view, cx| view.marked_text_range(window, cx)));
    assert_eq!(marked, Some(0..2));
    assert_eq!(
        changes
            .lock()
            .expect("changes lock")
            .last()
            .map(|event| event.composing),
        Some(true)
    );

    // Composition update beyond maxlength is truncated and stays marked.
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(None, "你好吗呀吗啊", Some(0..3), window, cx);
        });
    });
    driver.draw();
    assert_eq!(driver.text_value("pw").as_deref(), Some("你好吗呀吗"));
    assert_eq!(
        driver.cx.update(|window, cx| {
            view.update(cx, |view, cx| view.marked_text_range(window, cx))
        }),
        Some(0..5)
    );

    // Unmark commits and clears composition.
    driver.cx.update(|window, cx| {
        view.update(cx, |view, cx| view.unmark_text(window, cx));
    });
    driver.draw();
    assert_eq!(
        driver.cx.update(|window, cx| {
            view.update(cx, |view, cx| view.marked_text_range(window, cx))
        }),
        None
    );
    assert_eq!(
        changes
            .lock()
            .expect("changes lock")
            .last()
            .map(|event| event.composing),
        Some(false)
    );

    // Masked input capacity still caps typed input to its mask slots.
    driver.click_node("masked");
    driver.keystrokes("abcdefgh");
    assert_eq!(driver.text_value("masked").as_deref(), Some("abcd"));
}
