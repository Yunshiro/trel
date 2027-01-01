//! Render the same semantic-tree fixtures with the native wgpu renderer and
//! with `trel-render-html`, then write a side-by-side comparison page.
//!
//! Usage:
//!   cargo run -p trel-render-wgpu --example compare --locked -- [out-dir]
//!
//! Defaults to `target/trel-wgpu-compare`. Native images are rendered at
//! scale 2.0 (Retina) and displayed at logical CSS size in `index.html`; both
//! sides are generated from the exact same semantic tree. Bundled Geist fonts
//! are copied next to the HTML files and injected with `@font-face` so the
//! HTML preview uses the same font families as the native renderer.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use trel_render_html::{render_document, RenderOptions};
use trel_render_wgpu::snapshot::{fixtures, render_fixture, verify_fixture_has_ink};
use trel_render_wgpu::{ColorScheme, WgpuTheme};

const NATIVE_SCALE: f32 = 2.0;

fn asset_fonts_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/fonts")
}

fn copy_bundled_fonts(out_dir: &Path) -> Result<Vec<String>, String> {
    let source_dir = asset_fonts_dir();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&source_dir)
        .map_err(|error| format!("read {}: {error}", source_dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf"))
        })
        .collect();
    entries.sort();
    let mut copied = Vec::new();
    for path in entries {
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("invalid font path {}", path.display()))?
            .to_string();
        let target = out_dir.join(&file_name);
        std::fs::copy(&path, &target)
            .map_err(|error| format!("copy {} -> {}: {error}", path.display(), target.display()))?;
        copied.push(file_name);
    }
    if copied.is_empty() {
        return Err(format!("no TTF fonts found in {}", source_dir.display()));
    }
    Ok(copied)
}

fn font_face_css() -> &'static str {
    r#"@font-face {
  font-family: 'Geist';
  src: url('Geist-Regular.ttf') format('truetype');
  font-weight: 400;
  font-style: normal;
  font-display: swap;
}
@font-face {
  font-family: 'Geist';
  src: url('Geist-Italic.ttf') format('truetype');
  font-weight: 400;
  font-style: italic;
  font-display: swap;
}
@font-face {
  font-family: 'Geist';
  src: url('Geist-Medium.ttf') format('truetype');
  font-weight: 500;
  font-style: normal;
  font-display: swap;
}
@font-face {
  font-family: 'Geist';
  src: url('Geist-SemiBold.ttf') format('truetype');
  font-weight: 600;
  font-style: normal;
  font-display: swap;
}
@font-face {
  font-family: 'Geist';
  src: url('Geist-Bold.ttf') format('truetype');
  font-weight: 700;
  font-style: normal;
  font-display: swap;
}
@font-face {
  font-family: 'Geist Mono';
  src: url('GeistMono-Regular.ttf') format('truetype');
  font-weight: 400;
  font-style: normal;
  font-display: swap;
}
@font-face {
  font-family: 'Geist Mono';
  src: url('GeistMono-Medium.ttf') format('truetype');
  font-weight: 500;
  font-style: normal;
  font-display: swap;
}
"#
}

fn preview_layout_css() -> &'static str {
    r#"/* Strip the preview page chrome so both sides show the same semantic tree at the same logical size. */
.topbar, .hero, .footer, .crosshair, .stage-meta { display: none !important; }
html, body { margin: 0 !important; padding: 0 !important; background: var(--bg-canvas) !important; min-height: 0 !important; overflow: hidden !important; }
.page { max-width: none !important; width: 100vw !important; height: 100vh !important; min-height: 0 !important; margin: 0 !important; border: 0 !important; display: block !important; }
.zone { border-top: 0 !important; }
.stage { padding: 0 !important; margin: 0 !important; }
.fallback { display: flex !important; flex-direction: column !important; gap: 16px !important; padding: 24px !important; margin: 0 !important; }
.trel-stack { display: flex !important; flex-direction: column !important; }
.trel-stack > * { grid-area: auto !important; }
.card { margin: 0 !important; }
"#
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

struct CompareEntry {
    fixture: String,
    width: u32,
    height: u32,
    suffix: &'static str,
    png: String,
    html: String,
}

