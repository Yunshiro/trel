//! Golden tests for the deterministic software snapshot pipeline.
//!
//! These render a representative subset of roles with a CPU-only paint-list
//! rasterizer and compare byte-exact PNGs + a SHA-256 manifest. They are a
//! software fallback snapshot, not a GPUI/GPU frame capture; see
//! `trel_render_gpui::snapshot` and `tests/snapshots/README.md`.
//!
//! Regenerate goldens with:
//! `UPDATE_SNAPSHOTS=1 cargo test -p trel-render-gpui --test snapshots --locked`
//! or `cargo run -p trel-render-gpui --example snapshots -- --update`.

use std::path::PathBuf;

use trel_core::{Node, Role, SemanticTree};
use trel_render_gpui::snapshot::{
    self, encode_png, fixtures, golden_dir, render_paint_list, render_snapshot, sha256_hex,
    update_goldens, verify_goldens, PaintOp, SnapshotColor,
};
use trel_render_gpui::{ColorScheme, RenderOptions};

fn update_requested() -> bool {
    std::env::var("UPDATE_SNAPSHOTS").is_ok_and(|value| value == "1")
}

#[test]
fn golden_snapshots_match_committed_pngs_and_manifest() {
    let dir = golden_dir();
    if update_requested() {
        update_goldens(&dir).expect("update golden snapshots");
    }
    let rendered = verify_goldens(&dir).unwrap_or_else(|errors| {
        panic!(
            "golden snapshot mismatch (regenerate with UPDATE_SNAPSHOTS=1 cargo test -p trel-render-gpui --test snapshots --locked):\n{}",
            errors.join("\n")
        )
    });
    assert_eq!(
        rendered.len(),
        5,
        "expected five representative software snapshot fixtures"
    );
    assert!(
        dir.join(snapshot::MANIFEST_FILE).is_file(),
        "manifest.txt must exist in {}",
        dir.display()
    );
    for record in &rendered {
        let file = std::fs::read(dir.join(record.file_name())).expect("golden png readable");
        assert_eq!(file, record.png, "{} bytes must match", record.file_name());
        assert_eq!(
            record.sha256,
            sha256_hex(&file),
            "{} manifest hash must match PNG bytes",
            record.file_name()
        );
        assert_eq!(
            &file[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
            "{} must be a PNG",
            record.file_name()
        );
        assert!(
            record.png.len() < 64 * 1024,
            "{} should stay small",
            record.file_name()
        );
    }
}

#[test]
fn fixtures_fit_inside_their_viewports() {
    for fixture in fixtures() {
        let list = render_paint_list(&fixture.tree, &fixture.options);
        assert_eq!(list.width, fixture.options.width as u32);
        assert_eq!(list.height, fixture.options.height as u32);
        for op in list.ops() {
            let shape_bounds = |rect: &trel_render_gpui::snapshot::Rect| {
                assert!(
                    rect.x >= 0 && rect.y >= 0,
                    "{}: negative rect origin at {rect:?}",
                    fixture.name
                );
                assert!(
                    rect.right() <= list.width as i32 && rect.bottom() <= list.height as i32,
                    "{}: op {op:?} overflows {}x{} viewport",
                    fixture.name,
                    list.width,
                    list.height
                );
            };
            match op {
                PaintOp::FillRoundedRect { rect, .. } | PaintOp::StrokeRoundedRect { rect, .. } => {
                    shape_bounds(rect)
                }
                PaintOp::FillCircle {
                    center_x,
                    center_y,
                    radius,
                    ..
                }
                | PaintOp::StrokeCircle {
                    center_x,
                    center_y,
                    radius,
                    ..
                } => {
                    let rect = trel_render_gpui::snapshot::Rect::new(
                        center_x - radius,
                        center_y - radius,
                        radius * 2,
                        radius * 2,
                    );
                    shape_bounds(&rect);
                }
                PaintOp::Text { x, y, .. } => {
                    assert!(*x >= 0 && *y >= 0, "{}: text origin negative", fixture.name);
                    assert!(
                        *y + 16 <= list.height as i32,
                        "{}: text baseline overflows viewport: {op:?}",
                        fixture.name
                    );
                }
            }
        }
    }
}

#[test]
fn rendering_is_deterministic_and_theme_sensitive() {
    let fixtures = fixtures();
    let light = fixtures
        .iter()
        .find(|fixture| fixture.name == "dashboard_light")
        .expect("light fixture");
    let dark = fixtures
        .iter()
        .find(|fixture| fixture.name == "dashboard_dark")
        .expect("dark fixture");
    let custom = fixtures
        .iter()
        .find(|fixture| fixture.name == "dashboard_custom_theme")
        .expect("custom theme fixture");

    let first = render_snapshot(&light.tree, &light.options);
    let second = render_snapshot(&light.tree, &light.options);
    assert_eq!(first.pixels(), second.pixels());
    assert_eq!(first.encode_png(), second.encode_png());
    assert_eq!(first.png_sha256(), second.png_sha256());
    assert_eq!((first.width(), first.height()), (320, 340));

    let list = render_paint_list(&light.tree, &light.options);
    let list_again = render_paint_list(&light.tree, &light.options);
    assert_eq!(list, list_again, "paint list must be deterministic");
    assert!(
        list.ops().len() > 25,
        "fixture should produce a meaningful paint list"
    );
    assert!(
        list.ops()
            .iter()
            .any(|op| matches!(op, PaintOp::Text { .. })),
        "fixture should include text ops"
    );

    let dark_image = render_snapshot(&dark.tree, &dark.options);
    assert_ne!(
        first.encode_png(),
        dark_image.encode_png(),
        "light and dark theme tokens must change snapshot bytes"
    );
    assert_ne!(
        first.pixel(0, 0),
        dark_image.pixel(0, 0),
        "canvas color should follow color scheme"
    );
    assert_eq!(dark.options.color_scheme, ColorScheme::Dark);

    let custom_image = render_snapshot(&custom.tree, &custom.options);
    assert_ne!(
        first.encode_png(),
        custom_image.encode_png(),
        "custom theme overrides must change snapshot bytes"
    );
    assert_ne!(first.pixel(0, 0), custom_image.pixel(0, 0));
}

#[test]
fn chinese_text_fixture_uses_deterministic_blocks_and_metrics() {
    let fixtures = fixtures();
    let chinese = fixtures
        .iter()
        .find(|fixture| fixture.name == "chinese_text_light")
        .expect("chinese fixture");
    let image = render_snapshot(&chinese.tree, &chinese.options);
    assert_eq!((image.width(), image.height()), (300, 180));
    let list = render_paint_list(&chinese.tree, &chinese.options);
    let text_ops: Vec<&String> = list
        .ops()
        .iter()
        .filter_map(|op| match op {
            PaintOp::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert!(
        text_ops
            .iter()
            .any(|text| text.contains('保') || text.contains('存')),
        "Chinese labels should flow into text ops: {text_ops:?}"
    );
    assert!(
        text_ops.iter().any(|text| text.contains("ASCII")),
        "mixed ASCII text should keep its deterministic glyph path: {text_ops:?}"
    );
    // The Chinese fixture must be non-trivial and deterministic.
    assert!(image.pixels().iter().any(|&byte| byte != image.pixels()[0]));
    assert_eq!(
        image.encode_png(),
        render_snapshot(&chinese.tree, &chinese.options).encode_png()
    );
}

#[test]
fn png_encoder_writes_valid_minimal_png_structure() {
    let image = snapshot::SnapshotImage::filled(3, 2, SnapshotColor::rgba(0x11, 0x22, 0x33, 0xFF));
    let png = encode_png(3, 2, image.pixels());
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    // IHDR chunk starts at byte 8: length=13, type=IHDR, width=3, height=2.
    assert_eq!(&png[8..12], &13u32.to_be_bytes());
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(&png[16..20], &3u32.to_be_bytes());
    assert_eq!(&png[20..24], &2u32.to_be_bytes());
    assert_eq!(&png[24..29], &[8, 6, 0, 0, 0]);
    assert!(png.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]));
    // 1x1 opaque image: decode of stored/fixed-huffman stream is covered by
    // the golden pipeline; here we at least verify determinism and signature.
    assert_eq!(png, encode_png(3, 2, image.pixels()));
}

#[test]
fn sha256_matches_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"hello world"),
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
    );
}

