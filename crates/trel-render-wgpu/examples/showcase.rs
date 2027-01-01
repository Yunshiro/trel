//! Launch the wgpu native showcase window or render a fixture to PNG.
//!
//! Usage:
//!   cargo run -p trel-render-wgpu --example showcase --locked
//!   cargo run -p trel-render-wgpu --example showcase --locked -- --dark
//!   cargo run -p trel-render-wgpu --example showcase --locked -- --fixture form_states --snapshot out.png
//!   cargo run -p trel-render-wgpu --example showcase --locked -- --list

use std::process::ExitCode;

use trel_render_wgpu::snapshot::{fixtures, render_fixture};
use trel_render_wgpu::{run, ColorScheme, RenderOptions, WgpuTheme};

fn main() -> ExitCode {
    match run_main() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("showcase error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_main() -> Result<(), String> {
    let mut fixture_name = "dashboard_light".to_string();
    let mut snapshot_path: Option<String> = None;
    let mut dark = std::env::var("TREL_COLOR_SCHEME")
        .map(|value| value.eq_ignore_ascii_case("dark"))
        .unwrap_or(false);
    let mut scale = 1.0f32;
    let mut list = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dark" => dark = true,
            "--light" => dark = false,
            "--list" => list = true,
            "--fixture" => {
                fixture_name = args
                    .next()
                    .ok_or_else(|| "--fixture requires a name".to_string())?;
            }
            "--snapshot" => {
                snapshot_path = Some(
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
            other => return Err(format!("unknown argument `{other}` (use --list)")),
        }
    }

    let available = fixtures();
    if list {
        for fixture in &available {
            println!(
                "{} ({}x{})",
                fixture.name, fixture.size.width, fixture.size.height
            );
        }
        return Ok(());
    }
    let fixture = available
        .iter()
        .find(|fixture| fixture.name == fixture_name)
        .ok_or_else(|| format!("unknown fixture `{fixture_name}` (use --list)"))?;
    let scheme = if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    };
    if let Some(path) = snapshot_path {
        let theme = WgpuTheme::new(&trel_theme::Theme::shadcn_zinc(), scheme);
        let image = render_fixture(fixture, &theme, scale).map_err(|error| error.to_string())?;
        image.save_png(&path).map_err(|error| error.to_string())?;
        println!("wrote {} ({}x{})", path, image.width, image.height);
        return Ok(());
    }

    let options = RenderOptions {
        title: format!("Trel wgpu · {fixture_name}"),
        size: fixture.size,
        theme: trel_theme::Theme::shadcn_zinc(),
        scheme,
        on_action: Some(std::sync::Arc::new(|event| {
            println!(
                "action: node={} role={:?} action={}{}",
                event.node_id,
                event.role,
                event.action,
                event
                    .arg
                    .as_deref()
                    .map(|arg| format!(" arg={arg}"))
                    .unwrap_or_default()
            );
        })),
        ..RenderOptions::default()
    };
    run(fixture.tree.clone(), options).map_err(|error| error.to_string())
}
