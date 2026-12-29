//! Real-platform font resource and text shaping/bidi tests.
//!
//! These tests use the OS text backend behind GPUI 0.3 (`DirectWrite` on
//! Windows; `CoreText` on macOS; `cosmic-text`/`harfrust` on Linux) rather than
//! the no-op mock text system used by the default `TestAppContext`. On
//! non-Windows hosts (or when the platform backend cannot be initialized) they
//! skip gracefully so the suite still compiles and passes everywhere.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use gpui::{
    px, Font, FontStyle, FontWeight, PlatformTextSystem, SharedString, TextRun, TextSystem,
    WindowTextSystem,
};
use trel_render_gpui::{register_font_file_in, FontStack};

fn real_platform_text_system() -> Option<Arc<TextSystem>> {
    if !cfg!(target_os = "windows") {
        return None;
    }
    static PLATFORM_TEXT_SYSTEM: OnceLock<Option<Arc<dyn PlatformTextSystem>>> = OnceLock::new();
    let platform_text_system =
        PLATFORM_TEXT_SYSTEM.get_or_init(|| {
            match std::panic::catch_unwind(|| gpui_platform::current_platform(false)) {
                Ok(platform) => Some(platform.text_system()),
                Err(_) => None,
            }
        });
    platform_text_system
        .clone()
        .map(|platform_text_system| Arc::new(TextSystem::new(platform_text_system)))
}

fn test_run(font: Font, text: &str) -> TextRun {
    TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

fn system_font_candidate() -> Option<PathBuf> {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
            r"C:\Windows\Fonts\msyh.ttc",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/Helvetica.ttc",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        ]
    };
    candidates
        .iter()
        .map(Path::new)
        .find(|path| path.is_file())
        .map(Path::to_path_buf)
}

#[test]
fn registers_system_font_file_with_real_text_system() {
    let Some(text_system) = real_platform_text_system() else {
        eprintln!("skipping real font registration test: platform backend unavailable");
        return;
    };
    let Some(font_path) = system_font_candidate() else {
        eprintln!("skipping real font registration test: no system font file found");
        return;
    };
    let report = register_font_file_in(&text_system, &font_path)
        .unwrap_or_else(|error| panic!("register {} failed: {error}", font_path.display()));
    assert_eq!(report.registered, vec![font_path.display().to_string()]);
    assert!(report.total_bytes > 0);
    assert!(report.warnings.is_empty());
    let expected_len = std::fs::metadata(&font_path).expect("stat font").len() as usize;
    assert_eq!(report.total_bytes, expected_len);
    assert!(!text_system.all_font_names().is_empty());
}

#[test]
fn real_platform_shapes_bidi_mixed_scripts() {
    let Some(text_system) = real_platform_text_system() else {
        eprintln!("skipping real bidi shaping test: platform backend unavailable");
        return;
    };
    let window_text = WindowTextSystem::new(text_system);
    // Use the renderer's own font stack so CJK fallbacks are exercised too.
    let font = FontStack::parse("'Geist'").font(400);
    let mixed = "Hello مرحبا שלום 世界";
    let line = window_text.layout_line(mixed, px(14.0), &[test_run(font, mixed)], None);
    let glyphs: Vec<_> = line.runs.iter().flat_map(|run| run.glyphs.iter()).collect();
    assert!(glyphs.len() >= 10, "too few shaped glyphs: {glyphs:?}");
    assert!(
        glyphs.iter().all(|glyph| glyph.id.0 != 0),
        "fallback produced notdef glyphs: {glyphs:?}"
    );
    assert!(
        glyphs.windows(2).any(|pair| pair[0].index > pair[1].index),
        "expected RTL runs reordered in visual paint order: {glyphs:?}"
    );
    for pair in glyphs.windows(2) {
        assert!(
            pair[1].position.x + px(0.5) >= pair[0].position.x,
            "glyph paint order is not left-to-right visual order: {glyphs:?}"
        );
    }
    assert!(line.width > px(0.0));
}

#[test]
fn real_platform_wraps_cjk_text_by_uax14_break_opportunities() {
    let Some(text_system) = real_platform_text_system() else {
        eprintln!("skipping real CJK wrapping test: platform backend unavailable");
        return;
    };
    let window_text = WindowTextSystem::new(text_system);
    let font = FontStack::parse("'Geist'").font(400);
    let text = "这是很长的中文文本应该换行显示";
    let lines = window_text
        .shape_text(
            SharedString::from(text),
            px(14.0),
            &[test_run(font, text)],
            Some(px(70.0)),
            None,
        )
        .expect("shape CJK text");
    assert_eq!(lines.len(), 1);
    let boundaries = lines[0].wrap_boundaries();
    assert!(
        boundaries.len() >= 2,
        "expected CJK text to wrap across multiple lines, got {boundaries:?}"
    );
    let glyphs: Vec<_> = lines[0]
        .runs()
        .iter()
        .flat_map(|run| run.glyphs.iter())
        .collect();
    assert!(!glyphs.is_empty());
    assert!(
        glyphs.iter().all(|glyph| glyph.id.0 != 0),
        "CJK fallback produced notdef glyphs: {glyphs:?}"
    );
    assert!(lines[0].width() <= px(70.0));
}

#[test]
fn real_platform_shapes_emoji_and_zwj_sequence() {
    let Some(text_system) = real_platform_text_system() else {
        eprintln!("skipping real emoji shaping test: platform backend unavailable");
        return;
    };
    let window_text = WindowTextSystem::new(text_system);
    let font = FontStack::parse("'Geist'").font(400);
    let text = "😀 👨‍👩‍👧‍👦";
    let line = window_text.layout_line(text, px(16.0), &[test_run(font, text)], None);
    let glyphs: Vec<_> = line.runs.iter().flat_map(|run| run.glyphs.iter()).collect();
    assert!(!glyphs.is_empty());
    assert!(line.width > px(0.0));
    assert!(
        glyphs.iter().all(|glyph| glyph.id.0 != 0),
        "emoji fallback produced notdef glyphs: {glyphs:?}"
    );
}

#[test]
fn real_platform_resolves_weight_and_style_to_distinct_faces() {
    let Some(text_system) = real_platform_text_system() else {
        eprintln!("skipping real font weight resolution test: platform backend unavailable");
        return;
    };
    let normal = Font {
        family: SharedString::from(".SystemUIFont"),
        weight: FontWeight(400.0),
        style: FontStyle::Normal,
        fallbacks: None,
        features: Default::default(),
    };
    let bold = Font {
        weight: FontWeight(700.0),
        ..normal.clone()
    };
    let italic = Font {
        style: FontStyle::Italic,
        ..normal.clone()
    };
    assert_ne!(normal.weight, bold.weight);
    assert_eq!(bold.weight, FontWeight(700.0));
    assert_eq!(italic.style, FontStyle::Italic);

    let normal_id = text_system.resolve_font(&normal);
    let bold_id = text_system.resolve_font(&bold);
    let italic_id = text_system.resolve_font(&italic);
    assert_ne!(
        normal_id, bold_id,
        "weight 700 should resolve to a distinct bold face"
    );
    assert_ne!(
        normal_id, italic_id,
        "italic style should resolve to a distinct italic face"
    );
    assert!(text_system.layout_width(normal_id, px(14.0), 'm') > px(0.0));
}
