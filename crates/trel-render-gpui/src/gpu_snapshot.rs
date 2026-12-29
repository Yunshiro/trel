//! Real GPUI headless GPU snapshots (Linux `wgpu` / macOS Metal).
//!
//! This module is gated behind the `gpu-snapshot` feature because GPUI 0.3.0
//! only exposes its headless renderer and `HeadlessAppContext` with the
//! `test-support` feature enabled. Unlike [`crate::snapshot`] (a separate CPU
//! paint-list rasterizer used on Windows CI), this path runs the actual GPUI
//! element tree for [`crate::TrelView`] through `HeadlessAppContext`, draws a
//! real frame, and reads it back with
//! `gpui_platform::current_headless_renderer()`:
//!
//! * **Linux**: `WgpuHeadlessRenderer` (Vulkan/GL, e.g. Mesa lavapipe on CI)
//!   with real `CosmicTextSystem` text shaping and the in-crate PNG encoder.
//! * **macOS**: `MetalHeadlessRenderer` with the platform text system. Creating
//!   the platform text system requires the main thread, so run capture from a
//!   binary main thread (the `gpu_snapshots` example and test harness both do).
//! * **Windows**: GPUI 0.3.0 does not provide a `PlatformHeadlessRenderer`
//!   (`current_headless_renderer()` returns `None`), so this module returns a
//!   clear error instead of faking GPU output. Windows keeps using the
//!   deterministic CPU software fallback in [`crate::snapshot`].
//!
//! Golden PNGs and `manifest.txt` live under `tests/gpu_snapshots/` in this
//! crate. They are real GPU readbacks, so they are tied to the renderer/font
//! environment that produced them (the Linux CI job uses Mesa lavapipe plus
//! DejaVu/Noto CJK fonts); they are not portable pixel goldens across GPU
//! drivers or OS font stacks. Because the implementer could not execute a
//! Linux/macOS GPU locally, the initial committed directory only carries a
//! README: the `native-render-linux-gpu` CI job generates the first capture set
//! deterministically for review and uploads it as an artifact. Once
//! `manifest.txt` is committed, the test/example verify it byte-for-byte. Both
//! tests and the example also have an update mode and assert cross-run
//! determinism and basic visual invariants even before goldens are committed.

use std::fs;
use std::path::{Path, PathBuf};

use crate::snapshot::{encode_png, fixtures, sha256_hex, RenderedSnapshot, SnapshotFixture};
use crate::view::RenderOptions;
use trel_core::SemanticTree;
// `encode_png`/`sha256_hex` are used by `GpuSnapshotImage` and helpers below.

/// Directory (relative to the crate manifest) holding real GPU golden PNGs
/// and the SHA-256 manifest.
pub const GPU_GOLDEN_DIR: &str = "tests/gpu_snapshots";

/// Name of the GPU manifest file inside [`gpu_golden_dir`].
pub const GPU_MANIFEST_FILE: &str = "manifest.txt";

/// Straight RGBA8 image produced by the real GPUI headless GPU renderer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuSnapshotImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl GpuSnapshotImage {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Row-major RGBA8 bytes (`width * height * 4`).
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Encodes this image as PNG using the deterministic in-crate encoder.
    pub fn encode_png(&self) -> Vec<u8> {
        encode_png(self.width, self.height, &self.pixels)
    }

    /// SHA-256 of the encoded PNG bytes.
    pub fn png_sha256(&self) -> String {
        sha256_hex(&self.encode_png())
    }
}

/// Human-readable name of the backend used by this build target.
pub fn backend_name() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        "linux-wgpu-headless"
    }
    #[cfg(target_os = "macos")]
    {
        "macos-metal-headless"
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        "unsupported"
    }
}

/// Whether this target can run the real GPUI headless GPU renderer.
pub fn is_supported() -> bool {
    cfg!(any(target_os = "linux", target_os = "macos"))
}

/// Renders `tree` through a real GPUI headless window (`TrelView` draw +
/// `Window::render_to_image`) and returns the read-back RGBA8 image.
///
/// `options.width`/`options.height` are logical pixels; capture forces a
/// device scale factor of `1.0` so one logical pixel maps to one image pixel.
/// Returns a descriptive error on unsupported platforms (including Windows,
/// where GPUI 0.3.0 has no `PlatformHeadlessRenderer`) or when no usable GPU
/// adapter/renderer is available.
pub fn render_gpu_image(
    tree: &SemanticTree,
    options: &RenderOptions,
) -> Result<GpuSnapshotImage, String> {
    platform::render_image(tree.clone(), options.clone())
}

