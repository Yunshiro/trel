//! Interactive 94-role component gallery for the wgpu renderer.
//!
//! Usage:
//!   cargo run -p trel-render-wgpu --example gallery --locked
//!   cargo run -p trel-render-wgpu --example gallery --locked -- --snapshot gallery.png
//!   TREL_COLOR_SCHEME=dark cargo run -p trel-render-wgpu --example gallery --locked

use std::process::ExitCode;

use trel_render_wgpu::gallery::{render_gallery_image, run_gallery};
use trel_render_wgpu::{ColorScheme, Size};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gallery error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut snapshot: Option<String> = None;
    let mut dark = std::env::var("TREL_COLOR_SCHEME")
        .map(|value| value.eq_ignore_ascii_case("dark"))
        .unwrap_or(false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dark" => dark = true,
            "--light" => dark = false,
            "--snapshot" => {
                snapshot = Some(
                    args.next()
                        .ok_or_else(|| "--snapshot requires a path".to_string())?,
                );
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    let scheme = if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    };
    if let Some(path) = snapshot {
        let image = render_gallery_image(scheme, Size::new(1440.0, 920.0), 1.0)
            .map_err(|error| error.to_string())?;
        image.save_png(&path).map_err(|error| error.to_string())?;
        println!("wrote {path} ({}x{})", image.width, image.height);
        return Ok(());
    }
    run_gallery().map_err(|error| error.to_string())
}
