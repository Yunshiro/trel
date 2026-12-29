//! Real GPUI headless GPU snapshot tests (Linux `wgpu` / macOS Metal).
//!
//! This integration test is declared with `harness = false` in `Cargo.toml`
//! so its `main` runs on the process main thread (required by the macOS
//! platform text system). It is built only with `--features gpu-snapshot`.
//!
//! On Linux/macOS it renders the representative semantic trees through
//! `HeadlessAppContext` + `TrelView` + `PlatformHeadlessRenderer`, asserts
//! visual invariants and cross-run determinism, and verifies committed PNGs
//! and `manifest.txt` when present. The `native-render-linux-gpu` CI job runs
//! this with `-- --update` (or `UPDATE_GPU_SNAPSHOTS=1`) on the first run
//! when no goldens are committed yet and uploads the generated real GPU
//! captures.
//!
//! On Windows it prints a skip notice and exits successfully: GPUI 0.3.0 has
//! no `PlatformHeadlessRenderer` there; the Windows CI job runs the separate
//! CPU software fallback `tests/snapshots.rs`.

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() {
    if let Err(error) = run() {
        eprintln!("gpu_snapshots failed: {error}");
        std::process::exit(1);
    }
    println!("gpu_snapshots: ok");
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    println!(
        "gpu_snapshots: skipped on this target (GPUI 0.3.0 PlatformHeadlessRenderer is Linux/macOS only)"
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run() -> Result<(), String> {
    use trel_render_gpui::gpu_snapshot::{
        backend_name, gpu_golden_dir, render_gpu_fixture, render_gpu_image, update_gpu_goldens,
        verify_gpu_goldens, GPU_MANIFEST_FILE,
    };
    use trel_render_gpui::snapshot::{fixtures, sha256_hex, snapshot_dimensions};

    println!(
        "real GPUI headless GPU snapshot backend: {}",
        backend_name()
    );
    let dir = gpu_golden_dir();
    let update = std::env::args().any(|arg| arg == "--update")
        || std::env::var("UPDATE_GPU_SNAPSHOTS").is_ok_and(|value| value == "1");
    if update {
        update_gpu_goldens(&dir)?;
    }
    let verified = verify_gpu_goldens(&dir)
        .map_err(|errors| format!("GPU golden verification failed:\n{}", errors.join("\n")))?;
    let all_fixtures = fixtures();
    if verified.len() != all_fixtures.len() || verified.len() != 5 {
        return Err(format!(
            "expected 5 real GPU snapshot fixtures, got {}",
            verified.len()
        ));
    }
    for record in &verified {
        let file = std::fs::read(dir.join(record.file_name()))
            .map_err(|error| format!("{}: golden readable: {error}", record.file_name()))?;
        if file != record.png {
            return Err(format!(
                "{}: committed bytes differ from render",
                record.file_name()
            ));
        }
        if record.sha256 != sha256_hex(&file) {
            return Err(format!("{}: manifest sha256 mismatch", record.file_name()));
        }
        if file[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
            return Err(format!("{}: not a PNG", record.file_name()));
        }
    }
    if !dir.join(GPU_MANIFEST_FILE).is_file() {
        return Err(format!(
            "{GPU_MANIFEST_FILE} missing from {}",
            dir.display()
        ));
    }

    // Real GPU output must be a meaningful, theme-sensitive scene rather than
    // a blank/canvas-only frame.
    let light = all_fixtures
        .iter()
        .find(|fixture| fixture.name == "dashboard_light")
        .ok_or("missing dashboard_light fixture")?;
    let dark = all_fixtures
        .iter()
        .find(|fixture| fixture.name == "dashboard_dark")
        .ok_or("missing dashboard_dark fixture")?;
    let custom = all_fixtures
        .iter()
        .find(|fixture| fixture.name == "dashboard_custom_theme")
        .ok_or("missing dashboard_custom_theme fixture")?;
    let light_image = render_gpu_image(&light.tree, &light.options)?;
    let (expected_width, expected_height) = snapshot_dimensions(&light.options);
    if (light_image.width(), light_image.height()) != (expected_width, expected_height) {
        return Err(format!(
            "dashboard_light capture is {}x{}, expected {}x{} (1x scale)",
            light_image.width(),
            light_image.height(),
            expected_width,
            expected_height
        ));
    }
    let pixels = light_image.pixels();
    let first_pixel = [pixels[0], pixels[1], pixels[2], pixels[3]];
    if !pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| *pixel != first_pixel)
    {
        return Err("dashboard_light GPU capture is a single flat color".to_string());
    }
    let dark_image = render_gpu_image(&dark.tree, &dark.options)?;
    if light_image.encode_png() == dark_image.encode_png() {
        return Err("light and dark GPU captures must differ".to_string());
    }
    let custom_image = render_gpu_image(&custom.tree, &custom.options)?;
    if light_image.encode_png() == custom_image.encode_png() {
        return Err("custom theme GPU capture must differ from light".to_string());
    }

    // Determinism: two independent headless windows must produce byte-equal
    // PNGs; update_gpu_goldens also checks this for every fixture.
    let second = render_gpu_image(&light.tree, &light.options)?;
    if light_image.pixels() != second.pixels() {
        return Err("two independent GPU headless renders of dashboard_light differ".to_string());
    }
    let fixture_record = render_gpu_fixture(light)?;
    if fixture_record.png != light_image.encode_png() {
        return Err("render_gpu_fixture disagrees with render_gpu_image".to_string());
    }
    Ok(())
}
