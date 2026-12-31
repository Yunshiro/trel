//! Deterministic software snapshot pipeline (fallback, not GPU frame capture).
//!
//! GPUI 0.3.0 does not expose a `PlatformHeadlessRenderer` for Windows, so the
//! mock-platform tests in this crate cannot read back a GPU-rendered frame on
//! every CI platform. Linux (`wgpu`) and macOS (`Metal`) have real headless GPU
//! capture in the feature-gated `gpu_snapshot` module (`gpu-snapshot` feature);
//! this module remains the deterministic CPU-only fallback used on Windows and for
//! font-independent regression fixtures. It provides a paint-list snapshot for
//! a representative subset of native Trel roles:
//!
//! * [`render_paint_list`] walks a [`SemanticTree`] with resolved
//!   [`RenderOptions`] theme tokens and produces an ordered list of
//!   [`PaintOp`]s using **integer geometry** and fixed, font-independent text
//!   metrics.
//! * [`PaintList::rasterize`] blends those operations into an RGBA8 buffer
//!   with 4x subpixel coverage for rounded rectangles and circles.
//! * [`SnapshotImage::encode_png`] writes a standard RGBA PNG using an
//!   in-crate zlib/deflate encoder (fixed Huffman + LZ77); no image or
//!   compression dependency is introduced.
//! * [`fixtures`], [`verify_goldens`] and [`update_goldens`] manage golden
//!   PNG files plus a SHA-256 manifest under
//!   `crates/trel-render-gpui/tests/snapshots/`.
//!
//! # What this is and is not
//!
//! This is a **software fallback snapshot**, not a capture of the GPUI scene or
//! a GPU framebuffer. It intentionally renders deterministic blocks for a
//! subset of roles (layout containers, text/headings, buttons, inputs,
//! checkboxes/radios/switches, tags/badges, progress/spinner, separators,
//! cards, lists, banners and a generic fallback) so regressions in layout
//! intent, theme token wiring and palette output show up as byte-stable PNG
//! diffs in headless CI.
//!
//! Text is rendered with a built-in 5x7 dot-matrix font for ASCII (lowercase is
//! mapped to uppercase) and deterministic 7x7 block patterns for non-ASCII
//! scalars; metrics are fixed (`6px` advance per ASCII glyph at scale 1, `8px`
//! per CJK scalar) and do not use GPUI text shaping, fallback fonts, platform
//! font metrics, anti-aliased glyph rasterization, or real line-breaking.
//! Shadows, gradients, inline SVG paths, virtual scrolling and animations are
//! not part of the software snapshot path. Keep real GPUI mock-platform tests
//! for interaction/layout correctness and treat these PNGs as deterministic
//! visual regression fixtures for the software fallback renderer.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use trel_core::{Node, Role, SemanticTree};
use trel_theme::Theme;

use crate::theme::{Color, ColorScheme, ResolvedTheme};
use crate::view::RenderOptions;

/// Directory (relative to the crate manifest) holding golden PNGs and the
/// SHA-256 manifest.
pub const GOLDEN_DIR: &str = "tests/snapshots";

/// Name of the manifest file inside [`golden_dir`].
pub const MANIFEST_FILE: &str = "manifest.txt";

/// Straight RGBA8 color used by the software snapshot pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl SnapshotColor {
    pub const TRANSPARENT: SnapshotColor = SnapshotColor {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Quantizes a resolved theme color to RGBA8.
    pub fn from_theme(color: Color) -> Self {
        let quantize = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self {
            r: quantize(color.r),
            g: quantize(color.g),
            b: quantize(color.b),
            a: quantize(color.a),
        }
    }
}

/// Integer rectangle in logical snapshot pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.height
    }

    pub fn inset(self, amount: i32) -> Self {
        Self {
            x: self.x + amount,
            y: self.y + amount,
            width: (self.width - amount * 2).max(0),
            height: (self.height - amount * 2).max(0),
        }
    }
}

/// One paint-list operation. All coordinates are integer logical pixels, and
/// every operation is clipped to the snapshot viewport during rasterization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaintOp {
    /// Filled rounded rectangle (`radius == 0` is a plain rectangle).
    FillRoundedRect {
        rect: Rect,
        radius: i32,
        color: SnapshotColor,
    },
    /// Outlined rounded rectangle with an integer stroke width.
    StrokeRoundedRect {
        rect: Rect,
        radius: i32,
        width: i32,
        color: SnapshotColor,
    },
    /// Filled circle.
    FillCircle {
        center_x: i32,
        center_y: i32,
        radius: i32,
        color: SnapshotColor,
    },
    /// Outlined circle.
    StrokeCircle {
        center_x: i32,
        center_y: i32,
        radius: i32,
        width: i32,
        color: SnapshotColor,
    },
    /// Dot-matrix/text-block run. `scale` is 1 (body) or 2 (heading).
    Text {
        x: i32,
        y: i32,
        text: String,
        scale: i32,
        color: SnapshotColor,
    },
}

/// Ordered software snapshot paint list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaintList {
    pub width: u32,
    pub height: u32,
    ops: Vec<PaintOp>,
}

impl PaintList {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            ops: Vec::new(),
        }
    }

    pub fn ops(&self) -> &[PaintOp] {
        &self.ops
    }

    pub fn push(&mut self, op: PaintOp) {
        self.ops.push(op);
    }

    /// Rasterizes the paint list into an opaque RGBA8 image.
    pub fn rasterize(&self) -> SnapshotImage {
        let mut image =
            SnapshotImage::filled(self.width, self.height, SnapshotColor::rgba(0, 0, 0, 255));
        for op in &self.ops {
            image.apply(op);
        }
        image
    }
}

/// Deterministic RGBA8 software snapshot image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl SnapshotImage {
    pub fn filled(width: u32, height: u32, color: SnapshotColor) -> Self {
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for _ in 0..(width as usize * height as usize) {
            pixels.extend_from_slice(&[color.r, color.g, color.b, color.a]);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Raw row-major RGBA8 bytes (`width * height * 4`).
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = ((y as usize) * (self.width as usize) + x as usize) * 4;
        Some([
            self.pixels[index],
            self.pixels[index + 1],
            self.pixels[index + 2],
            self.pixels[index + 3],
        ])
    }

    /// Encodes this image as a PNG using the in-crate deterministic encoder.
    pub fn encode_png(&self) -> Vec<u8> {
        encode_png(self.width, self.height, &self.pixels)
    }

    /// SHA-256 of the encoded PNG bytes.
    pub fn png_sha256(&self) -> String {
        sha256_hex(&self.encode_png())
    }

    fn apply(&mut self, op: &PaintOp) {
        match op {
            PaintOp::FillRoundedRect {
                rect,
                radius,
                color,
            } => self.paint_rounded_rect(*rect, *radius, *color, None),
            PaintOp::StrokeRoundedRect {
                rect,
                radius,
                width,
                color,
            } => self.paint_rounded_rect(*rect, *radius, *color, Some(*width)),
            PaintOp::FillCircle {
                center_x,
                center_y,
                radius,
                color,
            } => self.paint_circle(*center_x, *center_y, *radius, *color, None, true),
            PaintOp::StrokeCircle {
                center_x,
                center_y,
                radius,
                width,
                color,
            } => self.paint_circle(*center_x, *center_y, *radius, *color, Some(*width), false),
            PaintOp::Text {
                x,
                y,
                text,
                scale,
                color,
            } => self.paint_text(*x, *y, text, (*scale).max(1), *color),
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: SnapshotColor, coverage: u8) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let source_alpha = (u32::from(color.a) * u32::from(coverage) + 127) / 255;
        if source_alpha == 0 {
            return;
        }
        let inverse = 255 - source_alpha;
        let index = ((y as usize) * (self.width as usize) + x as usize) * 4;
        let blend = |src: u8, dst: u8| -> u8 {
            ((u32::from(src) * source_alpha + u32::from(dst) * inverse + 127) / 255) as u8
        };
        self.pixels[index] = blend(color.r, self.pixels[index]);
        self.pixels[index + 1] = blend(color.g, self.pixels[index + 1]);
        self.pixels[index + 2] = blend(color.b, self.pixels[index + 2]);
        self.pixels[index + 3] = blend(color.a, self.pixels[index + 3]);
    }

    fn paint_rounded_rect(
        &mut self,
        rect: Rect,
        radius: i32,
        color: SnapshotColor,
        stroke_width: Option<i32>,
    ) {
        if rect.width <= 0 || rect.height <= 0 {
            return;
        }
        let radius = radius.clamp(0, rect.width.min(rect.height) / 2);
        let inner = stroke_width.map(|width| {
            let inner_rect = rect.inset(width);
            let inner_radius =
                (radius - width).clamp(0, inner_rect.width.min(inner_rect.height) / 2);
            (inner_rect, inner_radius)
        });
        let x0 = rect.x.max(0);
        let y0 = rect.y.max(0);
        let x1 = rect.right().min(self.width as i32);
        let y1 = rect.bottom().min(self.height as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                let coverage = if radius == 0 && inner.is_none() {
                    255
                } else {
                    let mut samples = 0u32;
                    for (sx, sy) in [(1, 1), (3, 1), (1, 3), (3, 3)] {
                        let px = x * 4 + sx;
                        let py = y * 4 + sy;
                        if !inside_rounded(rect, radius, px, py) {
                            continue;
                        }
                        if let Some((inner_rect, inner_radius)) = inner {
                            if inside_rounded(inner_rect, inner_radius, px, py) {
                                continue;
                            }
                        }
                        samples += 1;
                    }
                    (samples * 255 / 4) as u8
                };
                if coverage > 0 {
                    self.blend(x, y, color, coverage);
                }
            }
        }
    }

    fn paint_circle(
        &mut self,
        center_x: i32,
        center_y: i32,
        radius: i32,
        color: SnapshotColor,
        stroke_width: Option<i32>,
        filled: bool,
    ) {
        if radius <= 0 {
            return;
        }
        let x0 = (center_x - radius).max(0);
        let y0 = (center_y - radius).max(0);
        let x1 = (center_x + radius + 1).min(self.width as i32);
        let y1 = (center_y + radius + 1).min(self.height as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                let mut samples = 0u32;
                for (sx, sy) in [(1, 1), (3, 1), (1, 3), (3, 3)] {
                    let px = x * 4 + sx;
                    let py = y * 4 + sy;
                    let dx = i64::from(px - center_x * 4);
                    let dy = i64::from(py - center_y * 4);
                    let outer = i64::from(radius * 4);
                    if dx * dx + dy * dy > outer * outer {
                        continue;
                    }
                    if !filled {
                        let width = stroke_width.unwrap_or(1).max(1);
                        let inner = i64::from((radius - width).max(0) * 4);
                        if dx * dx + dy * dy <= inner * inner {
                            continue;
                        }
                    }
                    samples += 1;
                }
                if samples > 0 {
                    self.blend(x, y, color, (samples * 255 / 4) as u8);
                }
            }
        }
    }

    fn paint_text(&mut self, x: i32, y: i32, text: &str, scale: i32, color: SnapshotColor) {
        let mut cursor = x;
        let scale = scale.max(1);
        for ch in text.chars() {
            if ch == ' ' || ch == '\t' {
                cursor += advance(ch, scale);
                continue;
            }
            if ch.is_ascii() {
                let rows = glyph_rows(ch);
                for (row_index, bits) in rows.iter().enumerate() {
                    for col in 0..GLYPH_W {
                        if bits & (1 << (4 - col)) == 0 {
                            continue;
                        }
                        let px = cursor + col * scale;
                        let py = y + (row_index as i32) * scale;
                        for oy in 0..scale {
                            for ox in 0..scale {
                                self.blend(px + ox, py + oy, color, 255);
                            }
                        }
                    }
                }
                cursor += advance(ch, scale);
            } else {
                // Deterministic font-independent block glyph for CJK and other
                // non-ASCII scalars: a 7x7 cell with a border and a pattern
                // derived from the scalar value.
                let code = ch as u32;
                for gy in 0..7 {
                    for gx in 0..7 {
                        let border = gx == 0 || gy == 0 || gx == 6 || gy == 6;
                        let inner = (2..=4).contains(&gx) && (2..=4).contains(&gy);
                        let bit = ((code.rotate_left((gx + gy * 7) as u32 % 31)) >> (gx % 7)) & 1;
                        let on = border || (inner && bit == 1) || (gx == 1 && gy == 1);
                        if !on {
                            continue;
                        }
                        let px = cursor + gx * scale;
                        let py = y + gy * scale;
                        for oy in 0..scale {
                            for ox in 0..scale {
                                self.blend(px + ox, py + oy, color, 255);
                            }
                        }
                    }
                }
                cursor += advance(ch, scale);
            }
        }
    }
}

