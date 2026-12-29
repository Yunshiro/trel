//! Render or verify real GPUI headless GPU snapshots (Linux `wgpu` / macOS Metal).
//!
//! Requires the `gpu-snapshot` feature (it enables GPUI's `test-support`
//! headless renderer API):
//!
//! ```sh
//! cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked
//! cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked -- --update
//! UPDATE_GPU_SNAPSHOTS=1 cargo run -p trel-render-gpui --features gpu-snapshot --example gpu_snapshots --locked
//! ```
//!
//! The macOS text system requires the main thread; running this example (or
//! the harness=false `gpu_snapshots` test) from `main` satisfies that. On
//! Windows GPUI 0.3.0 has no `PlatformHeadlessRenderer`; capture returns an
//! explicit error and Windows CI keeps using the CPU software fallback in
//! `examples/snapshots.rs`.

use trel_render_gpui::gpu_snapshot::{
    backend_name, gpu_golden_dir, is_supported, update_gpu_goldens, verify_gpu_goldens,
    GPU_MANIFEST_FILE,
};

fn main() {
    let dir = gpu_golden_dir();
    println!(
        "real GPUI headless GPU snapshot backend: {}",
        backend_name()
    );
    if !is_supported() {
        eprintln!(
            "gpu_snapshots requires Linux (wgpu headless) or macOS (Metal headless); \
             this target has no GPUI 0.3.0 PlatformHeadlessRenderer. \
             Use `cargo run -p trel-render-gpui --example snapshots --locked` for the CPU software fallback."
        );
        std::process::exit(1);
    }
    let update = std::env::args().any(|arg| arg == "--update")
        || std::env::var("UPDATE_GPU_SNAPSHOTS").is_ok_and(|value| value == "1");
    if update {
        match update_gpu_goldens(&dir) {
            Ok(rendered) => {
                for snapshot in &rendered {
                    println!(
                        "updated {} ({}x{}, {} bytes, sha256 {})",
                        snapshot.file_name(),
                        snapshot.width,
                        snapshot.height,
                        snapshot.png.len(),
                        snapshot.sha256
                    );
                }
                match verify_gpu_goldens(&dir) {
                    Ok(_) => println!(
                        "wrote and verified {} real GPU snapshots + {} in {}",
                        rendered.len(),
                        GPU_MANIFEST_FILE,
                        dir.display()
                    ),
                    Err(errors) => {
                        for error in errors {
                            eprintln!("GPU snapshot verification failed: {error}");
                        }
                        std::process::exit(1);
                    }
                }
            }
            Err(error) => {
                eprintln!("failed to render GPU snapshots: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    match verify_gpu_goldens(&dir) {
        Ok(rendered) => {
            for snapshot in &rendered {
                println!(
                    "ok {} ({}x{}, {} bytes, sha256 {})",
                    snapshot.file_name(),
                    snapshot.width,
                    snapshot.height,
                    snapshot.png.len(),
                    snapshot.sha256
                );
            }
            println!(
                "verified {} real GPU snapshots in {}",
                rendered.len(),
                dir.display()
            );
        }
        Err(errors) => {
            for error in errors {
                eprintln!("GPU snapshot mismatch: {error}");
            }
            eprintln!(
                "regenerate with --update or UPDATE_GPU_SNAPSHOTS=1 on Linux/macOS \
                 (golden dir: {})",
                dir.display()
            );
            std::process::exit(1);
        }
    }
}
