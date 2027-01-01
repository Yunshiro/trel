//! Render all deterministic fixtures with the real wgpu offscreen path and
//! print timing information.
//!
//! Usage:
//!   cargo run -p trel-render-wgpu --example render_fixtures --locked -- [output-dir] [--scale N] [--roles]

use std::path::PathBuf;
use std::time::Instant;

use trel_render_wgpu::snapshot::{fixtures, render_fixture, role_sheets, verify_fixture_has_ink};
use trel_render_wgpu::{ColorScheme, WgpuTheme};

fn parse_args() -> Result<(PathBuf, f32, bool), String> {
    let mut out_dir: Option<PathBuf> = None;
    let mut scale = 1.0_f32;
    let mut roles = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--scale" {
            let raw = args
                .next()
                .ok_or_else(|| "--scale requires a positive number".to_string())?;
            scale = raw
                .parse::<f32>()
                .ok()
                .filter(|value| value.is_finite() && *value > 0.0)
                .ok_or_else(|| format!("invalid --scale value `{raw}`"))?;
        } else if let Some(raw) = arg.strip_prefix("--scale=") {
            scale = raw
                .parse::<f32>()
                .ok()
                .filter(|value| value.is_finite() && *value > 0.0)
                .ok_or_else(|| format!("invalid --scale value `{raw}`"))?;
        } else if arg == "--roles" {
            roles = true;
        } else if arg.starts_with('-') {
            return Err(format!("unknown option `{arg}`"));
        } else if out_dir.is_none() {
            out_dir = Some(PathBuf::from(arg));
        } else {
            return Err(format!("unexpected argument `{arg}`"));
        }
    }
    Ok((
        out_dir.unwrap_or_else(|| PathBuf::from("target/trel-render-wgpu-fixtures")),
        scale,
        roles,
    ))
}

fn main() -> Result<(), String> {
    let (out_dir, scale, roles) = parse_args()?;
    std::fs::create_dir_all(&out_dir).map_err(|error| error.to_string())?;
    let fixtures = if roles { role_sheets() } else { fixtures() };
    for fixture in &fixtures {
        for scheme in [ColorScheme::Light, ColorScheme::Dark] {
            let theme = WgpuTheme::new(&trel_theme::Theme::shadcn_zinc(), scheme);
            let started = Instant::now();
            let image =
                render_fixture(fixture, &theme, scale).map_err(|error| error.to_string())?;
            let elapsed = started.elapsed();
            if !verify_fixture_has_ink(&image) {
                return Err(format!(
                    "fixture {} {:?} rendered a uniform image",
                    fixture.name, scheme
                ));
            }
            let suffix = match scheme {
                ColorScheme::Light => "light",
                ColorScheme::Dark => "dark",
            };
            let path = out_dir.join(format!("{}_{}.png", fixture.name, suffix));
            image.save_png(&path).map_err(|error| error.to_string())?;
            println!(
                "{:<20} {:?} {}x{} @{} in {:.1}ms -> {}",
                fixture.name,
                scheme,
                image.width,
                image.height,
                scale,
                elapsed.as_secs_f64() * 1000.0,
                path.display()
            );
        }
    }
    Ok(())
}