#[test]
fn snapshot_does_not_require_a_gpui_context() {
    // Pure function: a minimal tree and options render without TestAppContext.
    let tree = SemanticTree::new(Node::new("window", Role::Window, "Smoke").child(
        Node::new("screen", Role::Screen, "Smoke").child(Node::new("text", Role::Text, "hello")),
    ));
    let options = RenderOptions::default().size(120.0, 80.0);
    let image = render_snapshot(&tree, &options);
    assert_eq!((image.width(), image.height()), (120, 80));
}

#[test]
fn update_and_verify_roundtrip_detects_drift() {
    let dir = std::env::temp_dir().join(format!("trel-snapshot-roundtrip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rendered = update_goldens(&dir).expect("write temporary goldens");
    assert_eq!(rendered.len(), 5);
    let verified = verify_goldens(&dir).expect("fresh goldens verify");
    assert_eq!(verified.len(), rendered.len());
    // Corrupt one golden and ensure verification reports it.
    let target = dir.join(rendered[0].file_name());
    let mut bytes = std::fs::read(&target).expect("read golden");
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    std::fs::write(&target, bytes).expect("write corrupted golden");
    let errors = verify_goldens(&dir).expect_err("corrupted golden must fail verification");
    assert!(
        errors
            .iter()
            .any(|error| error.contains(&rendered[0].file_name())),
        "expected mismatch for {}: {errors:?}",
        rendered[0].file_name()
    );
    let _ = std::fs::remove_dir_all(PathBuf::from(&dir));
}