/// Renders one [`SnapshotFixture`] through the real GPUI headless renderer
/// and returns its deterministic PNG bytes plus SHA-256.
pub fn render_gpu_fixture(fixture: &SnapshotFixture) -> Result<RenderedSnapshot, String> {
    let image = render_gpu_image(&fixture.tree, &fixture.options)?;
    let png = image.encode_png();
    let sha256 = sha256_hex(&png);
    Ok(RenderedSnapshot {
        name: fixture.name,
        width: image.width(),
        height: image.height(),
        png,
        sha256,
    })
}

/// Renders every fixture from [`crate::snapshot::fixtures`] through the real
/// GPUI headless renderer.
pub fn render_gpu_fixtures() -> Result<Vec<RenderedSnapshot>, String> {
    fixtures().iter().map(render_gpu_fixture).collect()
}

/// Returns the absolute GPU golden directory for the crate.
pub fn gpu_golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(GPU_GOLDEN_DIR)
}

/// Formats the GPU manifest text (LF line endings).
pub fn gpu_manifest_text(rendered: &[RenderedSnapshot]) -> String {
    use std::fmt::Write as _;
    let mut text = String::from(
        "# trel-render-gpui real GPUI headless GPU snapshots (Linux wgpu / macOS Metal)\n\
         # Captured by HeadlessAppContext + TrelView render_to_image; not the CPU software fallback\n\
         # name width height bytes sha256\n",
    );
    for snapshot in rendered {
        let _ = writeln!(
            text,
            "{} {} {} {} {}",
            snapshot.name,
            snapshot.width,
            snapshot.height,
            snapshot.png.len(),
            snapshot.sha256
        );
    }
    text
}