fn inside_rounded(rect: Rect, radius: i32, px: i32, py: i32) -> bool {
    if rect.width <= 0 || rect.height <= 0 {
        return false;
    }
    let left = rect.x * 4;
    let top = rect.y * 4;
    let right = rect.right() * 4;
    let bottom = rect.bottom() * 4;
    if px < left || py < top || px >= right || py >= bottom {
        return false;
    }
    if radius <= 0 {
        return true;
    }
    let r = radius * 4;
    let corner_x = if px < left + r {
        Some(left + r)
    } else if px >= right - r {
        Some(right - r - 1)
    } else {
        None
    };
    let corner_y = if py < top + r {
        Some(top + r)
    } else if py >= bottom - r {
        Some(bottom - r - 1)
    } else {
        None
    };
    match (corner_x, corner_y) {
        (Some(cx), Some(cy)) => {
            let dx = i64::from(px - cx);
            let dy = i64::from(py - cy);
            dx * dx + dy * dy <= i64::from(r) * i64::from(r)
        }
        _ => true,
    }
}

// ---- Paint list construction from a semantic tree -----------------------------------------

/// Resolved, quantized snapshot palette and integer metrics derived from the
/// native theme and `RenderOptions`.
#[derive(Clone, Copy)]
struct Palette {
    canvas: SnapshotColor,
    subtle: SnapshotColor,
    hover: SnapshotColor,
    ink: SnapshotColor,
    ink_secondary: SnapshotColor,
    ink_muted: SnapshotColor,
    hairline: SnapshotColor,
    strong: SnapshotColor,
    btn_bg: SnapshotColor,
    btn_ink: SnapshotColor,
    accent_dot: SnapshotColor,
    accent_soft: SnapshotColor,
    focus_ring: SnapshotColor,
}

impl Palette {
    fn new(theme: &ResolvedTheme) -> Self {
        let c = &theme.colors;
        Self {
            canvas: SnapshotColor::from_theme(c.canvas),
            subtle: SnapshotColor::from_theme(c.subtle),
            hover: SnapshotColor::from_theme(c.hover),
            ink: SnapshotColor::from_theme(c.ink),
            ink_secondary: SnapshotColor::from_theme(c.ink_secondary),
            ink_muted: SnapshotColor::from_theme(c.ink_muted),
            hairline: SnapshotColor::from_theme(c.hairline),
            strong: SnapshotColor::from_theme(c.strong),
            btn_bg: SnapshotColor::from_theme(c.btn_bg),
            btn_ink: SnapshotColor::from_theme(c.btn_ink),
            accent_dot: SnapshotColor::from_theme(c.accent_dot),
            accent_soft: SnapshotColor::from_theme(c.accent_soft),
            focus_ring: SnapshotColor::from_theme(c.focus_ring),
        }
    }
}

fn alpha(color: SnapshotColor, alpha: u8) -> SnapshotColor {
    SnapshotColor { a: alpha, ..color }
}

fn node_description(node: &Node) -> &str {
    node.description.as_deref().unwrap_or("")
}

/// Resolves an explicit pixel/percent width on a node for the deterministic
/// horizontal layout pass. Theme-token dimensions stay intrinsic because the
/// snapshot painter does not run the full style resolver.
fn explicit_px_width(node: &Node, available: i32) -> Option<i32> {
    match node.style.as_ref()?.width.as_ref()? {
        trel_core::Dimension::Px(value) => Some(value.round() as i32),
        trel_core::Dimension::Percent(percent) => {
            Some((available as f32 * percent / 100.0).round() as i32)
        }
        trel_core::Dimension::Token(_) => None,
    }
}

fn mix(a: SnapshotColor, b: SnapshotColor, b_weight: u8) -> SnapshotColor {
    let bw = u32::from(b_weight);
    let aw = 255 - bw;
    let channel = |x: u8, y: u8| ((u32::from(x) * aw + u32::from(y) * bw + 127) / 255) as u8;
    SnapshotColor {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: channel(a.a, b.a),
    }
}

/// Metrics with integer geometry only, derived from resolved theme tokens.
#[derive(Clone, Copy)]
struct Metrics {
    space_xs: i32,
    space_sm: i32,
    space_md: i32,
    radius_sm: i32,
    radius_md: i32,
    radius_lg: i32,
}

impl Metrics {
    fn new(theme: &ResolvedTheme) -> Self {
        let px = |value: f32| value.round().max(0.0) as i32;
        Self {
            space_xs: px(theme.spacing.xs).clamp(2, 16),
            space_sm: px(theme.spacing.sm).clamp(4, 24),
            space_md: px(theme.spacing.md).clamp(6, 32),
            radius_sm: px(theme.radii.sm).clamp(0, 64),
            radius_md: px(theme.radii.md).clamp(0, 64),
            radius_lg: px(theme.radii.lg).clamp(0, 64),
        }
    }
}

const GLYPH_W: i32 = 5;
const GLYPH_H: i32 = 7;
const CJK_GLYPH: i32 = 7;

fn advance(ch: char, scale: i32) -> i32 {
    if ch.is_ascii() {
        6 * scale
    } else {
        (CJK_GLYPH + 1) * scale
    }
}

fn text_width(text: &str, scale: i32) -> i32 {
    text.chars().map(|ch| advance(ch, scale)).sum()
}

fn line_height(scale: i32) -> i32 {
    GLYPH_H * scale + 4
}

fn wrapped_lines(text: &str, max_width: i32, scale: i32) -> Vec<String> {
    let max_width = max_width.max(advance('M', scale));
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut width = 0;
        for ch in paragraph.chars() {
            let ch_advance = advance(ch, scale);
            if width + ch_advance > max_width && !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                width = 0;
                if ch == ' ' {
                    continue;
                }
            }
            current.push(ch);
            width += ch_advance;
        }
        lines.push(current);
    }
    lines
}

/// Returns the resolved snapshot dimensions in logical pixels (clamped to
/// `1..=2048`). Snapshot rendering uses 1 logical pixel = 1 image pixel.
pub fn snapshot_dimensions(options: &RenderOptions) -> (u32, u32) {
    let width = options.width.round().clamp(1.0, 2048.0) as u32;
    let height = options.height.round().clamp(1.0, 2048.0) as u32;
    (width, height)
}

/// Builds a deterministic paint list for the software fallback renderer.
pub fn render_paint_list(tree: &SemanticTree, options: &RenderOptions) -> PaintList {
    let theme = options.resolved_theme();
    let palette = Palette::new(&theme);
    let metrics = Metrics::new(&theme);
    let (width, height) = snapshot_dimensions(options);
    let mut list = PaintList::new(width, height);
    list.push(PaintOp::FillRoundedRect {
        rect: Rect::new(0, 0, width as i32, height as i32),
        radius: 0,
        color: palette.canvas,
    });
    let mut painter = Painter {
        palette,
        metrics,
        list: &mut list,
        viewport_height: height as i32,
    };
    let root_rect = Rect::new(0, 0, width as i32, height as i32);
    painter.paint_node(&tree.root, root_rect);
    list
}

/// Renders a semantic tree to a deterministic RGBA software snapshot.
pub fn render_snapshot(tree: &SemanticTree, options: &RenderOptions) -> SnapshotImage {
    render_paint_list(tree, options).rasterize()
}

