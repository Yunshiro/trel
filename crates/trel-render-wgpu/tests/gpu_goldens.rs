//! Real GPU offscreen golden snapshots (platform-specific).
//!
//! Goldens are stored per OS under `tests/snapshots/<platform>/` because font
//! rasterization differs across platforms. Set `UPDATE_SNAPSHOTS=1` to rewrite
//! the current platform's goldens after reviewing the diff. Set
//! `TREL_REQUIRE_GPU=1` to turn a missing wgpu adapter into a hard failure
//! instead of a graceful skip (used by CI).

use std::path::PathBuf;

use trel_core::{Dimension, Node, NodeStyle, Role, SemanticTree};
use trel_render_wgpu::paint::WgpuRenderer;
use trel_render_wgpu::snapshot::{fixtures, render_fixture, verify_fixture_has_ink, Fixture};
use trel_render_wgpu::theme::{ColorScheme, WgpuTheme};
use trel_render_wgpu::Size;

fn platform_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(platform_name())
}

fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn require_gpu_env() -> bool {
    std::env::var("TREL_REQUIRE_GPU").is_ok_and(|value| {
        let value = value.trim();
        !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
    })
}

fn require_adapter() -> bool {
    if WgpuRenderer::new().is_ok() {
        return true;
    }
    if require_gpu_env() {
        panic!(
            "TREL_REQUIRE_GPU is set but no wgpu adapter is available on {}; \
             GPU golden verification cannot be skipped",
            platform_name()
        );
    }
    false
}

fn assert_image_dimensions(
    image: &trel_render_wgpu::RgbaImage,
    fixture_name: &str,
    size: Size,
    scale: f32,
) {
    let expected_width = (size.width * scale).round() as u32;
    let expected_height = (size.height * scale).round() as u32;
    assert_eq!(
        image.width, expected_width,
        "{fixture_name} width must equal logical width * scale"
    );
    assert_eq!(
        image.height, expected_height,
        "{fixture_name} height must equal logical height * scale"
    );
}

#[test]
fn render_fixtures_match_gpu_goldens() {
    if !require_adapter() {
        eprintln!(
            "skipping GPU golden test on {}: no wgpu adapter available",
            platform_name()
        );
        return;
    }
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    let dir = platform_dir();
    if update {
        std::fs::create_dir_all(&dir).expect("create golden dir");
    }
    // macOS ships goldens in the repository, so missing files there are a
    // hard failure. Linux and Windows compare bytes when a checked-in golden
    // exists, and otherwise still assert that real GPU rendering produced ink
    // until their own platform goldens are generated and committed.
    let require_goldens = cfg!(target_os = "macos");
    let scale = 1.0f32;
    let mut checked = 0usize;
    let mut missing = 0usize;
    let mut rendered = 0usize;
    let fixtures = fixtures();
    assert_eq!(fixtures.len(), 3, "primary fixture count");
    for fixture in &fixtures {
        for (suffix, scheme) in [("light", ColorScheme::Light), ("dark", ColorScheme::Dark)] {
            let theme = WgpuTheme::new(&trel_theme::Theme::shadcn_zinc(), scheme);
            let image = render_fixture(fixture, &theme, scale)
                .unwrap_or_else(|error| panic!("render fixture {}: {error:?}", fixture.name));
            assert_image_dimensions(&image, fixture.name, fixture.size, scale);
            assert!(
                verify_fixture_has_ink(&image),
                "fixture {} {suffix} should contain non-uniform pixels",
                fixture.name
            );
            rendered += 1;
            let png = image.encode_png().expect("encode png");
            let path = dir.join(format!("{}_{suffix}.png", fixture.name));
            if update {
                std::fs::write(&path, &png).expect("write golden");
                continue;
            }
            if !path.exists() {
                if require_goldens {
                    panic!(
                        "missing GPU golden {} for {} (checked-in macOS goldens are required)",
                        path.display(),
                        platform_name()
                    );
                }
                missing += 1;
                eprintln!(
                    "no checked-in {} platform golden yet for {}; verified ink only",
                    platform_name(),
                    path.display()
                );
                continue;
            }
            let golden = std::fs::read(&path).expect("read golden");
            if golden != png {
                panic!(
                    "GPU golden mismatch for {}: regenerate with UPDATE_SNAPSHOTS=1 after reviewing the diff",
                    path.display()
                );
            }
            checked += 1;
        }
    }
    assert_eq!(
        rendered,
        fixtures.len() * 2,
        "each fixture must render in light and dark schemes"
    );
    assert!(rendered > 0, "no GPU fixtures were rendered");
    if !update {
        eprintln!(
            "verified {checked} GPU golden image(s) on {} in {}; {missing} image(s) had no checked-in {} golden (ink verified)",
            platform_name(),
            dir.display(),
            platform_name()
        );
    }
    if require_goldens && !update {
        assert_eq!(
            checked,
            rendered,
            "expected all {} macOS GPU goldens in {}",
            rendered,
            dir.display()
        );
    }
}

#[test]
fn offscreen_render_dimensions_follow_scale() {
    if !require_adapter() {
        eprintln!(
            "skipping GPU scale test on {}: no wgpu adapter available",
            platform_name()
        );
        return;
    }
    let tree = SemanticTree::new(
        Node::new("window", Role::Window, "Scale probe")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(Node::new("label", Role::Text, "Scale probe")),
    );
    let fixture = Fixture {
        name: "scale_probe",
        tree,
        size: Size::new(120.0, 80.0),
    };
    let theme = WgpuTheme::light();
    for (scale, width, height) in [(1.0f32, 120u32, 80u32), (1.5, 180, 120), (2.0, 240, 160)] {
        let image = render_fixture(&fixture, &theme, scale)
            .unwrap_or_else(|error| panic!("render scale probe at {scale}x: {error:?}"));
        assert_eq!(
            (image.width, image.height),
            (width, height),
            "render dimensions at {scale}x scale"
        );
        assert!(
            verify_fixture_has_ink(&image),
            "scale probe at {scale}x should contain ink"
        );
    }
}
