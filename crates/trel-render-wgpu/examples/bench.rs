//! Lightweight timing harness for the wgpu renderer.
//!
//! Usage:
//!   cargo run --release -p trel-render-wgpu --example bench --locked

use std::time::Instant;

use trel_render_wgpu::snapshot::fixtures;
use trel_render_wgpu::{ColorScheme, NativeRenderer, WgpuRenderer};
use trel_theme::Theme;

fn main() -> Result<(), String> {
    let fixture = fixtures()
        .into_iter()
        .find(|fixture| fixture.name == "dashboard_light")
        .ok_or_else(|| "dashboard_light fixture missing".to_string())?;

    let started = Instant::now();
    let theme = Theme::shadcn_zinc();
    let mut renderer = NativeRenderer::new(fixture.tree.clone(), &theme, ColorScheme::Light, 1.0);
    let mut painter = WgpuRenderer::new().map_err(|error| error.to_string())?;
    let init = started.elapsed();

    let started = Instant::now();
    let (_layout, scene) = renderer.build_scene(fixture.size, 1.0);
    let image = painter
        .render_to_image(&scene, &mut renderer.text_engine, 1.0)
        .map_err(|error| error.to_string())?;
    let cold = started.elapsed();
    println!(
        "cold_init={:.2}ms first_frame={:.2}ms image={}x{}",
        init.as_secs_f64() * 1000.0,
        cold.as_secs_f64() * 1000.0,
        image.width,
        image.height
    );

    let frames = 20usize;
    let mut build_total = 0.0f64;
    let mut paint_total = 0.0f64;
    for _ in 0..frames {
        let started = Instant::now();
        let (_layout, scene) = renderer.build_scene(fixture.size, 1.0);
        build_total += started.elapsed().as_secs_f64();

        let started = Instant::now();
        let image = painter
            .render_to_image(&scene, &mut renderer.text_engine, 1.0)
            .map_err(|error| error.to_string())?;
        paint_total += started.elapsed().as_secs_f64();
        assert!(image.width > 0);
    }
    println!(
        "warm_frames={} avg_build={:.2}ms avg_paint+readback={:.2}ms avg_total={:.2}ms",
        frames,
        build_total / frames as f64 * 1000.0,
        paint_total / frames as f64 * 1000.0,
        (build_total + paint_total) / frames as f64 * 1000.0
    );
    Ok(())
}