struct Painter<'a> {
    palette: Palette,
    metrics: Metrics,
    list: &'a mut PaintList,
    viewport_height: i32,
}

impl<'a> Painter<'a> {
    fn push(&mut self, op: PaintOp) {
        self.list.push(op);
    }

    fn fill_rect(&mut self, rect: Rect, radius: i32, color: SnapshotColor) {
        if rect.width > 0 && rect.height > 0 {
            self.push(PaintOp::FillRoundedRect {
                rect,
                radius,
                color,
            });
        }
    }

    fn stroke_rect(&mut self, rect: Rect, radius: i32, width: i32, color: SnapshotColor) {
        if rect.width > 0 && rect.height > 0 && width > 0 {
            self.push(PaintOp::StrokeRoundedRect {
                rect,
                radius,
                width,
                color,
            });
        }
    }

    fn text(&mut self, x: i32, y: i32, text: &str, scale: i32, color: SnapshotColor) {
        if !text.is_empty() {
            self.push(PaintOp::Text {
                x,
                y,
                text: text.to_string(),
                scale,
                color,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_block(
        &mut self,
        x: i32,
        y: i32,
        max_width: i32,
        text: &str,
        scale: i32,
        color: SnapshotColor,
        max_lines: usize,
    ) -> i32 {
        let lines = wrapped_lines(text, max_width, scale);
        let line_h = line_height(scale);
        let mut painted = 0;
        for line in lines.into_iter().take(max_lines) {
            if !line.is_empty() {
                self.text(x, y + painted * line_h, &line, scale, color);
            }
            painted += 1;
        }
        painted * line_h
    }

    fn text_color(&self, node: &Node, default: SnapshotColor) -> SnapshotColor {
        if !node.state.enabled {
            return alpha(mix(default, self.palette.canvas, 140), 255);
        }
        default
    }

    fn node_fill(&self, node: &Node, base: SnapshotColor) -> SnapshotColor {
        if !node.state.enabled {
            return mix(base, self.palette.canvas, 140);
        }
        if node.state.pressed {
            return mix(base, self.palette.ink, 30);
        }
        if node.state.hovered {
            return mix(base, self.palette.hover, 80);
        }
        base
    }

    fn border_color(&self, node: &Node, default: SnapshotColor) -> SnapshotColor {
        if node.state.invalid.is_some() || node.state.focused {
            self.palette.accent_dot
        } else if !node.state.enabled {
            alpha(default, 110)
        } else {
            default
        }
    }

    fn measure(&self, node: &Node, available_width: i32) -> (i32, i32) {
        let available = available_width.max(1);
        let m = self.metrics;
        match node.role {
            Role::Scaffold => {
                let gap = m.space_sm;
                let mut height = 0;
                let mut first = true;
                for child in &node.children {
                    let (_, child_h) = self.measure(child, available);
                    if !first {
                        height += gap;
                    }
                    height += child_h;
                    first = false;
                }
                (available, height)
            }
            Role::Window | Role::Screen => {
                let pad = m.space_md;
                let inner = (available - pad * 2).max(1);
                let mut height = pad * 2;
                let mut first = true;
                for child in &node.children {
                    let (_, child_h) = self.measure(child, inner);
                    if !first {
                        height += m.space_sm;
                    }
                    height += child_h;
                    first = false;
                }
                (available, height)
            }
            Role::Stack | Role::Form | Role::List => {
                let pad = if matches!(node.role, Role::List) {
                    m.space_xs
                } else {
                    m.space_md
                };
                let inner = (available - pad * 2).max(1);
                let gap = m.space_sm;
                let mut height = pad * 2;
                let mut first = true;
                for child in &node.children {
                    let (_, child_h) = self.measure(child, inner);
                    if !first {
                        height += gap;
                    }
                    height += child_h;
                    first = false;
                }
                if node.children.is_empty() {
                    height += line_height(1);
                }
                (available, height)
            }
            Role::Row | Role::Toolbar | Role::Wrap => {
                let pad_x = if matches!(node.role, Role::Toolbar) {
                    m.space_md
                } else {
                    0
                };
                let pad_y = if matches!(node.role, Role::Toolbar) {
                    m.space_sm
                } else {
                    0
                };
                let gap = m.space_sm;
                let inner = (available - pad_x * 2).max(1);
                let mut x = 0;
                let mut max_h = line_height(1);
                let mut rows = 1;
                let mut row_h = 0;
                for child in &node.children {
                    let remaining = (inner - x).max(1);
                    let (measured_w, child_h) = self.measure(child, remaining);
                    let child_w = explicit_px_width(child, remaining)
                        .map(|width| width.clamp(1, remaining))
                        .unwrap_or(measured_w);
                    if matches!(node.role, Role::Wrap) && x > 0 && x + child_w > inner {
                        rows += 1;
                        row_h = row_h.max(child_h);
                        x = 0;
                    }
                    x += child_w + gap;
                    max_h = max_h.max(child_h);
                }
                let height = if matches!(node.role, Role::Wrap) && rows > 1 {
                    max_h * rows + m.space_xs * (rows - 1) + pad_y * 2
                } else {
                    max_h + pad_y * 2
                };
                (available, height)
            }
            Role::Grid => {
                let gap = m.space_sm;
                let cols = 2;
                let inner = (available - m.space_md * 2).max(1);
                let cell_w = ((inner - gap * (cols - 1)) / cols).max(1);
                let mut rows = 0;
                let mut row_h = 0;
                for (index, child) in node.children.iter().enumerate() {
                    if index % cols as usize == 0 && index > 0 {
                        rows += row_h + gap;
                        row_h = 0;
                    }
                    let (_, child_h) = self.measure(child, cell_w);
                    row_h = row_h.max(child_h);
                }
                let height = m.space_md * 2
                    + if node.children.is_empty() {
                        0
                    } else {
                        rows + row_h
                    };
                (available, height)
            }
            Role::Card | Role::FormField => {
                let pad = m.space_md;
                let inner = (available - pad * 2).max(1);
                let mut height = pad * 2;
                if node.role == Role::FormField {
                    height += line_height(1) + m.space_xs;
                } else {
                    let label_h = if node.label.is_empty() {
                        0
                    } else {
                        line_height(2) + m.space_xs
                    };
                    height += label_h;
                }
                let mut first = true;
                for child in &node.children {
                    let (_, child_h) = self.measure(child, inner);
                    if !first {
                        height += m.space_sm;
                    }
                    height += child_h;
                    first = false;
                }
                (available, height)
            }
            Role::Padding => {
                let pad = m.space_sm;
                let inner = (available - pad * 2).max(1);
                let mut height = pad * 2;
                for child in &node.children {
                    height += self.measure(child, inner).1;
                }
                (available, height)
            }
            Role::Scroll => {
                let pad = m.space_xs;
                let inner = (available - pad * 2).max(1);
                let mut height = pad * 2;
                for child in &node.children {
                    height += self.measure(child, inner).1;
                }
                (
                    available,
                    height.min(self.viewport_height).max(line_height(1)),
                )
            }
            Role::Heading => {
                let scale = 2;
                let lines = wrapped_lines(&node.label, available, scale);
                let max_lines = 2;
                (
                    available.min(text_width(&node.label, scale).max(1)),
                    (lines.len().min(max_lines) as i32) * line_height(scale),
                )
            }
            Role::Text | Role::Status | Role::Banner => {
                let body = match node.role {
                    Role::Text | Role::Status => node.label.clone(),
                    _ => match node.value.as_deref().filter(|value| !value.is_empty()) {
                        Some(value) => format!("{}: {}", node.label, value),
                        None => node.label.clone(),
                    },
                };
                let scale = 1;
                let lines = wrapped_lines(&body, available, scale);
                (
                    available.min(text_width(&body, scale).max(1)),
                    lines.len() as i32 * line_height(scale),
                )
            }
            Role::Button | Role::IconButton => {
                let label = node.label.clone();
                let width = (text_width(&label, 1) + m.space_md * 2).clamp(56, available);
                (width, 28)
            }
            Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::Combobox
            | Role::DatePicker
            | Role::TimePicker
            | Role::MultiSelect
            | Role::SegmentedButton => {
                let height = if node.role == Role::Textarea { 52 } else { 28 };
                (available, height)
            }
            Role::Checkbox | Role::Radio | Role::Switch => {
                let width = (text_width(&node.label, 1) + m.space_md + 34).clamp(24, available);
                (width, 22)
            }
            Role::Tag | Role::Badge => {
                let width = (text_width(&node.label, 1) + m.space_md * 2).clamp(28, available);
                (width, 22)
            }
            Role::Avatar => {
                let size = 36.min(available);
                (size, size)
            }
            Role::Progress => {
                let circular = node_description(node).contains("circular");
                if circular {
                    (36.min(available), 36)
                } else {
                    (available, 18)
                }
            }
            Role::Spinner => (18.min(available), 18),
            Role::Skeleton => (available, 14),
            Role::Image => (available, 56),
            Role::Icon => (18.min(available), 18),
            Role::Separator => (available, 9),
            Role::Spacer => (available, m.space_sm),
            Role::Slider => (available, 24),
            Role::Pagination => (available, 28),
            Role::TabList => {
                let mut width = 0;
                let gap = m.space_xs;
                for child in &node.children {
                    let (child_w, _) = self.measure(child, available);
                    width += child_w + gap;
                }
                (width.clamp(1, available), 32)
            }
            Role::Tab => {
                let width = (text_width(&node.label, 1) + m.space_md * 2).clamp(48, available);
                (width, 30)
            }
            Role::TabPanel => {
                let pad = m.space_md;
                let inner = (available - pad * 2).max(1);
                let mut height = pad * 2;
                for child in &node.children {
                    height += self.measure(child, inner).1;
                }
                (available, height.max(line_height(1) + pad * 2))
            }
            Role::ListItem => {
                let pad = m.space_sm;
                let inner = (available - pad * 2).max(1);
                let mut height = (line_height(1) + pad * 2).max(28);
                if !node.children.is_empty() {
                    for child in &node.children {
                        height += self.measure(child, inner).1;
                    }
                }
                (available, height)
            }
            Role::Dialog
            | Role::ConfirmDialog
            | Role::Drawer
            | Role::BottomSheet
            | Role::CommandPalette
            | Role::Toast
            | Role::Tooltip
            | Role::PopupMenu
            | Role::ContextMenu
            | Role::Popover
            | Role::HoverCard
            | Role::Empty
            | Role::RichText
            | Role::CodeViewer
            | Role::Table
            | Role::ColumnHeader
            | Role::Cell => {
                let pad = m.space_md;
                let inner = (available - pad * 2).max(1);
                let mut height = pad * 2 + line_height(1);
                for child in &node.children {
                    height += self.measure(child, inner).1;
                }
                (available, height.min(available.max(40) * 4))
            }
            _ => {
                let pad = m.space_md;
                let inner = (available - pad * 2).max(1);
                let mut height = pad * 2 + line_height(1) * 2;
                for child in &node.children {
                    height += self.measure(child, inner).1;
                }
                (available, height)
            }
        }
    }

    fn paint_node(&mut self, node: &Node, rect: Rect) {
        let m = self.metrics;
        match node.role {
            Role::Scaffold => {
                self.paint_vertical_children(node, rect, 0, m.space_sm);
            }
            Role::Window => {
                self.fill_rect(rect, 0, self.palette.canvas);
                self.paint_vertical_children(node, rect, m.space_md, m.space_sm);
            }
            Role::Screen => {
                self.paint_vertical_children(node, rect, m.space_md, m.space_sm);
            }
            Role::Stack | Role::Form | Role::List => {
                let pad = if node.role == Role::List {
                    m.space_xs
                } else {
                    m.space_md
                };
                if node.role == Role::List {
                    self.fill_rect(rect, m.radius_md, self.palette.subtle);
                    self.stroke_rect(rect, m.radius_md, 1, self.palette.hairline);
                }
                self.paint_vertical_children(node, rect, pad, m.space_sm);
            }
            Role::Padding => {
                self.paint_vertical_children(node, rect, m.space_sm, 0);
            }
            Role::Scroll => {
                self.stroke_rect(rect, m.radius_sm, 1, self.palette.hairline);
                self.paint_vertical_children(node, rect, m.space_xs, 0);
            }
            Role::Row | Role::Toolbar | Role::Wrap => {
                let pad_x = if node.role == Role::Toolbar {
                    m.space_md
                } else {
                    0
                };
                let pad_y = if node.role == Role::Toolbar {
                    m.space_sm
                } else {
                    0
                };
                if node.role == Role::Toolbar {
                    self.fill_rect(rect, m.radius_md, self.palette.subtle);
                    self.stroke_rect(rect, m.radius_md, 1, self.palette.hairline);
                }
                let inner = Rect::new(
                    rect.x + pad_x,
                    rect.y + pad_y,
                    (rect.width - pad_x * 2).max(1),
                    (rect.height - pad_y * 2).max(1),
                );
                let gap = m.space_sm;
                let mut cursor_x = inner.x;
                let mut cursor_y = inner.y;
                let mut row_h = 0;
                for child in &node.children {
                    let remaining = (inner.right() - cursor_x).max(1);
                    let (measured_w, child_h) = self.measure(child, remaining);
                    let child_w = explicit_px_width(child, remaining)
                        .map(|width| width.clamp(1, remaining))
                        .unwrap_or(measured_w);
                    if matches!(node.role, Role::Wrap)
                        && cursor_x > inner.x
                        && cursor_x + child_w > inner.right()
                    {
                        cursor_x = inner.x;
                        cursor_y += row_h + m.space_xs;
                        row_h = 0;
                    }
                    let child_rect = Rect::new(cursor_x, cursor_y, child_w, child_h);
                    self.paint_node(child, child_rect);
                    cursor_x += child_w + gap;
                    row_h = row_h.max(child_h);
                }
            }
            Role::Grid => {
                let gap = m.space_sm;
                let cols = 2;
                let inner = Rect::new(
                    rect.x + m.space_md,
                    rect.y + m.space_md,
                    (rect.width - m.space_md * 2).max(1),
                    (rect.height - m.space_md * 2).max(1),
                );
                let cell_w = ((inner.width - gap * (cols - 1)) / cols).max(1);
                let mut y = inner.y;
                let mut row_h = 0;
                for (index, child) in node.children.iter().enumerate() {
                    let col = index % cols as usize;
                    if col == 0 && index > 0 {
                        y += row_h + gap;
                        row_h = 0;
                    }
                    let (_, child_h) = self.measure(child, cell_w);
                    let x = inner.x + (col as i32) * (cell_w + gap);
                    self.paint_node(child, Rect::new(x, y, cell_w, child_h));
                    row_h = row_h.max(child_h);
                }
            }
            Role::Card => {
                let fill = self.node_fill(node, self.palette.canvas);
                self.fill_rect(rect, m.radius_lg, fill);
                self.stroke_rect(rect, m.radius_lg, 1, self.palette.hairline);
                if node.state.selected || node.state.drop_target {
                    self.stroke_rect(rect, m.radius_lg, 2, self.palette.accent_dot);
                }
                let inner = rect.inset(m.space_md);
                let mut y = inner.y;
                if !node.label.is_empty() {
                    let h = self.text_block(
                        inner.x,
                        y,
                        inner.width,
                        &node.label,
                        2,
                        self.text_color(node, self.palette.ink),
                        1,
                    );
                    y += h + m.space_xs;
                }
                let mut first = true;
                for child in &node.children {
                    let (_, child_h) = self.measure(child, inner.width);
                    if !first {
                        y += m.space_sm;
                    }
                    self.paint_node(child, Rect::new(inner.x, y, inner.width, child_h));
                    y += child_h;
                    first = false;
                }
            }
            Role::FormField => {
                self.fill_rect(rect, m.radius_md, self.palette.canvas);
                self.stroke_rect(
                    rect,
                    m.radius_md,
                    1,
                    self.border_color(node, self.palette.hairline),
                );
                let inner = rect.inset(m.space_md);
                let mut y = inner.y;
                let label = if node.label.is_empty() {
                    node.role.as_str().to_string()
                } else if node.state.required {
                    format!("{} *", node.label)
                } else {
                    node.label.clone()
                };
                y += self.text_block(
                    inner.x,
                    y,
                    inner.width,
                    &label,
                    1,
                    self.palette.ink_secondary,
                    1,
                ) + m.space_xs;
                if let Some(invalid) = &node.state.invalid {
                    y += self.text_block(
                        inner.x,
                        y,
                        inner.width,
                        invalid,
                        1,
                        self.palette.accent_dot,
                        1,
                    ) + m.space_xs;
                } else if !node_description(node).is_empty() {
                    y += self.text_block(
                        inner.x,
                        y,
                        inner.width,
                        node_description(node),
                        1,
                        self.palette.ink_muted,
                        1,
                    ) + m.space_xs;
                }
                let mut first = true;
                for child in &node.children {
                    let (_, child_h) = self.measure(child, inner.width);
                    if !first {
                        y += m.space_sm;
                    }
                    self.paint_node(child, Rect::new(inner.x, y, inner.width, child_h));
                    y += child_h;
                    first = false;
                }
            }
            Role::Heading => {
                let scale = 2;
                let lines = wrapped_lines(&node.label, rect.width.max(1), scale);
                let color = self.text_color(node, self.palette.ink);
                for (index, line) in lines.into_iter().take(2).enumerate() {
                    self.text(
                        rect.x,
                        rect.y + index as i32 * line_height(scale),
                        &line,
                        scale,
                        color,
                    );
                }
            }
            Role::Text => {
                let color = self.text_color(node, self.palette.ink_secondary);
                self.text_block(rect.x, rect.y, rect.width.max(1), &node.label, 1, color, 4);
            }
            Role::Status => {
                self.push(PaintOp::FillCircle {
                    center_x: rect.x + 4,
                    center_y: rect.y + 5,
                    radius: 3,
                    color: if node.state.busy {
                        self.palette.ink_muted
                    } else {
                        self.palette.accent_dot
                    },
                });
                self.text_block(
                    rect.x + 12,
                    rect.y,
                    (rect.width - 12).max(1),
                    &node.label,
                    1,
                    self.text_color(node, self.palette.ink_secondary),
                    2,
                );
            }
            Role::Banner => {
                let fill = if node_description(node).contains("inverse") {
                    self.palette.btn_bg
                } else {
                    self.palette.subtle
                };
                let ink = if node_description(node).contains("inverse") {
                    self.palette.btn_ink
                } else {
                    self.palette.ink
                };
                self.fill_rect(rect, m.radius_md, fill);
                self.fill_rect(
                    Rect::new(rect.x, rect.y, 3, rect.height),
                    0,
                    self.palette.accent_dot,
                );
                let inner = rect.inset(m.space_sm);
                let title = if node.label.is_empty() {
                    node.role.as_str().to_string()
                } else {
                    node.label.clone()
                };
                self.text_block(
                    inner.x + 4,
                    inner.y,
                    (inner.width - 4).max(1),
                    &title,
                    1,
                    ink,
                    1,
                );
                if let Some(body) = node.value.as_deref().filter(|value| !value.is_empty()) {
                    self.text_block(
                        inner.x + 4,
                        inner.y + line_height(1) + 2,
                        (inner.width - 4).max(1),
                        body,
                        1,
                        ink,
                        2,
                    );
                }
            }
            Role::Button | Role::IconButton => {
                let primary = node_description(node).contains("primary");
                let ghost = node_description(node).contains("ghost");
                let (bg, fg, radius) = if primary {
                    (self.palette.btn_bg, self.palette.btn_ink, m.radius_md)
                } else if ghost {
                    (self.palette.subtle, self.palette.ink, m.radius_md)
                } else {
                    (self.palette.canvas, self.palette.ink, m.radius_md)
                };
                let bg = self.node_fill(node, bg);
                self.fill_rect(rect, radius, bg);
                self.stroke_rect(
                    rect,
                    radius,
                    1,
                    if primary || ghost {
                        alpha(self.palette.hairline, 160)
                    } else {
                        self.border_color(node, self.palette.strong)
                    },
                );
                if node.state.focused {
                    self.stroke_rect(rect, radius, 1, self.palette.focus_ring);
                }
                let label = if node.role == Role::IconButton {
                    let icon = node.value.as_deref().unwrap_or(&node.label);
                    icon.chars().take(1).collect::<String>().to_uppercase()
                } else {
                    node.label.clone()
                };
                let label_w = text_width(&label, 1);
                let tx = rect.x + ((rect.width - label_w) / 2).max(m.space_xs);
                let ty = rect.y + (rect.height - GLYPH_H).max(0) / 2;
                self.text(tx, ty, &label, 1, self.text_color(node, fg));
            }
            Role::TextInput
            | Role::Textarea
            | Role::Search
            | Role::Combobox
            | Role::DatePicker
            | Role::TimePicker
            | Role::MultiSelect
            | Role::SegmentedButton => {
                let radius = m.radius_sm;
                self.fill_rect(rect, radius, self.node_fill(node, self.palette.canvas));
                self.stroke_rect(
                    rect,
                    radius,
                    1,
                    self.border_color(node, self.palette.strong),
                );
                let value = node
                    .value
                    .as_deref()
                    .filter(|value| !value.is_empty())
                    .or(Some(node.label.as_str()))
                    .unwrap_or("");
                let color = if node.value.as_deref().is_some_and(|v| !v.is_empty()) {
                    self.text_color(node, self.palette.ink)
                } else {
                    self.palette.ink_muted
                };
                let max_width = (rect.width - m.space_sm * 2).max(1);
                let shown: String = value
                    .chars()
                    .take(((max_width / advance('M', 1)).max(1)) as usize)
                    .collect();
                let ty = if node.role == Role::Textarea {
                    rect.y + m.space_sm
                } else {
                    rect.y + (rect.height - GLYPH_H).max(0) / 2
                };
                self.text(rect.x + m.space_sm, ty, &shown, 1, color);
                if node.state.focused {
                    let caret_x =
                        (rect.x + m.space_sm + text_width(&shown, 1) + 1).min(rect.right() - 2);
                    self.fill_rect(
                        Rect::new(caret_x, ty, 1, GLYPH_H),
                        0,
                        self.palette.accent_dot,
                    );
                }
                if node.role == Role::MultiSelect {
                    self.text(
                        rect.right() - m.space_sm - advance('V', 1),
                        ty,
                        "V",
                        1,
                        self.palette.ink_muted,
                    );
                }
            }
            Role::Checkbox => {
                let checked = node.state.checked.unwrap_or(false);
                let box_rect = Rect::new(rect.x, rect.y + (rect.height - 16) / 2, 16, 16);
                self.fill_rect(
                    box_rect,
                    m.radius_sm.min(4),
                    if checked {
                        self.node_fill(node, self.palette.btn_bg)
                    } else {
                        self.palette.canvas
                    },
                );
                self.stroke_rect(
                    box_rect,
                    m.radius_sm.min(4),
                    1,
                    self.border_color(node, self.palette.strong),
                );
                if checked {
                    self.text(box_rect.x + 4, box_rect.y + 3, "X", 1, self.palette.btn_ink);
                }
                let color = self.text_color(node, self.palette.ink);
                self.text_block(
                    rect.x + 24,
                    rect.y + (rect.height - GLYPH_H).max(0) / 2,
                    (rect.width - 24).max(1),
                    &node.label,
                    1,
                    color,
                    1,
                );
            }
            Role::Radio => {
                let checked = node.state.checked.unwrap_or(false);
                let cx = rect.x + 8;
                let cy = rect.y + rect.height / 2;
                self.push(PaintOp::StrokeCircle {
                    center_x: cx,
                    center_y: cy,
                    radius: 7,
                    width: 1,
                    color: self.border_color(node, self.palette.strong),
                });
                if checked {
                    self.push(PaintOp::FillCircle {
                        center_x: cx,
                        center_y: cy,
                        radius: 4,
                        color: self.node_fill(node, self.palette.accent_dot),
                    });
                }
                self.text_block(
                    rect.x + 22,
                    rect.y + (rect.height - GLYPH_H).max(0) / 2,
                    (rect.width - 22).max(1),
                    &node.label,
                    1,
                    self.text_color(node, self.palette.ink),
                    1,
                );
            }
            Role::Switch => {
                let checked = node.state.checked.unwrap_or(false);
                let track = Rect::new(rect.x, rect.y + (rect.height - 18) / 2, 32, 18);
                let track_color = if checked {
                    self.node_fill(node, self.palette.btn_bg)
                } else {
                    self.palette.hairline
                };
                self.fill_rect(track, 9, track_color);
                let knob_x = if checked {
                    track.right() - 16
                } else {
                    track.x + 2
                };
                self.push(PaintOp::FillCircle {
                    center_x: knob_x + 7,
                    center_y: track.y + 9,
                    radius: 7,
                    color: if checked {
                        self.palette.btn_ink
                    } else {
                        self.palette.canvas
                    },
                });
                self.text_block(
                    rect.x + 40,
                    rect.y + (rect.height - GLYPH_H).max(0) / 2,
                    (rect.width - 40).max(1),
                    &node.label,
                    1,
                    self.text_color(node, self.palette.ink),
                    1,
                );
            }
            Role::Tag | Role::Badge => {
                let selected = node.state.selected || node.role == Role::Badge;
                let bg = if selected {
                    self.node_fill(node, self.palette.accent_soft)
                } else {
                    self.node_fill(node, self.palette.subtle)
                };
                self.fill_rect(rect, 11, bg);
                self.stroke_rect(
                    rect,
                    11,
                    1,
                    if selected {
                        self.palette.accent_dot
                    } else {
                        self.palette.hairline
                    },
                );
                let label = node.label.clone();
                let tx = rect.x + ((rect.width - text_width(&label, 1)) / 2).max(4);
                self.text(
                    tx,
                    rect.y + (rect.height - GLYPH_H).max(0) / 2,
                    &label,
                    1,
                    self.text_color(node, self.palette.ink),
                );
            }
            Role::Avatar => {
                let radius = (rect.width.min(rect.height) / 2).max(1);
                let mut bg = self.palette.accent_soft;
                if node_description(node).contains("online") {
                    bg = mix(bg, self.palette.accent_dot, 60);
                }
                self.push(PaintOp::FillCircle {
                    center_x: rect.x + rect.width / 2,
                    center_y: rect.y + rect.height / 2,
                    radius,
                    color: self.node_fill(node, bg),
                });
                self.push(PaintOp::StrokeCircle {
                    center_x: rect.x + rect.width / 2,
                    center_y: rect.y + rect.height / 2,
                    radius,
                    width: 1,
                    color: self.palette.hairline,
                });
                let initials: String = node
                    .label
                    .split_whitespace()
                    .filter_map(|word| word.chars().next())
                    .take(2)
                    .collect::<String>()
                    .to_uppercase();
                let tw = text_width(&initials, 1);
                self.text(
                    rect.x + (rect.width - tw) / 2,
                    rect.y + (rect.height - GLYPH_H) / 2,
                    &initials,
                    1,
                    self.palette.ink,
                );
            }
            Role::Progress => {
                let value = node
                    .value
                    .as_deref()
                    .and_then(|value| value.parse::<i32>().ok())
                    .unwrap_or(0)
                    .clamp(0, 100);
                if node_description(node).contains("circular") {
                    let cx = rect.x + rect.width / 2;
                    let cy = rect.y + rect.height / 2;
                    let radius = (rect.width.min(rect.height) / 2 - 2).max(2);
                    self.push(PaintOp::StrokeCircle {
                        center_x: cx,
                        center_y: cy,
                        radius,
                        width: 4,
                        color: self.palette.hairline,
                    });
                    let inner_radius = ((radius as i64 * i64::from(value)) / 100).max(1) as i32;
                    self.push(PaintOp::FillCircle {
                        center_x: cx,
                        center_y: cy,
                        radius: inner_radius.min(radius - 1).max(1),
                        color: self.node_fill(node, self.palette.accent_dot),
                    });
                } else {
                    let track_y = rect.y + (rect.height - 8) / 2;
                    self.fill_rect(
                        Rect::new(rect.x, track_y, rect.width, 8),
                        4,
                        self.palette.hairline,
                    );
                    let fill_w = ((rect.width as i64 * i64::from(value)) / 100) as i32;
                    if fill_w > 0 {
                        self.fill_rect(
                            Rect::new(rect.x, track_y, fill_w, 8),
                            4,
                            self.node_fill(node, self.palette.accent_dot),
                        );
                    }
                }
            }
            Role::Spinner => {
                let cx = rect.x + rect.width / 2;
                let cy = rect.y + rect.height / 2;
                let radius = (rect.width.min(rect.height) / 2 - 2).max(2);
                self.push(PaintOp::StrokeCircle {
                    center_x: cx,
                    center_y: cy,
                    radius,
                    width: 2,
                    color: self.palette.hairline,
                });
                self.push(PaintOp::FillCircle {
                    center_x: cx + radius / 2,
                    center_y: cy - radius / 2,
                    radius: 2,
                    color: self.palette.accent_dot,
                });
            }
            Role::Skeleton => {
                self.fill_rect(rect, m.radius_sm, self.palette.hover);
            }
            Role::Image => {
                self.fill_rect(rect, m.radius_md, self.palette.subtle);
                self.stroke_rect(rect, m.radius_md, 1, self.palette.hairline);
                let label = format!("[{}]", node.label);
                let tw = text_width(&label, 1);
                self.text(
                    rect.x + ((rect.width - tw) / 2).max(4),
                    rect.y + (rect.height - GLYPH_H).max(0) / 2,
                    &label,
                    1,
                    self.palette.ink_muted,
                );
            }
            Role::Icon => {
                let label = node
                    .value
                    .as_deref()
                    .filter(|value| !value.is_empty())
                    .unwrap_or(&node.label);
                let shown = label.chars().next().unwrap_or('?');
                self.push(PaintOp::StrokeCircle {
                    center_x: rect.x + rect.width / 2,
                    center_y: rect.y + rect.height / 2,
                    radius: (rect.width.min(rect.height) / 2).max(2),
                    width: 1,
                    color: self.palette.ink_muted,
                });
                self.text(
                    rect.x + (rect.width - advance(shown, 1)) / 2,
                    rect.y + (rect.height - GLYPH_H) / 2,
                    &shown.to_uppercase().to_string(),
                    1,
                    self.palette.ink,
                );
            }
            Role::Separator => {
                let y = rect.y + rect.height / 2;
                self.fill_rect(
                    Rect::new(rect.x, y, rect.width, 1),
                    0,
                    self.palette.hairline,
                );
            }
            Role::Spacer => {}
            Role::Slider => {
                let value = node
                    .value
                    .as_deref()
                    .and_then(|value| value.parse::<i32>().ok())
                    .unwrap_or(0)
                    .clamp(0, 100);
                let track_rect = Rect::new(
                    rect.x + 8,
                    rect.y + (rect.height - 4) / 2,
                    (rect.width - 16).max(1),
                    4,
                );
                self.fill_rect(track_rect, 2, self.palette.hairline);
                let fill_w = ((track_rect.width as i64 * i64::from(value)) / 100) as i32;
                if fill_w > 0 {
                    self.fill_rect(
                        Rect::new(track_rect.x, track_rect.y, fill_w, 4),
                        2,
                        self.palette.accent_dot,
                    );
                }
                let knob_x = track_rect.x + fill_w.clamp(0, track_rect.width);
                self.push(PaintOp::FillCircle {
                    center_x: knob_x,
                    center_y: rect.y + rect.height / 2,
                    radius: 6,
                    color: self.palette.canvas,
                });
                self.push(PaintOp::StrokeCircle {
                    center_x: knob_x,
                    center_y: rect.y + rect.height / 2,
                    radius: 6,
                    width: 2,
                    color: self.palette.accent_dot,
                });
            }
            Role::Pagination => {
                let pages = node_description(node)
                    .split_whitespace()
                    .find_map(|token| token.strip_prefix("pages="))
                    .and_then(|value| value.parse::<i32>().ok())
                    .unwrap_or(3)
                    .clamp(1, 8);
                let current = node
                    .value
                    .as_deref()
                    .and_then(|value| value.parse::<i32>().ok())
                    .unwrap_or(1)
                    .clamp(1, pages);
                let mut x = rect.x;
                for page in 1..=pages {
                    let selected = page == current;
                    let box_rect = Rect::new(x, rect.y + 2, 24, 24);
                    self.fill_rect(
                        box_rect,
                        m.radius_sm,
                        if selected {
                            self.palette.btn_bg
                        } else {
                            self.palette.canvas
                        },
                    );
                    self.stroke_rect(box_rect, m.radius_sm, 1, self.palette.hairline);
                    let label = page.to_string();
                    self.text(
                        x + (24 - text_width(&label, 1)) / 2,
                        rect.y + 2 + (24 - GLYPH_H) / 2,
                        &label,
                        1,
                        if selected {
                            self.palette.btn_ink
                        } else {
                            self.palette.ink
                        },
                    );
                    x += 28;
                }
            }
            Role::TabList => {
                let mut x = rect.x;
                for child in &node.children {
                    let remaining = (rect.right() - x).max(1);
                    let (child_w, child_h) = self.measure(child, remaining);
                    self.paint_node(
                        child,
                        Rect::new(x, rect.y, child_w, child_h.min(rect.height)),
                    );
                    x += child_w + m.space_xs;
                }
                let y = rect.bottom() - 1;
                self.fill_rect(
                    Rect::new(rect.x, y, rect.width, 1),
                    0,
                    self.palette.hairline,
                );
            }
            Role::Tab => {
                let color = if node.state.selected {
                    self.palette.ink
                } else {
                    self.palette.ink_secondary
                };
                let tw = text_width(&node.label, 1);
                self.text(
                    rect.x + (rect.width - tw) / 2,
                    rect.y + 9,
                    &node.label,
                    1,
                    color,
                );
                if node.state.selected {
                    self.fill_rect(
                        Rect::new(
                            rect.x + m.space_sm,
                            rect.bottom() - 3,
                            rect.width - m.space_sm * 2,
                            2,
                        ),
                        1,
                        self.palette.accent_dot,
                    );
                }
            }
            Role::TabPanel => {
                let inner = rect.inset(m.space_md);
                let mut y = inner.y;
                for child in &node.children {
                    let (_, child_h) = self.measure(child, inner.width);
                    self.paint_node(child, Rect::new(inner.x, y, inner.width, child_h));
                    y += child_h + m.space_sm;
                }
            }
            Role::ListItem => {
                let selected = node.state.selected;
                let fill = if selected {
                    self.palette.hover
                } else if node.state.drop_target {
                    self.palette.accent_soft
                } else {
                    self.palette.subtle
                };
                self.fill_rect(rect, m.radius_sm, self.node_fill(node, fill));
                if selected || node.state.dragging || node.state.drop_target {
                    self.stroke_rect(
                        rect,
                        m.radius_sm,
                        1,
                        if selected {
                            self.palette.accent_dot
                        } else {
                            self.palette.strong
                        },
                    );
                }
                let inner = rect.inset(m.space_sm);
                self.text_block(
                    inner.x,
                    inner.y,
                    inner.width,
                    &node.label,
                    1,
                    self.text_color(node, self.palette.ink),
                    1,
                );
            }
            Role::Dialog
            | Role::ConfirmDialog
            | Role::Drawer
            | Role::BottomSheet
            | Role::CommandPalette
            | Role::Toast
            | Role::Tooltip
            | Role::PopupMenu
            | Role::ContextMenu
            | Role::Popover
            | Role::HoverCard => {
                self.fill_rect(rect, m.radius_lg, self.palette.canvas);
                self.stroke_rect(rect, m.radius_lg, 1, self.palette.strong);
                let inner = rect.inset(m.space_md);
                let mut y = inner.y;
                if !node.label.is_empty() {
                    y += self.text_block(
                        inner.x,
                        y,
                        inner.width,
                        &node.label,
                        1,
                        self.text_color(node, self.palette.ink),
                        1,
                    ) + m.space_xs;
                }
                for child in &node.children {
                    let (_, child_h) = self.measure(child, inner.width);
                    self.paint_node(child, Rect::new(inner.x, y, inner.width, child_h));
                    y += child_h + m.space_sm;
                }
            }
            Role::Table | Role::ColumnHeader | Role::Cell => {
                self.fill_rect(rect, m.radius_sm, self.palette.canvas);
                self.stroke_rect(rect, m.radius_sm, 1, self.palette.hairline);
                let body = if node.role == Role::Cell {
                    node.value.as_deref().unwrap_or(&node.label)
                } else {
                    &node.label
                };
                self.text_block(
                    rect.x + m.space_sm,
                    rect.y + (rect.height - GLYPH_H).max(0) / 2,
                    (rect.width - m.space_sm * 2).max(1),
                    body,
                    1,
                    self.text_color(
                        node,
                        if node.role == Role::ColumnHeader {
                            self.palette.ink_secondary
                        } else {
                            self.palette.ink
                        },
                    ),
                    1,
                );
            }
            _ => {
                self.fill_rect(rect, m.radius_md, self.palette.subtle);
                self.stroke_rect(rect, m.radius_md, 1, self.palette.hairline);
                let inner = rect.inset(m.space_md);
                let title = format!("{} {}", node.role.as_str(), node.label);
                let mut y = inner.y;
                y += self.text_block(inner.x, y, inner.width, &title, 1, self.palette.ink, 2);
                if let Some(value) = node.value.as_deref().filter(|value| !value.is_empty()) {
                    y += self.text_block(
                        inner.x,
                        y,
                        inner.width,
                        value,
                        1,
                        self.palette.ink_secondary,
                        2,
                    );
                }
                if y == inner.y {
                    self.text(
                        inner.x,
                        inner.y,
                        node.role.as_str(),
                        1,
                        self.palette.ink_muted,
                    );
                }
                for child in &node.children {
                    let (_, child_h) = self.measure(child, inner.width);
                    self.paint_node(child, Rect::new(inner.x, y, inner.width, child_h));
                    y += child_h + m.space_sm;
                }
            }
        }
    }

    fn paint_vertical_children(&mut self, node: &Node, rect: Rect, pad: i32, gap: i32) {
        let inner = rect.inset(pad);
        let mut y = inner.y;
        let mut first = true;
        for child in &node.children {
            let (child_w, child_h) = self.measure(child, inner.width.max(1));
            if !first {
                y += gap;
            }
            let width = if child_w <= 0 { inner.width } else { child_w };
            self.paint_node(
                child,
                Rect::new(inner.x, y, width.min(inner.width.max(1)), child_h),
            );
            y += child_h;
            first = false;
        }
    }
}

// ---- Deterministic PNG encoder (in-crate, no compression dependency) ------------------------

/// Encodes an RGBA8 buffer as PNG bytes using stored-filter scanlines, zlib
/// fixed-Huffman LZ77 compression, and CRC-32/Adler-32 checksums. The output
/// is byte-for-byte deterministic for a given input.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    assert_eq!(
        rgba.len(),
        width as usize * height as usize * 4,
        "RGBA buffer size must match dimensions"
    );
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    let row_bytes = width as usize * 4;
    for y in 0..height as usize {
        raw.push(0); // filter type: None
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }
    let compressed = zlib_compress(&raw);
    let mut png = Vec::with_capacity(compressed.len() + 64);
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &compressed);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

struct BitWriter {
    out: Vec<u8>,
    buffer: u32,
    bits: u8,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            buffer: 0,
            bits: 0,
        }
    }