fn render_index(entries: &[CompareEntry]) -> String {
    let mut rows = String::new();
    let mut previous_fixture: Option<&str> = None;
    for entry in entries {
        if previous_fixture != Some(entry.fixture.as_str()) {
            previous_fixture = Some(entry.fixture.as_str());
            let _ = writeln!(
                rows,
                r#"<h2 class="fixture-title">{}</h2>"#,
                escape_html(&entry.fixture)
            );
        }
        let _ = writeln!(
            rows,
            r#"<section class="compare-row" data-fixture="{}" data-scheme="{}">
  <div class="panel">
    <h3>wgpu native · {} · {}</h3>
    <p class="meta">Retina PNG rendered at scale {:.1} ({}×{} px), displayed at logical {}×{} CSS px.</p>
    <img class="frame" src="{}" width="{}" height="{}" alt="{} {} wgpu render" style="width:{}px;height:{}px">
  </div>
  <div class="panel">
    <h3>trel-render-html · {} · {}</h3>
    <p class="meta">Same semantic tree rendered to a self-contained HTML document (Geist fonts from local files).</p>
    <iframe class="frame" src="{}" width="{}" height="{}" title="{} {} HTML preview" loading="lazy" style="width:{}px;height:{}px"></iframe>
  </div>
</section>"#,
            escape_html(&entry.fixture),
            entry.suffix,
            escape_html(&entry.fixture),
            entry.suffix,
            NATIVE_SCALE,
            entry.width * 2,
            entry.height * 2,
            entry.width,
            entry.height,
            escape_html(&entry.png),
            entry.width,
            entry.height,
            escape_html(&entry.fixture),
            entry.suffix,
            entry.width,
            entry.height,
            escape_html(&entry.fixture),
            entry.suffix,
            escape_html(&entry.html),
            entry.width,
            entry.height,
            escape_html(&entry.fixture),
            entry.suffix,
            entry.width,
            entry.height,
        );
    }
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Trel same-tree comparison · wgpu vs HTML</title>
<style>
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; padding: 24px; background: #0b0b0f; color: #f4f4f5; font-family: 'Geist', system-ui, sans-serif; }}
  h1 {{ font-size: 22px; margin: 0 0 8px; }}
  .note {{ margin: 0 0 24px; color: #a1a1aa; max-width: 90ch; line-height: 1.5; }}
  .fixture-title {{ font-size: 18px; margin: 32px 0 12px; border-bottom: 1px solid #27272a; padding-bottom: 8px; }}
  .compare-row {{ display: flex; gap: 20px; align-items: flex-start; margin-bottom: 28px; overflow-x: auto; padding-bottom: 8px; }}
  .panel {{ flex: none; background: #18181b; border: 1px solid #27272a; border-radius: 10px; padding: 12px; }}
  .panel h3 {{ font-size: 14px; margin: 0 0 4px; }}
  .meta {{ font-size: 12px; color: #a1a1aa; margin: 0 0 10px; max-width: 52ch; }}
  .frame {{ display: block; border: 1px solid #3f3f46; border-radius: 8px; background: #fff; }}
</style>
</head>
<body>
<h1>Trel same-tree comparison · wgpu vs HTML</h1>
<p class="note">Every row renders both sides from the <strong>same semantic tree</strong> with the shadcn/ui Zinc theme tokens: the left image is the native wgpu backend (2× PNG rendered at scale {NATIVE_SCALE:.1} and shown at logical CSS size), and the right frame is the <code>trel-render-html</code> document for that tree. The HTML side strips preview-only chrome with an injected comparison stylesheet while using the same tree and bundled fonts; remaining differences are renderer implementation differences.</p>
{rows}</body>
</html>
"#
    )
}

fn run(out_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out_dir)
        .map_err(|error| format!("create {}: {error}", out_dir.display()))?;
    let fonts = copy_bundled_fonts(out_dir)?;
    let font_css = font_face_css();
    let fixtures = fixtures();
    let mut entries = Vec::new();
    let mut manifest = String::new();
    for fixture in &fixtures {
        for (suffix, scheme) in [("light", ColorScheme::Light), ("dark", ColorScheme::Dark)] {
            let theme = WgpuTheme::new(&trel_theme::Theme::shadcn_zinc(), scheme);
            let image = render_fixture(fixture, &theme, NATIVE_SCALE)
                .map_err(|error| format!("render {} {suffix}: {error}", fixture.name))?;
            if !verify_fixture_has_ink(&image) {
                return Err(format!(
                    "fixture {} {suffix} produced a uniform image",
                    fixture.name
                ));
            }
            let png_name = format!("{}_{}.png", fixture.name, suffix);
            let html_name = format!("{}_{}.html", fixture.name, suffix);
            image
                .save_png(out_dir.join(&png_name))
                .map_err(|error| format!("save {png_name}: {error}"))?;
            let html = render_document(
                &fixture.tree,
                &RenderOptions {
                    theme: if scheme == ColorScheme::Dark {
                        Some("dark".to_string())
                    } else {
                        None
                    },
                    theme_tokens: Some(trel_theme::Theme::shadcn_zinc()),
                    strict_props: false,
                    external_fonts: false,
                    extra_css: format!("{font_css}\n{}", preview_layout_css()),
                    ..RenderOptions::default()
                },
            );
            if !html.contains("@font-face") || !html.contains("Geist-Regular.ttf") {
                return Err(format!(
                    "HTML for {} {suffix} is missing bundled @font-face rules",
                    fixture.name
                ));
            }
            if !html.contains("data-node=") {
                return Err(format!(
                    "HTML for {} {suffix} has no semantic data-node attributes",
                    fixture.name
                ));
            }
            std::fs::write(out_dir.join(&html_name), &html)
                .map_err(|error| format!("write {html_name}: {error}"))?;
            let _ = writeln!(
                manifest,
                "fixture={} size={}x{} scheme={} scale={:.1} png={} html={}",
                fixture.name,
                fixture.size.width as u32,
                fixture.size.height as u32,
                suffix,
                NATIVE_SCALE,
                png_name,
                html_name
            );
            println!(
                "{:<20} {:<5} {:>4}x{:<4} @{}x -> {} + {}",
                fixture.name,
                suffix,
                fixture.size.width as u32,
                fixture.size.height as u32,
                NATIVE_SCALE,
                png_name,
                html_name
            );
            entries.push(CompareEntry {
                fixture: fixture.name.to_string(),
                width: fixture.size.width as u32,
                height: fixture.size.height as u32,
                suffix,
                png: png_name,
                html: html_name,
            });
        }
    }
    let _ = writeln!(manifest, "fonts={}", fonts.join(","));
    std::fs::write(out_dir.join("manifest.txt"), manifest)
        .map_err(|error| format!("write manifest.txt: {error}"))?;
    std::fs::write(out_dir.join("index.html"), render_index(&entries))
        .map_err(|error| format!("write index.html: {error}"))?;
    println!("comparison written to {}", out_dir.display());
    Ok(())
}

fn main() -> Result<(), String> {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/trel-wgpu-compare"));
    run(&out_dir)
}
