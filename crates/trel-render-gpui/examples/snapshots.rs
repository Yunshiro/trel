//! Render or verify the deterministic software snapshot fixtures.
//!
//! Usage:
//!   cargo run -p trel-render-gpui --example snapshots --locked            # verify
//!   cargo run -p trel-render-gpui --example snapshots -- --update         # regenerate
//!   UPDATE_SNAPSHOTS=1 cargo run -p trel-render-gpui --example snapshots  # regenerate
//!
//! These are CPU software snapshots (paint-list rasterizer), not GPU frame
//! captures. See `src/snapshot.rs` and `tests/snapshots/README.md`.

use trel_render_gpui::snapshot::{golden_dir, update_goldens, verify_goldens, MANIFEST_FILE};

fn main() {
    let dir = golden_dir();
    let update = std::env::args().any(|arg| arg == "--update")
        || std::env::var("UPDATE_SNAPSHOTS").is_ok_and(|value| value == "1");
    if update {
        match update_goldens(&dir) {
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
                println!("wrote {} and {} PNG files", MANIFEST_FILE, rendered.len());
            }
            Err(error) => {
                eprintln!("failed to update snapshots in {}: {error}", dir.display());
                std::process::exit(1);
            }
        }
        return;
    }
    match verify_goldens(&dir) {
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
                "verified {} software snapshots in {}",
                rendered.len(),
                dir.display()
            );
        }
        Err(errors) => {
            for error in errors {
                eprintln!("snapshot mismatch: {error}");
            }
            eprintln!(
                "regenerate with --update or UPDATE_SNAPSHOTS=1 (golden dir: {})",
                dir.display()
            );
            std::process::exit(1);
        }
    }
}
