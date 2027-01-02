//! Native interactive dashboard example.
//!
//! Usage:
//!   cargo run -p dashboard-app --locked
//!   cargo run -p dashboard-app --locked -- --dark
//!   cargo run -p dashboard-app --locked -- --snapshot target/dashboard.png

use std::process::ExitCode;

use std::path::PathBuf;

use dashboard_app::{render_snapshot, run_demo, run_native_with_control, DashboardState, Section};
use trel_render_wgpu::{ColorScheme, ControlServerConfig, DemoRecordOptions};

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
    let mut control = false;
    let mut descriptor = PathBuf::from(".trel/session.json");
    let mut demo: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut width: Option<u32> = None;
    let mut height: Option<u32> = None;
    let mut fps: Option<u32> = None;
    let mut png_frames = false;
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
            "--control" => control = true,
            "--descriptor" => {
                descriptor = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--descriptor requires a path".to_string())?,
                );
            }
            "--demo-play" => {
                demo =
                    Some(PathBuf::from(args.next().ok_or_else(|| {
                        "--demo-play requires a script path".to_string()
                    })?));
            }
            "--out" => {
                out = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--out requires a path".to_string())?,
                ));
            }
            "--width" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--width requires a number".to_string())?;
                width = Some(
                    raw.parse::<u32>()
                        .ok()
                        .filter(|value| *value > 0)
                        .ok_or_else(|| format!("invalid --width value `{raw}`"))?,
                );
            }
            "--height" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--height requires a number".to_string())?;
                height = Some(
                    raw.parse::<u32>()
                        .ok()
                        .filter(|value| *value > 0)
                        .ok_or_else(|| format!("invalid --height value `{raw}`"))?,
                );
            }
            "--fps" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--fps requires a number".to_string())?;
                fps = Some(
                    raw.parse::<u32>()
                        .ok()
                        .filter(|value| *value > 0 && *value <= 240)
                        .ok_or_else(|| format!("invalid --fps value `{raw}`"))?,
                );
            }
            "--png-frames" => png_frames = true,
            "-h" | "--help" => {
                println!(
                    "Native Trel dashboard example\n\n\
                     USAGE:\n  cargo run -p dashboard-app --locked -- [OPTIONS]\n\n\
                     OPTIONS:\n  --dark, --light      Select the Trel Zinc color scheme\n  --section NAME       Initial page: overview | analytics | projects | settings\n  --snapshot FILE      Render the initial screen to PNG instead of opening a window\n  --scale N            Snapshot scale factor (default 1.0)\n  --control            Expose this native window over the local Trel control protocol\n  --descriptor FILE    Control descriptor path (default: .trel/session.json)\n  --demo-play FILE     Play a deterministic demo script offscreen and record frames\n  --out FILE           Recording output (.mp4 via ffmpeg, or PNG frames directory)\n  --width/--height N   Recording dimensions (default 1920x1080)\n  --fps N              Recording frame rate (default 60)\n  --png-frames         Force PNG frame sequence output\n  -h, --help           Show this help"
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
    if let Some(script) = demo {
        let options = DemoRecordOptions {
            output: out,
            width,
            height,
            fps,
            prefer_png: png_frames,
        };
        let result =
            run_demo(state, scheme, &script, &options).map_err(|error| error.to_string())?;
        println!(
            "recorded {} frames at {}x{}@{}fps -> {}{}",
            result.frames,
            result.width,
            result.height,
            result.fps,
            result.output.display(),
            if result.png_sequence {
                " (PNG sequence)"
            } else {
                ""
            }
        );
        return Ok(());
    }
    let control = if control {
        Some(ControlServerConfig::for_project(descriptor))
    } else {
        None
    };
    if let Some(config) = &control {
        eprintln!(
            "trel native control: descriptor {} (token auth enabled)",
            config.descriptor_path.display()
        );
    }
    run_native_with_control(state, scheme, control).map_err(|error| error.to_string())
}