    fn write_bits(&mut self, value: u32, count: u8) {
        for bit in 0..count {
            self.buffer |= ((value >> bit) & 1) << self.bits;
            self.bits += 1;
            if self.bits == 8 {
                self.out.push(self.buffer as u8);
                self.buffer = 0;
                self.bits = 0;
            }
        }
    }

    /// Writes a deflate Huffman code that is defined MSB-first.
    fn write_huffman(&mut self, code: u32, length: u8) {
        let reversed = reverse_bits(code, length);
        self.write_bits(reversed, length);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.out.push(self.buffer as u8);
        }
        self.out
    }
}

fn reverse_bits(value: u32, length: u8) -> u32 {
    let mut reversed = 0;
    for bit in 0..length {
        reversed |= ((value >> bit) & 1) << (length - 1 - bit);
    }
    reversed
}

fn write_fixed_literal(writer: &mut BitWriter, symbol: u16) {
    match symbol {
        0..=143 => writer.write_huffman(0x30 + u32::from(symbol), 8),
        144..=255 => writer.write_huffman(0x190 + u32::from(symbol - 144), 9),
        256..=279 => writer.write_huffman(u32::from(symbol - 256), 7),
        280..=287 => writer.write_huffman(0xC0 + u32::from(symbol - 280), 8),
        _ => unreachable!("fixed Huffman symbol out of range"),
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn write_match(writer: &mut BitWriter, length: u16, distance: u16) {
    let length = length.clamp(3, 258);
    let length_index = if length == 258 {
        28
    } else {
        LENGTH_BASE
            .iter()
            .enumerate()
            .take(28)
            .rev()
            .find_map(|(index, base)| (*base <= length).then_some(index))
            .unwrap_or(0)
    };
    let base = LENGTH_BASE[length_index];
    let extra = LENGTH_EXTRA[length_index];
    write_fixed_literal(writer, 257 + length_index as u16);
    if extra > 0 {
        writer.write_bits(u32::from(length - base), extra);
    }
    let distance = distance.max(1);
    let distance_index = DIST_BASE
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, base)| (*base <= distance).then_some(index))
        .unwrap_or(0);
    let distance_base = DIST_BASE[distance_index];
    let distance_extra = DIST_EXTRA[distance_index];
    writer.write_huffman(distance_index as u32, 5);
    if distance_extra > 0 {
        writer.write_bits(u32::from(distance - distance_base), distance_extra);
    }
}