/// Regenerates every real GPU golden PNG plus `manifest.txt` in `dir`.
///
/// Renders the fixture set twice first and refuses to write if the two passes
/// differ, so even the first CI generation is a determinism check rather than a
/// blind overwrite.
pub fn update_gpu_goldens(dir: &Path) -> Result<Vec<RenderedSnapshot>, String> {
    let first = render_gpu_fixtures()?;
    let second = render_gpu_fixtures()?;
    if first.len() != second.len() {
        return Err("GPU snapshot fixture count changed between passes".to_string());
    }
    for (a, b) in first.iter().zip(second.iter()) {
        if a.png != b.png {
            return Err(format!(
                "{}: real GPU headless render is not deterministic across two passes (sha256 {} vs {})",
                a.name, a.sha256, b.sha256
            ));
        }
    }
    fs::create_dir_all(dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    for snapshot in &first {
        fs::write(dir.join(snapshot.file_name()), &snapshot.png)
            .map_err(|error| format!("write {}: {error}", snapshot.file_name()))?;
    }
    fs::write(dir.join(GPU_MANIFEST_FILE), gpu_manifest_text(&first))
        .map_err(|error| format!("write {GPU_MANIFEST_FILE}: {error}"))?;
    Ok(first)
}

/// Verifies committed GPU golden PNGs and the manifest against a fresh real
/// GPUI headless render.
pub fn verify_gpu_goldens(dir: &Path) -> Result<Vec<RenderedSnapshot>, Vec<String>> {
    let rendered = match render_gpu_fixtures() {
        Ok(rendered) => rendered,
        Err(error) => return Err(vec![error]),
    };
    let mut errors = Vec::new();
    for snapshot in &rendered {
        let path = dir.join(snapshot.file_name());
        match fs::read(&path) {
            Ok(bytes) => {
                if bytes != snapshot.png {
                    errors.push(format!(
                        "{}: PNG bytes differ from real GPU render (file {} bytes sha256 {}, rendered {} bytes sha256 {})",
                        snapshot.file_name(),
                        bytes.len(),
                        sha256_hex(&bytes),
                        snapshot.png.len(),
                        snapshot.sha256
                    ));
                }
            }
            Err(error) => errors.push(format!(
                "{}: cannot read GPU golden: {error}",
                snapshot.file_name()
            )),
        }
    }
    let manifest_path = dir.join(GPU_MANIFEST_FILE);
    match fs::read_to_string(&manifest_path) {
        Ok(text) => {
            let actual: Vec<String> = text
                .lines()
                .map(str::trim_end)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            let expected: Vec<String> = gpu_manifest_text(&rendered)
                .lines()
                .map(str::trim_end)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            if actual != expected {
                errors.push(format!(
                    "{GPU_MANIFEST_FILE} differs from generated GPU manifest:\n--- expected ---\n{}\n--- actual ---\n{}",
                    expected.join("\n"),
                    actual.join("\n")
                ));
            }
        }
        Err(error) => errors.push(format!(
            "{GPU_MANIFEST_FILE}: cannot read GPU manifest: {error} (first CI run generates real GPU goldens with `-- --update` / UPDATE_GPU_SNAPSHOTS=1)"
        )),
    }
    if errors.is_empty() {
        Ok(rendered)
    } else {
        Err(errors)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod platform {
    use std::sync::Arc;

    use gpui::{px, size, AnyWindowHandle, AppContext, HeadlessAppContext, PlatformTextSystem};
    use trel_core::SemanticTree;

    use super::GpuSnapshotImage;
    use crate::view::{RenderOptions, TrelView};

    fn text_system() -> Result<Arc<dyn PlatformTextSystem>, String> {
        #[cfg(target_os = "linux")]
        {
            // Real cosmic-text shaping/font access without requiring a display
            // server or the optional GPUI X11/Wayland platform features.
            Ok(Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new(
                "IBM Plex Sans",
            )))
        }
        #[cfg(target_os = "macos")]
        {
            // `MacPlatform::new` requires the macOS main thread. Both the
            // `gpu_snapshots` example and the harness=false test run on main.
            let platform = gpui_platform::current_platform(true);
            Ok(platform.text_system())
        }
    }

    pub(super) fn render_image(
        tree: SemanticTree,
        options: RenderOptions,
    ) -> Result<GpuSnapshotImage, String> {
        let width = if options.width.is_finite() {
            options.width.round().clamp(1.0, 8192.0)
        } else {
            960.0
        };
        let height = if options.height.is_finite() {
            options.height.round().clamp(1.0, 8192.0)
        } else {
            640.0
        };
        let platform_text_system = text_system()?;
        let mut cx = HeadlessAppContext::with_platform(
            platform_text_system,
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        let window = cx
            .open_window(size(px(width), px(height)), move |_window, cx| {
                cx.new(|_| TrelView::new(tree, &options))
            })
            .map_err(|error| format!("open GPUI headless window: {error:#}"))?;
        let handle: AnyWindowHandle = window.into();
        // TestWindow defaults to a 2x scale factor; pin 1x so snapshots use
        // one image pixel per logical pixel (matching the software fixtures).
        cx.simulate_window_scale_factor_change(handle, 1.0);
        cx.run_until_parked();
        // Draw after the scale change (and once more to settle layout probes
        // or deferred notifications queued by the first draw).
        for _ in 0..2 {
            cx.update_window(handle, |_, window, cx| {
                window.draw(cx).clear(cx);
            })
            .map_err(|error| format!("draw GPUI headless frame: {error:#}"))?;
            cx.run_until_parked();
        }
        let image = cx
            .capture_screenshot(handle)
            .map_err(|error| format!("capture GPUI headless frame: {error:#}"))?;
        let (image_width, image_height) = image.dimensions();
        let pixels = image.into_raw();
        if pixels.len() != image_width as usize * image_height as usize * 4 {
            return Err(format!(
                "GPUI headless readback returned {} bytes for {}x{} RGBA",
                pixels.len(),
                image_width,
                image_height
            ));
        }
        Ok(GpuSnapshotImage {
            width: image_width,
            height: image_height,
            pixels,
        })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod platform {
    use trel_core::SemanticTree;

    use super::GpuSnapshotImage;
    use crate::view::RenderOptions;

    pub(super) fn render_image(
        _tree: SemanticTree,
        _options: RenderOptions,
    ) -> Result<GpuSnapshotImage, String> {
        Err(
            "GPUI 0.3.0 provides a PlatformHeadlessRenderer only on Linux (wgpu) and macOS (Metal); \
             Windows has no headless renderer, so real GPU frame capture is unavailable here. \
             Use the deterministic CPU software fallback (`snapshot` module) on Windows."
                .to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_and_sha256_are_deterministic() {
        let image = GpuSnapshotImage {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let png = image.encode_png();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(png, image.encode_png());
        assert_eq!(image.png_sha256(), sha256_hex(&png));
    }

    #[test]
    fn manifest_text_is_lf_terminated() {
        let rendered = vec![RenderedSnapshot {
            name: "demo",
            width: 2,
            height: 1,
            png: vec![1, 2, 3],
            sha256: "deadbeef".to_string(),
        }];
        let text = gpu_manifest_text(&rendered);
        assert!(text.contains("demo 2 1 3 deadbeef\n"));
        assert!(!text.contains('\r'));
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    #[test]
    fn unsupported_platforms_report_an_error() {
        assert!(!is_supported());
        let err = render_gpu_image(
            &SemanticTree::new(trel_core::Node::new(
                "window",
                trel_core::Role::Window,
                "Unsupported",
            )),
            &RenderOptions::default().size(120.0, 80.0),
        )
        .expect_err("unsupported platform must not fake GPU output");
        assert!(err.contains("PlatformHeadlessRenderer"));
    }
}
