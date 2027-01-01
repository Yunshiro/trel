//! Real GPU offscreen goldens for the 94-role parity sheets.
//!
//! Goldens are stored per OS under `tests/snapshots/<platform>/` because font
//! rasterization differs across platforms. Set `UPDATE_SNAPSHOTS=1` to rewrite
//! the current platform's goldens after reviewing the diff. Set
//! `TREL_REQUIRE_GPU=1` to turn a missing wgpu adapter into a hard failure
//! instead of a graceful skip (used by CI).

use std::path::PathBuf;

use trel_render_wgpu::paint::WgpuRenderer;
use trel_render_wgpu::snapshot::{render_fixture, role_sheets, verify_fixture_has_ink};
use trel_render_wgpu::theme::{ColorScheme, WgpuTheme};

fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn platform_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(platform_name())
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
             role sheet GPU golden verification cannot be skipped",
            platform_name()
        );
    }
    false
}

#[test]
fn render_role_sheets_match_gpu_goldens() {
    if !require_adapter() {
        eprintln!(
            "skipping role sheet GPU golden test on {}: no wgpu adapter available",
            platform_name()
        );
        return;
    }
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    let dir = platform_dir();
    if update {
        std::fs::create_dir_all(&dir).expect("create golden dir");
    }
    // macOS checks in its goldens, so missing files there fail. Linux and
    // Windows compare bytes for any checked-in goldens and otherwise require
    // real GPU ink only (their platform goldens are generated separately).
    let require_goldens = cfg!(target_os = "macos");
    let scale = 1.0f32;
    let sheets = role_sheets();
    assert_eq!(sheets.len(), 12, "expected 12 role sheet permutations");
    let mut checked = 0usize;
    let mut missing = 0usize;
    let mut rendered = 0usize;
    for fixture in &sheets {
        for (suffix, scheme) in [("light", ColorScheme::Light), ("dark", ColorScheme::Dark)] {
            let theme = WgpuTheme::new(&trel_theme::Theme::shadcn_zinc(), scheme);
            let image = render_fixture(fixture, &theme, scale)
                .unwrap_or_else(|error| panic!("render role sheet {}: {error:?}", fixture.name));
            let expected_width = (fixture.size.width * scale).round() as u32;
            let expected_height = (fixture.size.height * scale).round() as u32;
            assert_eq!(
                image.width, expected_width,
                "{} {suffix} width must equal logical width * scale",
                fixture.name
            );
            assert_eq!(
                image.height, expected_height,
                "{} {suffix} height must equal logical height * scale",
                fixture.name
            );
            assert!(
                verify_fixture_has_ink(&image),
                "role sheet {} {suffix} should contain non-uniform pixels",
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
                        "missing role sheet GPU golden {} for {} (checked-in macOS goldens are required)",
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
                    "role sheet GPU golden mismatch for {}: regenerate with UPDATE_SNAPSHOTS=1 after reviewing the diff",
                    path.display()
                );
            }
            checked += 1;
        }
    }
    assert!(!sheets.is_empty(), "no role sheets were built");
    assert_eq!(
        rendered,
        sheets.len() * 2,
        "each role sheet must render in light and dark schemes"
    );
    assert_eq!(rendered, 24, "12 role sheets x 2 schemes");
    if !update {
        eprintln!(
            "verified {checked} role sheet GPU golden image(s) on {} in {}; {missing} image(s) had no checked-in {} golden (ink verified)",
            platform_name(),
            dir.display(),
            platform_name()
        );
    }
    if require_goldens && !update {
        assert_eq!(
            checked,
            rendered,
            "expected all {rendered} macOS role sheet GPU goldens in {}",
            dir.display()
        );
    }
}