fn hash3(data: &[u8], index: usize) -> usize {
    let value = ((u32::from(data[index]) << 16)
        | (u32::from(data[index + 1]) << 8)
        | u32::from(data[index + 2])) as usize;
    (value ^ (value >> 9)) & 0x7FFF
}

fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    let mut writer = BitWriter::new();
    writer.write_bits(1, 1); // BFINAL
    writer.write_bits(1, 2); // BTYPE = 01 (fixed Huffman)

    const HASH_SIZE: usize = 1 << 15;
    const NO_ENTRY: u32 = u32::MAX;
    const WINDOW: usize = 32768;
    let mut head = vec![NO_ENTRY; HASH_SIZE];
    let mut prev = vec![NO_ENTRY; data.len()];
    let mut position = 0usize;
    while position < data.len() {
        let mut best_length = 0usize;
        let mut best_distance = 0usize;
        if position + 3 <= data.len() {
            let hash = hash3(data, position);
            let mut candidate = head[hash];
            let mut chain = 0;
            while candidate != NO_ENTRY && chain < 64 {
                let candidate_index = candidate as usize;
                let distance = position - candidate_index;
                if distance > WINDOW {
                    break;
                }
                if data[candidate_index] == data[position]
                    && data[candidate_index + 1] == data[position + 1]
                    && data[candidate_index + 2] == data[position + 2]
                {
                    let max_length = (data.len() - position).min(258);
                    let mut length = 3;
                    while length < max_length
                        && data[candidate_index + length] == data[position + length]
                    {
                        length += 1;
                    }
                    if length > best_length {
                        best_length = length;
                        best_distance = distance;
                        if length == 258 {
                            break;
                        }
                    }
                }
                candidate = prev[candidate_index];
                chain += 1;
            }
            prev[position] = head[hash];
            head[hash] = position as u32;
        }
        if best_length >= 3 {
            write_match(&mut writer, best_length as u16, best_distance as u16);
            for offset in 1..best_length {
                let next = position + offset;
                if next + 3 <= data.len() {
                    let hash = hash3(data, next);
                    prev[next] = head[hash];
                    head[hash] = next as u32;
                }
            }
            position += best_length;
        } else {
            write_fixed_literal(&mut writer, u16::from(data[position]));
            position += 1;
        }
    }
    write_fixed_literal(&mut writer, 256);
    writer.finish()
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(0x78);
    out.push(0x01);
    out.extend_from_slice(&deflate_fixed(data));
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

