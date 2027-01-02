//! Native ERP Lite example.
//!
//! Usage:
//!   cargo run -p erp-app --locked
//!   cargo run -p erp-app --locked -- --section inventory
//!   cargo run -p erp-app --locked -- --dark
//!   cargo run -p erp-app --locked -- --snapshot target/erp.png

use std::process::ExitCode;

use erp_app::{render_snapshot, run_native, ErpApp, Section};
use trel_render_wgpu::ColorScheme;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("erp error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut snapshot: Option<String> = None;
    let mut section = Section::Overview;
    let mut dialog = false;
    let mut dark = std::env::var("TREL_COLOR_SCHEME")
        .map(|value| value.eq_ignore_ascii_case("dark"))
        .unwrap_or(false);
    let mut scale = 1.0f32;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dark" => dark = true,
            "--light" => dark = false,
            "--section" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--section requires a name".to_string())?;
                section = Section::parse(&raw).ok_or_else(|| {
                    format!(
                        "unknown section `{raw}` (overview|purchasing|inventory|invoices|suppliers|activity|settings)"
                    )
                })?;
            }
            "--dialog" => dialog = true,
            "--snapshot" => {
                snapshot = Some(
                    args.next()
                        .ok_or_else(|| "--snapshot requires a path".to_string())?,
                );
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
                    "Native Trel ERP Lite example\n\n\
                     USAGE:\n  cargo run -p erp-app --locked -- [OPTIONS]\n\n\
                     OPTIONS:\n  --dark, --light      Select the Trel Zinc color scheme\n  --section NAME       Initial page: overview | purchasing | inventory | invoices | suppliers | activity | settings\n  --dialog             Open the New purchase order dialog\n  --snapshot FILE      Render the initial screen to PNG instead of opening a window\n  --scale N            Snapshot scale factor (default 1.0)\n  -h, --help           Show this help"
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
    let mut app = ErpApp::seeded().with_section(section);
    if dialog {
        app = app.with_new_order_dialog();
    }
    if let Some(path) = snapshot {
        let image = render_snapshot(&app, scheme, scale).map_err(|error| error.to_string())?;
        image.save_png(&path).map_err(|error| error.to_string())?;
        println!("wrote {path} ({}x{})", image.width, image.height);
        return Ok(());
    }
    run_native(app, scheme).map_err(|error| error.to_string())
}
