//! Native interactive dashboard example.
//!
//! Usage:
//!   cargo run -p dashboard-app --locked
//!   cargo run -p dashboard-app --locked -- --dark
//!   cargo run -p dashboard-app --locked -- --snapshot target/dashboard.png

use std::process::ExitCode;

use dashboard_app::{render_snapshot, run_native, DashboardState, Section};
use trel_render_wgpu::ColorScheme;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("dashboard error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut snapshot: Option<String> = None;
    let mut section = Section::Overview;
    let mut dark = std::env::var("TREL_COLOR_SCHEME")
        .map(|value| value.eq_ignore_ascii_case("dark"))
        .unwrap_or(false);
    let mut scale = 1.0f32;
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
            "--section" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--section requires a name".to_string())?;
                section = Section::parse(&raw).ok_or_else(|| {
                    format!("unknown section `{raw}` (overview|analytics|projects|settings)")
                })?;
            }
            "--scale" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--scale requires a number".to_string())?;
                scale = raw
                    .parse::<f32>()
                    .ok()
                    .filter(|value| *value > 0.0)
                    .ok_or_else(|| format!("invalid --scale value `{raw}`"))?;
            }
            "-h" | "--help" => {
                println!(
                    "Native Trel dashboard example\n\n\
                     USAGE:\n  cargo run -p dashboard-app --locked -- [OPTIONS]\n\n\
                     OPTIONS:\n  --dark, --light      Select the Trel Zinc color scheme\n  --section NAME       Initial page: overview | analytics | projects | settings\n  --snapshot FILE      Render the initial screen to PNG instead of opening a window\n  --scale N            Snapshot scale factor (default 1.0)\n  -h, --help           Show this help"
                );
                return Ok(());
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    let scheme = if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    };
    let state = DashboardState {
        section,
        ..DashboardState::default()
    };
    if let Some(path) = snapshot {
        let image = render_snapshot(&state, scheme, scale).map_err(|error| error.to_string())?;
        image.save_png(&path).map_err(|error| error.to_string())?;
        println!("wrote {path} ({}x{})", image.width, image.height);
        return Ok(());
    }
    run_native(state, scheme).map_err(|error| error.to_string())
}