// ---- SHA-256 (in-crate; used for golden manifests) -----------------------------------------

/// Returns the lowercase hexadecimal SHA-256 digest of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_length = (data.len() as u64).wrapping_mul(8);
    let mut message = Vec::with_capacity(data.len() + 72);
    message.extend_from_slice(data);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());
    let (chunks, _) = message.as_chunks::<64>();
    for chunk in chunks {
        let mut words = [0u32; 64];
        for (index, word) in words.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                chunk[index * 4],
                chunk[index * 4 + 1],
                chunk[index * 4 + 2],
                chunk[index * 4 + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = words[index - 15].rotate_right(7)
                ^ words[index - 15].rotate_right(18)
                ^ (words[index - 15] >> 3);
            let s1 = words[index - 2].rotate_right(17)
                ^ words[index - 2].rotate_right(19)
                ^ (words[index - 2] >> 10);
            words[index] = words[index - 16]
                .wrapping_add(s0)
                .wrapping_add(words[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(words[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    let mut hex = String::with_capacity(64);
    for word in state {
        let _ = write!(hex, "{word:08x}");
    }
    hex
}

// ---- Built-in 5x7 ASCII glyphs --------------------------------------------------------------

fn glyph_rows(ch: char) -> [u8; 7] {
    let ch = ch.to_ascii_uppercase();
    match ch {
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        '!' => [4, 4, 4, 4, 4, 0, 4],
        '"' => [10, 10, 0, 0, 0, 0, 0],
        '#' => [10, 10, 31, 10, 31, 10, 10],
        '$' => [4, 15, 20, 14, 5, 30, 4],
        '%' => [25, 26, 4, 4, 11, 19, 0],
        '&' => [12, 18, 20, 8, 21, 18, 13],
        '\'' => [4, 4, 8, 0, 0, 0, 0],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        '*' => [0, 4, 21, 14, 21, 4, 0],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        ',' => [0, 0, 0, 0, 4, 4, 8],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        ':' => [0, 12, 12, 0, 12, 12, 0],
        ';' => [0, 12, 12, 0, 12, 4, 8],
        '<' => [2, 4, 8, 16, 8, 4, 2],
        '=' => [0, 0, 31, 0, 31, 0, 0],
        '>' => [8, 4, 2, 1, 2, 4, 8],
        '?' => [14, 17, 1, 2, 4, 0, 4],
        '@' => [14, 17, 23, 21, 23, 16, 14],
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [28, 18, 17, 17, 17, 18, 28],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 17, 25, 21, 19, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '[' => [14, 8, 8, 8, 8, 8, 14],
        '\\' => [16, 8, 8, 4, 2, 2, 1],
        ']' => [14, 2, 2, 2, 2, 2, 14],
        '^' => [4, 10, 17, 0, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        '`' => [8, 4, 0, 0, 0, 0, 0],
        '{' => [2, 4, 4, 8, 4, 4, 2],
        '|' => [4, 4, 4, 4, 4, 4, 4],
        '}' => [8, 4, 4, 2, 4, 4, 8],
        '~' => [0, 0, 9, 22, 0, 0, 0],
        _ => [14, 17, 1, 2, 4, 0, 4],
    }
}

// ---- Golden fixtures and manifest management ------------------------------------------------

/// A named semantic-tree fixture rendered by the software snapshot pipeline.
pub struct SnapshotFixture {
    pub name: &'static str,
    pub tree: SemanticTree,
    pub options: RenderOptions,
}

impl SnapshotFixture {
    /// Renders this fixture to a PNG byte buffer and its SHA-256 digest.
    pub fn render(&self) -> RenderedSnapshot {
        let image = render_snapshot(&self.tree, &self.options);
        let png = image.encode_png();
        let sha256 = sha256_hex(&png);
        RenderedSnapshot {
            name: self.name,
            width: image.width(),
            height: image.height(),
            png,
            sha256,
        }
    }
}

/// Rendered fixture metadata plus encoded PNG bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedSnapshot {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
    pub sha256: String,
}

impl RenderedSnapshot {
    pub fn file_name(&self) -> String {
        format!("{}.png", self.name)
    }
}

fn dashboard_tree() -> SemanticTree {
    let tree = Node::new("window", Role::Window, "Trel Dashboard").child(
        Node::new("screen", Role::Screen, "Overview")
            .child(
                Node::new("toolbar", Role::Toolbar, "Workspace").children(vec![
                    Node::new("title", Role::Heading, "Trel Native"),
                    Node::new("new", Role::Button, "New")
                        .description("primary")
                        .action(trel_core::Action::Click),
                ]),
            )
            .child(
                Node::new("card", Role::Card, "Project").child(
                    Node::new("form", Role::Stack, "Form")
                        .child(
                            Node::new("name", Role::TextInput, "Project name")
                                .value("trel-demo")
                                .action(trel_core::Action::SetText),
                        )
                        .child(Node::new("actions", Role::Row, "Actions").children(vec![
                                    Node::new("save", Role::Button, "Create")
                                        .description("primary")
                                        .action(trel_core::Action::Click),
                                    Node::new("cancel", Role::Button, "Cancel"),
                                    Node::new("open", Role::IconButton, "Add")
                                        .value("plus")
                                        .description("ghost"),
                                ])),
                ),
            )
            .child(Node::new("meta", Role::Row, "Meta").children(vec![
                Node::new("live", Role::Tag, "Live").selected(true),
                Node::new("count", Role::Badge, "12"),
                Node::new("status", Role::Status, "All systems normal"),
            ]))
            .child(Node::new("progress", Role::Progress, "Build").value("64"))
            .child(Node::new("separator", Role::Separator, "Separator"))
            .child(
                Node::new("note", Role::Text, "Deterministic software snapshot")
                    .description("not a GPU frame capture"),
            ),
    );
    SemanticTree::new(tree)
}

fn form_tree() -> SemanticTree {
    let tree = Node::new("window", Role::Window, "Profile").child(
        Node::new("screen", Role::Screen, "Profile")
            .child(Node::new("heading", Role::Heading, "Profile"))
            .child(
                Node::new("card", Role::Card, "Account").child(
                    Node::new("form", Role::Stack, "Fields")
                        .child(
                            Node::new("field", Role::FormField, "Email")
                                .required(true)
                                .child(
                                    Node::new("email", Role::TextInput, "Email")
                                        .value("ada@example.com")
                                        .with_state(trel_core::NodeState {
                                            focused: true,
                                            ..Default::default()
                                        }),
                                ),
                        )
                        .child(
                            Node::new("field2", Role::FormField, "Name")
                                .with_state(trel_core::NodeState {
                                    invalid: Some("Required field".to_string()),
                                    ..Default::default()
                                })
                                .description("Display name")
                                .child(Node::new("name", Role::TextInput, "Name")),
                        )
                        .child(
                            Node::new("notify", Role::Switch, "Email notifications").checked(true),
                        )
                        .child(
                            Node::new("remember", Role::Checkbox, "Remember this device")
                                .checked(true),
                        )
                        .child(Node::new("radio", Role::Radio, "Daily summary").checked(false))
                        .child(Node::new("buttons", Role::Row, "Buttons").children(vec![
                            Node::new("save", Role::Button, "Save").description("primary"),
                            Node::new("reset", Role::Button, "Reset").description("ghost"),
                            Node::new("disabled", Role::Button, "Disabled").with_state(
                                trel_core::NodeState {
                                    enabled: false,
                                    ..Default::default()
                                },
                            ),
                        ])),
                ),
            )
            .child(Node::new("banner", Role::Banner, "Saved").value("All settings stored locally")),
    );
    SemanticTree::new(tree)
}

fn chinese_tree() -> SemanticTree {
    let tree = Node::new("window", Role::Window, "中文界面").child(
        Node::new("screen", Role::Screen, "中文界面")
            .child(Node::new("heading", Role::Heading, "确定性原生快照"))
            .child(Node::new(
                "text",
                Role::Text,
                "语义树驱动界面，软件光栅化输出。",
            ))
            .child(
                Node::new("name", Role::TextInput, "项目名称")
                    .value("语义树驱动")
                    .with_state(trel_core::NodeState {
                        focused: true,
                        ..Default::default()
                    }),
            )
            .child(Node::new("row", Role::Row, "操作").children(vec![
                Node::new("save", Role::Button, "保存").description("primary"),
                Node::new("cancel", Role::Button, "取消"),
                Node::new("tag", Role::Tag, "在线").selected(true),
            ]))
            .child(Node::new(
                "mixed",
                Role::Text,
                "ASCII fallback ok / 中文占位块",
            )),
    );
    SemanticTree::new(tree)
}

fn app_shell_tree() -> SemanticTree {
    let sidebar = Node::new("shell/sidebar", Role::Stack, "Sidebar")
        .style(trel_core::NodeStyle::new().with_width(trel_core::Dimension::px(220.0)))
        .children(vec![
            Node::new("shell/sidebar/title", Role::Heading, "Northstar"),
            Node::new("shell/sidebar/caption", Role::Text, "Workspace"),
            Node::new("shell/sidebar/overview", Role::Button, "Overview").description("primary"),
            Node::new("shell/sidebar/tasks", Role::Button, "Tasks").description("ghost"),
        ]);
    let main = Node::new("shell/main", Role::Stack, "Main").children(vec![
        Node::new("shell/main/title", Role::Heading, "Overview"),
        Node::new("shell/main/card", Role::Card, "Panel").children(vec![
            Node::new("shell/main/save", Role::Button, "Save").description("primary"),
            Node::new("shell/main/name", Role::TextInput, "Name").value("Ada"),
        ]),
    ]);
    let body = Node::new("shell/body", Role::Row, "Workspace")
        .child(sidebar)
        .child(main);
    SemanticTree::new(
        Node::new("window", Role::Window, "App shell")
            .child(Node::new("shell", Role::Scaffold, "Shell").child(body)),
    )
}

/// Returns the deterministic golden fixture set (light, dark, form states,
/// Chinese text blocks, a custom theme override, and an app-shell layout).
pub fn fixtures() -> Vec<SnapshotFixture> {
    let mut list = Vec::new();
    list.push(SnapshotFixture {
        name: "dashboard_light",
        tree: dashboard_tree(),
        options: RenderOptions::default()
            .size(320.0, 340.0)
            .color_scheme(ColorScheme::Light),
    });
    list.push(SnapshotFixture {
        name: "dashboard_dark",
        tree: dashboard_tree(),
        options: RenderOptions::default()
            .size(320.0, 340.0)
            .color_scheme(ColorScheme::Dark),
    });
    let custom_theme = Theme::from_toml(
        "extends = \"light\"\n[color]\ncanvas = \"#F6F1E7\"\nsubtle = \"#EFE6D6\"\nink = \"#2A2118\"\nsecondary = \"#6B5A45\"\nbtn_bg = \"#2A2118\"\nbtn_ink = \"#F6F1E7\"\naccent_dot = \"#C2410C\"\n",
    )
    .expect("built-in custom theme override fixture must parse");
    list.push(SnapshotFixture {
        name: "dashboard_custom_theme",
        tree: dashboard_tree(),
        options: RenderOptions::default()
            .size(320.0, 340.0)
            .theme(custom_theme),
    });
    list.push(SnapshotFixture {
        name: "form_states_light",
        tree: form_tree(),
        options: RenderOptions::default().size(300.0, 460.0),
    });
    list.push(SnapshotFixture {
        name: "chinese_text_light",
        tree: chinese_tree(),
        options: RenderOptions::default().size(300.0, 180.0),
    });
    list.push(SnapshotFixture {
        name: "app_shell_light",
        tree: app_shell_tree(),
        options: RenderOptions::default()
            .size(360.0, 240.0)
            .color_scheme(ColorScheme::Light),
    });
    list
}

/// Returns the absolute golden assets directory for the crate.
pub fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDEN_DIR)
}

/// Formats the manifest text for the given rendered snapshots (LF line endings).
pub fn manifest_text(rendered: &[RenderedSnapshot]) -> String {
    let mut text = String::from(
        "# trel-render-gpui deterministic software snapshots (not GPU frame captures)\n\
         # name width height bytes sha256\n",
    );
    for snapshot in rendered {
        let _ = writeln!(
            text,
            "{} {} {} {} {}",
            snapshot.name,
            snapshot.width,
            snapshot.height,
            snapshot.png.len(),
            snapshot.sha256
        );
    }
    text
}

/// Regenerates every golden PNG plus `manifest.txt` in `dir`.
pub fn update_goldens(dir: &Path) -> io::Result<Vec<RenderedSnapshot>> {
    fs::create_dir_all(dir)?;
    let rendered: Vec<RenderedSnapshot> = fixtures().iter().map(SnapshotFixture::render).collect();
    for snapshot in &rendered {
        fs::write(dir.join(snapshot.file_name()), &snapshot.png)?;
    }
    fs::write(dir.join(MANIFEST_FILE), manifest_text(&rendered))?;
    Ok(rendered)
}

/// Verifies golden PNGs, manifest contents and per-file SHA-256 digests
/// against a fresh deterministic render. Returns the rendered records on
/// success or a list of human-readable mismatches on failure.
pub fn verify_goldens(dir: &Path) -> Result<Vec<RenderedSnapshot>, Vec<String>> {
    let rendered: Vec<RenderedSnapshot> = fixtures().iter().map(SnapshotFixture::render).collect();
    let mut errors = Vec::new();
    for snapshot in &rendered {
        let path = dir.join(snapshot.file_name());
        match fs::read(&path) {
            Ok(bytes) => {
                if bytes != snapshot.png {
                    errors.push(format!(
                        "{}: PNG bytes differ from deterministic render (file {} bytes sha256 {}, expected {} bytes sha256 {})",
                        snapshot.file_name(),
                        bytes.len(),
                        sha256_hex(&bytes),
                        snapshot.png.len(),
                        snapshot.sha256
                    ));
                }
            }
            Err(error) => errors.push(format!(
                "{}: cannot read golden: {error}",
                snapshot.file_name()
            )),
        }
    }
    let manifest_path = dir.join(MANIFEST_FILE);
    match fs::read_to_string(&manifest_path) {
        Ok(text) => {
            let actual: Vec<String> = text
                .lines()
                .map(str::trim_end)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            let expected: Vec<String> = manifest_text(&rendered)
                .lines()
                .map(str::trim_end)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            if actual != expected {
                errors.push(format!(
                    "{MANIFEST_FILE} differs from generated manifest:\n--- expected ---\n{}\n--- actual ---\n{}",
                    expected.join("\n"),
                    actual.join("\n")
                ));
            }
        }
        Err(error) => errors.push(format!("{MANIFEST_FILE}: cannot read manifest: {error}")),
    }
    if errors.is_empty() {
        Ok(rendered)
    } else {
        Err(errors)
    }
}
