//! wgpu painter: renders a [`Scene`] to an offscreen RGBA image or to a
//! window surface.
//!
//! The renderer uses two pipelines:
//!
//! * one instanced shader for rounded rectangles, borders, soft shadows and
//!   linear gradients (all geometry/physics in physical pixels), and
//! * one textured-quad shader for software-rasterized text glyphs from
//!   [`TextEngine`].
//!
//! Colors are written in linear space to sRGB render targets (`Rgba8UnormSrgb`
//! offscreen and, whenever the surface advertises it, an sRGB surface format),
//! so PNG readback bytes are sRGB-encoded as expected.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::BufWriter;
use std::path::Path;
use std::sync::{mpsc, Arc};

use bytemuck::{Pod, Zeroable};
use trel_core::{TextTransform, Truncate};

use crate::scene::{
    GradientCommand, GradientStopSpec, ImageCommand, RectCommand, Scene, SceneCommand, TextCommand,
};
use crate::text::{TextEngine, TextImage, TextStyleSpec};
use crate::types::{Color, PathCommand, PathOp, Rect, MAX_PATH_OPS, MAX_PATH_PIXELS};

/// Paint cache statistics accumulated by a [`WgpuRenderer`].
///
/// Text/image/path counters describe the GPU texture cache. A hit skips both
/// CPU rasterization (for text and paths) and texture upload; a miss performs
/// the rasterization/upload and stores a reusable GPU texture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaintStats {
    pub text_cache_hits: u64,
    pub text_cache_misses: u64,
    pub image_cache_hits: u64,
    pub image_cache_misses: u64,
    pub path_cache_hits: u64,
    pub path_cache_misses: u64,
}

/// Error returned by the wgpu painter and image helpers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaintError {
    pub message: String,
}

impl PaintError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for PaintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PaintError {}

impl From<String> for PaintError {
    fn from(message: String) -> Self {
        Self { message }
    }
}

impl From<&str> for PaintError {
    fn from(message: &str) -> Self {
        Self {
            message: message.to_string(),
        }
    }
}

impl From<std::io::Error> for PaintError {
    fn from(error: std::io::Error) -> Self {
        Self::new(format!("io error: {error}"))
    }
}

impl From<png::EncodingError> for PaintError {
    fn from(error: png::EncodingError) -> Self {
        Self::new(format!("png error: {error}"))
    }
}

/// CPU-side RGBA8 image (sRGB-encoded, straight alpha).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Encodes the image as an RGBA8 PNG byte buffer.
    pub fn encode_png(&self) -> Result<Vec<u8>, PaintError> {
        let mut bytes = Vec::new();
        {
            let writer = BufWriter::new(&mut bytes);
            let mut encoder = png::Encoder::new(writer, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&self.pixels)?;
            writer.finish()?;
        }
        Ok(bytes)
    }

    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), PaintError> {
        let file = File::create(path)?;
        let writer = BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        Ok(())
    }

    /// Returns the RGBA pixel at `(x, y)`; out-of-bounds reads return zeros.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let index = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        match self.pixels.get(index..index + 4) {
            Some(pixel) => [pixel[0], pixel[1], pixel[2], pixel[3]],
            None => [0, 0, 0, 0],
        }
    }

    pub fn as_rgba(&self) -> &[u8] {
        &self.pixels
    }
}

const RECT_SHADER: &str = r#"
struct VsIn {
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) clip: vec4<f32>,
    @location(2) fill: vec4<f32>,
    @location(3) fill2: vec4<f32>,
    @location(4) btop: vec4<f32>,
    @location(5) bright: vec4<f32>,
    @location(6) bbottom: vec4<f32>,
    @location(7) bleft: vec4<f32>,
    @location(8) params: vec4<f32>,
    @location(9) params2: vec4<f32>,
    @location(10) radii: vec4<f32>,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) size: vec2<f32>,
    @location(2) @interpolate(flat) clip: vec4<f32>,
    @location(3) @interpolate(flat) fill: vec4<f32>,
    @location(4) @interpolate(flat) fill2: vec4<f32>,
    @location(5) @interpolate(flat) btop: vec4<f32>,
    @location(6) @interpolate(flat) bright: vec4<f32>,
    @location(7) @interpolate(flat) bbottom: vec4<f32>,
    @location(8) @interpolate(flat) bleft: vec4<f32>,
    @location(9) @interpolate(flat) params: vec4<f32>,
    @location(10) @interpolate(flat) params2: vec4<f32>,
    @location(11) world: vec2<f32>,
    @location(12) @interpolate(flat) radii: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let unit = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let u = unit[in.vi];
    let p = in.rect.xy + u * in.rect.zw;
    let vp = in.params2.zw;
    let nx = (p.x / max(vp.x, 1.0)) * 2.0 - 1.0;
    let ny = 1.0 - (p.y / max(vp.y, 1.0)) * 2.0;

    var out: VsOut;
    out.pos = vec4<f32>(nx, ny, 0.0, 1.0);
    out.local = u * in.rect.zw;
    out.size = in.rect.zw;
    out.clip = in.clip;
    out.fill = in.fill;
    out.fill2 = in.fill2;
    out.btop = in.btop;
    out.bright = in.bright;
    out.bbottom = in.bbottom;
    out.bleft = in.bleft;
    out.params = in.params;
    out.params2 = in.params2;
    out.world = p;
    out.radii = in.radii;
    return out;
}

fn gradient_sample(
    t: f32,
    c0: vec4<f32>,
    c1: vec4<f32>,
    c2: vec4<f32>,
    c3: vec4<f32>,
    pos: vec4<f32>,
    count: i32,
) -> vec4<f32> {
    var cols: array<vec4<f32>, 4> = array<vec4<f32>, 4>(c0, c1, c2, c3);
    var ps: array<f32, 4> = array<f32, 4>(pos.x, pos.y, pos.z, pos.w);
    let n = clamp(count, 1, 4);
    if (n <= 1) {
        return cols[0];
    }
    if (t <= ps[0]) {
        return cols[0];
    }
    for (var i = 1; i < 4; i = i + 1) {
        if (i < n) {
            if (t <= ps[i]) {
                let p0 = ps[i - 1];
                let p1 = ps[i];
                let span = p1 - p0;
                if (span > 0.00001) {
                    let f = clamp((t - p0) / span, 0.0, 1.0);
                    return mix(cols[i - 1], cols[i], f);
                }
                return cols[i];
            }
        }
    }
    return cols[n - 1];
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.clip.z > 0.0 && in.clip.w > 0.0) {
        if (in.world.x < in.clip.x || in.world.y < in.clip.y ||
            in.world.x > in.clip.x + in.clip.z || in.world.y > in.clip.y + in.clip.w) {
            discard;
        }
    } else if (in.clip.z <= 0.0 || in.clip.w <= 0.0) {
        discard;
    }

    let border_width = max(in.params.y, 0.0);
    let opacity = clamp(in.params.z, 0.0, 1.0);
    let angle = in.params.w;
    let mode = in.params2.x;
    let blur = max(in.params2.y, 0.0);

    let half = in.size * 0.5;
    let p = in.local - half;
    // Select the radius of the quadrant this fragment belongs to
    // (radii = top_left, top_right, bottom_right, bottom_left).
    var corner_radius = in.radii.y;
    if (p.x <= 0.0) {
        if (p.y <= 0.0) {
            corner_radius = in.radii.x;
        } else {
            corner_radius = in.radii.w;
        }
    } else if (p.y > 0.0) {
        corner_radius = in.radii.z;
    }
    let radius = clamp(corner_radius, 0.0, min(half.x, half.y));
    let q = abs(p) - (half - vec2<f32>(radius, radius));
    let d = length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - radius;

    if (mode > 1.5) {
        // Soft shadow: geometry is already expanded by blur/2 + spread.
        var cov = clamp(0.5 - d, 0.0, 1.0);
        if (blur > 0.001) {
            let d_true = d + blur * 0.5;
            cov = clamp(0.5 - d_true / blur, 0.0, 1.0);
        }
        let a = in.fill.a * cov * opacity;
        return vec4<f32>(in.fill.rgb * a, a);
    }

    let shape = clamp(0.5 - d, 0.0, 1.0);
    if (shape <= 0.0) {
        discard;
    }

    var base = in.fill;
    if (mode > 0.5) {
        let rad = angle * 3.141592653589793 / 180.0;
        let dir = vec2<f32>(cos(rad), sin(rad));
        let half_extent = abs(dir.x) * half.x + abs(dir.y) * half.y;
        var t = 0.5;
        if (half_extent > 0.0001) {
            t = clamp(dot(p, dir) / (2.0 * half_extent) + 0.5, 0.0, 1.0);
        }
        let stop_count = i32(in.params.x + 0.5);
        base = gradient_sample(
            t,
            in.fill,
            in.fill2,
            in.btop,
            in.bright,
            in.bbottom,
            stop_count,
        );
    }

    let base_a = base.a * shape;
    var premul = base.rgb * base_a;
    var alpha = base_a;

    if (border_width > 0.0) {
        let inside = -d;
        let band = 1.0 - smoothstep(border_width - 0.5, border_width + 0.5, inside);
        let dl = in.local.x;
        let dr = in.size.x - in.local.x;
        let dt = in.local.y;
        let db = in.size.y - in.local.y;
        var bcol = in.btop;
        var best = dt;
        if (dl < best) { best = dl; bcol = in.bleft; }
        if (dr < best) { best = dr; bcol = in.bright; }
        if (db < best) { best = db; bcol = in.bbottom; }
        let ba = bcol.a * band * shape;
        premul = bcol.rgb * ba + premul * (1.0 - ba);
        alpha = ba + alpha * (1.0 - ba);
    }

    return vec4<f32>(premul * opacity, alpha * opacity);
}
"#;

const TEXT_SHADER: &str = r#"
struct TextIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) opacity: f32,
    @location(3) clip: vec4<f32>,
};

struct TextOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) opacity: f32,
    @location(2) @interpolate(flat) clip: vec4<f32>,
};

@vertex
fn vs_main(in: TextIn) -> TextOut {
    var out: TextOut;
    out.pos = vec4<f32>(in.pos, 0.0, 1.0);
    out.uv = in.uv;
    out.opacity = in.opacity;
    out.clip = in.clip;
    return out;
}

@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

@fragment
fn fs_main(in: TextOut) -> @location(0) vec4<f32> {
    if (in.pos.x < in.clip.x || in.pos.y < in.clip.y || in.pos.x >= in.clip.z || in.pos.y >= in.clip.w) {
        discard;
    }
    let c = textureSample(tex, samp, in.uv);
    let a = c.a * clamp(in.opacity, 0.0, 1.0);
    return vec4<f32>(c.rgb * a, a);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RectInstance {
    rect: [f32; 4],
    clip: [f32; 4],
    fill: [f32; 4],
    fill2: [f32; 4],
    btop: [f32; 4],
    bright: [f32; 4],
    bbottom: [f32; 4],
    bleft: [f32; 4],
    /// `[gradient_stop_count, border_width, opacity, angle_deg]`
    params: [f32; 4],
    /// `[mode (0 solid, 1 gradient, 2 shadow), blur, viewport_w, viewport_h]`
    params2: [f32; 4],
    /// Per-corner radii in physical pixels: `[top_left, top_right, bottom_right, bottom_left]`.
    ///
    /// Gradient stops reuse the unused border color slots: stop 2 lives in
    /// `btop`, stop 3 in `bright`, and stop positions (0..=1) live in `bbottom`.
    radii: [f32; 4],
}

impl RectInstance {
    fn blank(rect: [f32; 4], clip: [f32; 4], viewport: [f32; 2]) -> Self {
        Self {
            rect,
            clip,
            fill: [0.0; 4],
            fill2: [0.0; 4],
            btop: [0.0; 4],
            bright: [0.0; 4],
            bbottom: [0.0; 4],
            bleft: [0.0; 4],
            params: [0.0, 0.0, 1.0, 0.0],
            params2: [0.0, 0.0, viewport[0], viewport[1]],
            radii: [0.0; 4],
        }
    }
}

const RECT_ATTRS: [wgpu::VertexAttribute; 11] = wgpu::vertex_attr_array![
    0 => Float32x4,
    1 => Float32x4,
    2 => Float32x4,
    3 => Float32x4,
    4 => Float32x4,
    5 => Float32x4,
    6 => Float32x4,
    7 => Float32x4,
    8 => Float32x4,
    9 => Float32x4,
    10 => Float32x4,
];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TextVertex {
    pos: [f32; 2],
    uv: [f32; 2],
    opacity: f32,
    /// Clip rectangle in physical pixels `[x0, y0, x1, y1]`.
    clip: [f32; 4],
}

const TEXT_ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Float32x2,
    2 => Float32,
    3 => Float32x4
];

struct Pipelines {
    rect: wgpu::RenderPipeline,
    text: wgpu::RenderPipeline,
}

struct SurfaceState {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pipelines: Pipelines,
}

const TEXTURE_ATLAS_SIZE: u32 = 1536;
const TEXTURE_ATLAS_MAX_PAGES: usize = 4;
const TEXTURE_ATLAS_MAX_ENTRIES: usize = 4096;
const PATH_RASTER_CACHE_MAX_ENTRIES: usize = 128;
const PATH_RASTER_CACHE_MAX_BYTES: u64 = 64 * 1024 * 1024;
const PATH_TEXTURE_KEY_VERSION: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AtlasSlot {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl AtlasSlot {
    fn uv(self, size: u32) -> [f32; 4] {
        let s = size as f32;
        [
            self.x as f32 / s,
            self.y as f32 / s,
            (self.x + self.width) as f32 / s,
            (self.y + self.height) as f32 / s,
        ]
    }
}

struct AtlasEntry {
    page: usize,
    slot: AtlasSlot,
    last_frame: u64,
}

struct AtlasPage {
    texture: wgpu::Texture,
    _view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    entry_count: usize,
    last_frame: u64,
}

impl AtlasPage {
    /// Whether a `width` x `height` entry can still be shelf-packed on this
    /// page, wrapping to a new row when the current row is full.
    fn fits(&self, width: u32, height: u32, size: u32) -> bool {
        if width > size || height > size {
            return false;
        }
        let (x, y) = if self.cursor_x.saturating_add(width) > size {
            (0, self.cursor_y.saturating_add(self.row_height + 1))
        } else {
            (self.cursor_x, self.cursor_y)
        };
        x.saturating_add(width) <= size && y.saturating_add(height) <= size
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextureRef {
    Atlas { page: usize, slot: AtlasSlot },
    Standalone(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextureBinding {
    Atlas(usize),
    Standalone(usize),
}

impl TextureRef {
    fn binding(self) -> TextureBinding {
        match self {
            TextureRef::Atlas { page, .. } => TextureBinding::Atlas(page),
            TextureRef::Standalone(index) => TextureBinding::Standalone(index),
        }
    }
}

struct StandaloneTexture {
    _texture: wgpu::Texture,
    _view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    bytes: u64,
    last_frame: u64,
}

const STANDALONE_MAX_ENTRIES: usize = 256;
const STANDALONE_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Multi-page persistent texture atlas for text/images/path rasters plus a
/// bounded standalone texture cache for textures larger than one atlas page.
///
/// Small textured quads share an atlas page bind group and one GPU vertex
/// buffer per frame, allowing consecutive text/icon draws on the same page to
/// be merged into a single draw call. Pages are filled lazily and recycled in
/// least-recently-used order once the page budget is reached, so a Retina-scale
/// working set does not repeatedly clear and re-rasterize every cached label.
/// Oversized images fall back to individually cached textures without dropping
/// them from the frame.
struct TextureCache {
    size: u32,
    pages: Vec<AtlasPage>,
    entries: HashMap<u64, AtlasEntry>,
    frame: u64,
    device: wgpu::Device,
    queue: wgpu::Queue,
    sampler: wgpu::Sampler,
    text_layout: wgpu::BindGroupLayout,
    standalone: Vec<Option<StandaloneTexture>>,
    standalone_free: Vec<usize>,
    standalone_map: HashMap<u64, usize>,
    standalone_order: VecDeque<u64>,
    standalone_bytes: u64,
}

impl TextureCache {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sampler: &wgpu::Sampler,
        layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let mut cache = Self {
            size: TEXTURE_ATLAS_SIZE,
            pages: Vec::new(),
            entries: HashMap::new(),
            frame: 0,
            device: device.clone(),
            queue: queue.clone(),
            sampler: sampler.clone(),
            text_layout: layout.clone(),
            standalone: Vec::new(),
            standalone_free: Vec::new(),
            standalone_map: HashMap::new(),
            standalone_order: VecDeque::new(),
            standalone_bytes: 0,
        };
        let page = cache.create_atlas_page();
        cache.pages.push(page);
        cache
    }

    fn create_atlas_page(&self) -> AtlasPage {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("trel-texture-atlas"),
            size: wgpu::Extent3d {
                width: self.size,
                height: self.size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&texture_view_descriptor());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("trel-texture-atlas-bind-group"),
            layout: &self.text_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        AtlasPage {
            texture,
            _view: view,
            bind_group,
            cursor_x: 0,
            cursor_y: 0,
            row_height: 0,
            entry_count: 0,
            last_frame: self.frame,
        }
    }

    fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        while self.entries.len() >= TEXTURE_ATLAS_MAX_ENTRIES {
            let victim = self
                .pages
                .iter()
                .enumerate()
                .filter(|(_, page)| page.entry_count > 0)
                .min_by_key(|(index, page)| (page.last_frame, *index))
                .map(|(index, _)| index);
            let Some(victim) = victim else {
                break;
            };
            self.reset_page(victim);
        }
    }

    fn reset_page(&mut self, page_index: usize) {
        if let Some(page) = self.pages.get_mut(page_index) {
            page.cursor_x = 0;
            page.cursor_y = 0;
            page.row_height = 0;
            page.entry_count = 0;
            page.last_frame = self.frame;
        }
        self.entries.retain(|_, entry| entry.page != page_index);
    }

    fn lookup(&mut self, key: u64) -> Option<TextureRef> {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_frame = self.frame;
            let page = entry.page;
            let slot = entry.slot;
            if let Some(atlas_page) = self.pages.get_mut(page) {
                atlas_page.last_frame = self.frame;
            }
            return Some(TextureRef::Atlas { page, slot });
        }
        let slot = *self.standalone_map.get(&key)?;
        let entry = self.standalone.get_mut(slot)?.as_mut()?;
        entry.last_frame = self.frame;
        if let Some(position) = self
            .standalone_order
            .iter()
            .position(|ordered| *ordered == key)
        {
            self.standalone_order.remove(position);
        }
        self.standalone_order.push_back(key);
        Some(TextureRef::Standalone(slot))
    }

    fn insert(&mut self, key: u64, width: u32, height: u32, pixels: &[u8]) -> Option<TextureRef> {
        if width == 0 || height == 0 {
            return None;
        }
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if pixels.len() < expected {
            return None;
        }
        if let Some((page, slot)) = self.insert_atlas(key, width, height, &pixels[..expected]) {
            return Some(TextureRef::Atlas { page, slot });
        }
        self.insert_standalone(key, width, height, &pixels[..expected])
            .map(TextureRef::Standalone)
    }

    fn insert_atlas(
        &mut self,
        key: u64,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Option<(usize, AtlasSlot)> {
        if width > self.size || height > self.size {
            return None;
        }
        let mut page_index = self
            .pages
            .iter()
            .position(|page| page.fits(width, height, self.size));
        if page_index.is_none() && self.pages.len() < TEXTURE_ATLAS_MAX_PAGES {
            let page = self.create_atlas_page();
            self.pages.push(page);
            page_index = Some(self.pages.len() - 1);
        }
        let page_index = match page_index {
            Some(index) => index,
            None => {
                // Never recycle a page already referenced earlier in this
                // frame: later writes could overwrite pixels needed by an
                // earlier draw in the same command buffer. Fall back to a
                // standalone texture when every page is live this frame.
                let victim = self
                    .pages
                    .iter()
                    .enumerate()
                    .filter(|(_, page)| page.last_frame < self.frame)
                    .min_by_key(|(index, page)| (page.last_frame, *index))
                    .map(|(index, _)| index)?;
                self.reset_page(victim);
                victim
            }
        };
        let page = self.pages.get_mut(page_index)?;
        if page.cursor_x.saturating_add(width) > self.size {
            page.cursor_x = 0;
            page.cursor_y = page.cursor_y.saturating_add(page.row_height + 1);
            page.row_height = 0;
        }
        if page.cursor_y.saturating_add(height) > self.size {
            return None;
        }
        let slot = AtlasSlot {
            x: page.cursor_x,
            y: page.cursor_y,
            width,
            height,
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &page.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: slot.x,
                    y: slot.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        page.cursor_x = page.cursor_x.saturating_add(width + 1);
        page.row_height = page.row_height.max(height);
        page.entry_count += 1;
        page.last_frame = self.frame;
        self.entries.insert(
            key,
            AtlasEntry {
                page: page_index,
                slot,
                last_frame: self.frame,
            },
        );
        Some((page_index, slot))
    }

    fn insert_standalone(
        &mut self,
        key: u64,
        width: u32,
        height: u32,
        pixels: &[u8],
    ) -> Option<usize> {
        let max_dimension = self.device.limits().max_texture_dimension_2d;
        if width > max_dimension || height > max_dimension {
            return None;
        }
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)? as u64;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("trel-standalone-texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&texture_view_descriptor());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("trel-standalone-bind-group"),
            layout: &self.text_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.evict_standalone(bytes);
        let entry = StandaloneTexture {
            _texture: texture,
            _view: view,
            bind_group,
            bytes,
            last_frame: self.frame,
        };
        let slot = if let Some(slot) = self.standalone_free.pop() {
            self.standalone[slot] = Some(entry);
            slot
        } else {
            let slot = self.standalone.len();
            self.standalone.push(Some(entry));
            slot
        };
        self.standalone_map.insert(key, slot);
        self.standalone_order.push_back(key);
        self.standalone_bytes = self.standalone_bytes.saturating_add(bytes);
        Some(slot)
    }

    fn evict_standalone(&mut self, extra_bytes: u64) {
        while self.standalone_map.len() >= STANDALONE_MAX_ENTRIES
            || self.standalone_bytes.saturating_add(extra_bytes) > STANDALONE_MAX_BYTES
        {
            let candidate = self.standalone_order.iter().position(|key| {
                self.standalone_map
                    .get(key)
                    .and_then(|slot| self.standalone.get(*slot))
                    .and_then(|entry| entry.as_ref())
                    .is_some_and(|entry| entry.last_frame < self.frame)
            });
            let Some(position) = candidate else {
                break;
            };
            let Some(key) = self.standalone_order.remove(position) else {
                break;
            };
            if let Some(slot) = self.standalone_map.remove(&key) {
                if let Some(old) = self.standalone.get_mut(slot).and_then(Option::take) {
                    self.standalone_bytes = self.standalone_bytes.saturating_sub(old.bytes);
                    self.standalone_free.push(slot);
                }
            }
        }
    }

    fn max_texture_dimension(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    fn atlas_bind_group(&self, page: usize) -> Option<&wgpu::BindGroup> {
        self.pages.get(page).map(|page| &page.bind_group)
    }

    fn standalone_bind_group(&self, index: usize) -> Option<&wgpu::BindGroup> {
        self.standalone
            .get(index)?
            .as_ref()
            .map(|entry| &entry.bind_group)
    }

    fn uv(&self, texture: TextureRef) -> [f32; 4] {
        match texture {
            TextureRef::Atlas { slot, .. } => slot.uv(self.size),
            TextureRef::Standalone(_) => [0.0, 0.0, 1.0, 1.0],
        }
    }
}

/// Small process-local cache of rasterized path images, keyed by the same
/// content hash as the GPU path texture. Bounded by both entry count and total
/// pixel bytes with LRU eviction (oldest accessed entry first).
struct PathRasterCache {
    entries: HashMap<u64, RgbaImage>,
    order: VecDeque<u64>,
    bytes: u64,
}

impl PathRasterCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
        }
    }

    fn get(&mut self, key: u64) -> Option<RgbaImage> {
        let image = self.entries.get(&key)?.clone();
        if let Some(position) = self.order.iter().position(|ordered| *ordered == key) {
            self.order.remove(position);
        }
        self.order.push_back(key);
        Some(image)
    }

    fn insert(&mut self, key: u64, image: RgbaImage) {
        self.insert_with_limits(
            key,
            image,
            PATH_RASTER_CACHE_MAX_ENTRIES,
            PATH_RASTER_CACHE_MAX_BYTES,
        );
    }

    fn insert_with_limits(
        &mut self,
        key: u64,
        image: RgbaImage,
        max_entries: usize,
        max_bytes: u64,
    ) {
        let image_bytes = image.pixels.len() as u64;
        if max_entries == 0 || image_bytes > max_bytes {
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(old.pixels.len() as u64);
            if let Some(position) = self.order.iter().position(|ordered| *ordered == key) {
                self.order.remove(position);
            }
        }
        while !self.order.is_empty()
            && (self.entries.len() >= max_entries
                || self.bytes.saturating_add(image_bytes) > max_bytes)
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(old) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(old.pixels.len() as u64);
            }
        }
        self.entries.insert(key, image);
        self.order.push_back(key);
        self.bytes = self.bytes.saturating_add(image_bytes);
    }
}

/// Headless / window-surface wgpu renderer.
pub struct WgpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    headless_pipelines: Pipelines,
    surface: Option<SurfaceState>,
    width: u32,
    height: u32,
    texture_cache: TextureCache,
    path_rasters: PathRasterCache,
    paint_stats: PaintStats,
}

impl WgpuRenderer {
    /// Creates a headless renderer using the default wgpu backends.
    pub fn new() -> Result<Self, PaintError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let (_, device, queue) = request_device(&instance, None)?;
        Self::from_device(device, queue, None, 1, 1)
    }

    /// Creates a renderer presenting to an existing window surface.
    ///
    /// `width`/`height` are physical pixel dimensions.
    pub fn new_with_surface(
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, PaintError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        Self::from_surface(&instance, surface, width, height)
    }

    /// Creates a renderer presenting to a winit window, creating the wgpu
    /// surface from the same instance used to request the adapter.
    ///
    /// The instance is created with the window's display handle so GLES
    /// presentation (especially Wayland) connects to the right display.
    pub fn new_for_window(
        window: std::sync::Arc<winit::window::Window>,
        width: u32,
        height: u32,
    ) -> Result<Self, PaintError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(window.clone()),
        ));
        let surface = instance
            .create_surface(window)
            .map_err(|error| PaintError::new(format!("create surface: {error}")))?;
        Self::from_surface(&instance, surface, width, height)
    }

    fn from_surface(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, PaintError> {
        let (adapter, device, queue) = request_device(instance, Some(&surface))?;
        let width = width.max(1);
        let height = height.max(1);

        let caps = surface.get_capabilities(&adapter);
        if caps.formats.is_empty() {
            return Err(PaintError::new("surface has no supported formats"));
        }
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|format| format.has_srgb_suffix())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: caps
                .present_modes
                .iter()
                .copied()
                .find(|mode| *mode == wgpu::PresentMode::Fifo)
                .unwrap_or(caps.present_modes[0]),
            desired_maximum_frame_latency: 2,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Opaque),
            view_formats: vec![],
        };

        let sampler = create_sampler(&device);
        let text_layout = create_text_layout(&device);
        let headless_pipelines =
            create_pipelines(&device, wgpu::TextureFormat::Rgba8UnormSrgb, &text_layout);
        let surface_pipelines = create_pipelines(&device, format, &text_layout);
        surface.configure(&device, &config);
        let texture_cache = TextureCache::new(&device, &queue, &sampler, &text_layout);

        Ok(Self {
            device,
            queue,
            headless_pipelines,
            surface: Some(SurfaceState {
                surface,
                config,
                pipelines: surface_pipelines,
            }),
            width,
            height,
            texture_cache,
            path_rasters: PathRasterCache::new(),
            paint_stats: PaintStats::default(),
        })
    }

    fn from_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface: Option<SurfaceState>,
        width: u32,
        height: u32,
    ) -> Result<Self, PaintError> {
        let sampler = create_sampler(&device);
        let text_layout = create_text_layout(&device);
        let headless_pipelines =
            create_pipelines(&device, wgpu::TextureFormat::Rgba8UnormSrgb, &text_layout);
        let texture_cache = TextureCache::new(&device, &queue, &sampler, &text_layout);
        Ok(Self {
            device,
            queue,
            headless_pipelines,
            surface,
            width,
            height,
            texture_cache,
            path_rasters: PathRasterCache::new(),
            paint_stats: PaintStats::default(),
        })
    }

    /// Returns accumulated paint cache statistics.
    pub fn stats(&self) -> PaintStats {
        self.paint_stats
    }

    /// Resets paint cache statistics counters to zero.
    pub fn reset_stats(&mut self) {
        self.paint_stats = PaintStats::default();
    }

    /// Updates the drawable size (physical pixels) and reconfigures the surface.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        if let Some(surface_state) = self.surface.as_mut() {
            let width = width.max(1);
            let height = height.max(1);
            surface_state.config.width = width;
            surface_state.config.height = height;
            surface_state
                .surface
                .configure(&self.device, &surface_state.config);
        }
    }

    /// Renders `scene` into an offscreen sRGB RGBA8 image.
    pub fn render_to_image(
        &mut self,
        scene: &Scene,
        text: &mut TextEngine,
        scale_factor: f32,
    ) -> Result<RgbaImage, PaintError> {
        let scale = valid_scale(scale_factor);
        let limits = self.device.limits();
        let (width, height) = physical_target_size(scene.size.width, scene.size.height, scale);
        validate_target_size(
            width,
            height,
            limits.max_texture_dimension_2d,
            "offscreen render target",
        )?;
        let (_, _) = aligned_readback_layout(width, height, limits.max_buffer_size)?;

        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("trel-offscreen-target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = target.create_view(&texture_view_descriptor());

        let image = render_scene_into(
            &self.device,
            &self.queue,
            &self.headless_pipelines,
            &target,
            &view,
            width,
            height,
            scene,
            text,
            scale,
            true,
            &mut self.texture_cache,
            &mut self.path_rasters,
            &mut self.paint_stats,
        )?;
        image.ok_or_else(|| PaintError::new("offscreen readback did not produce pixels"))
    }

    /// Renders `scene` into the currently configured window surface and presents it.
    pub fn render_to_surface(
        &mut self,
        scene: &Scene,
        text: &mut TextEngine,
        scale_factor: f32,
    ) -> Result<(), PaintError> {
        const MAX_ACQUIRE_ATTEMPTS: u32 = 3;
        let scale = valid_scale(scale_factor);
        if self.surface.is_none() {
            return Err(PaintError::new("renderer has no surface"));
        }
        let mut frame = None;
        let mut last_status = "unavailable";
        for attempt in 0..MAX_ACQUIRE_ATTEMPTS {
            let Some(surface_state) = self.surface.as_mut() else {
                return Err(PaintError::new("renderer has no surface"));
            };
            if surface_state.config.width == 0 || surface_state.config.height == 0 {
                return Err(PaintError::new("surface has zero size"));
            }
            match surface_state.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(acquired)
                | wgpu::CurrentSurfaceTexture::Suboptimal(acquired) => {
                    frame = Some(acquired);
                    break;
                }
                wgpu::CurrentSurfaceTexture::Outdated => {
                    last_status = "outdated";
                    surface_state
                        .surface
                        .configure(&self.device, &surface_state.config);
                }
                wgpu::CurrentSurfaceTexture::Lost => {
                    last_status = "lost";
                    surface_state
                        .surface
                        .configure(&self.device, &surface_state.config);
                }
                wgpu::CurrentSurfaceTexture::Timeout => {
                    return Err(PaintError::new("surface acquire timed out"));
                }
                wgpu::CurrentSurfaceTexture::Occluded => {
                    return Err(PaintError::new("surface occluded"));
                }
                wgpu::CurrentSurfaceTexture::Validation => {
                    return Err(PaintError::new("surface validation error"));
                }
            }
            if attempt + 1 == MAX_ACQUIRE_ATTEMPTS {
                return Err(PaintError::new(format!(
                    "surface {last_status}; reconfigured {MAX_ACQUIRE_ATTEMPTS} times without a frame"
                )));
            }
        }
        let Some(frame) = frame else {
            return Err(PaintError::new(format!(
                "surface {last_status}; no frame acquired"
            )));
        };
        let Some(surface_state) = self.surface.as_ref() else {
            return Err(PaintError::new("renderer has no surface"));
        };
        let width = surface_state.config.width;
        let height = surface_state.config.height;
        let view = frame.texture.create_view(&texture_view_descriptor());
        render_scene_into(
            &self.device,
            &self.queue,
            &surface_state.pipelines,
            &frame.texture,
            &view,
            width,
            height,
            scene,
            text,
            scale,
            false,
            &mut self.texture_cache,
            &mut self.path_rasters,
            &mut self.paint_stats,
        )?;
        drop(view);
        self.queue.present(frame);
        Ok(())
    }
}

/// Convenience helper: headless render one scene to an RGBA image.
pub fn render_scene_to_image(
    scene: &Scene,
    text: &mut TextEngine,
    scale_factor: f32,
) -> Result<RgbaImage, PaintError> {
    let mut renderer = WgpuRenderer::new()?;
    renderer.render_to_image(scene, text, scale_factor)
}

fn valid_scale(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

/// Physical pixel dimensions of a render target, at least 1x1 and saturated to
/// `u32` so extreme scene sizes/scales are reported by validation instead of
/// wrapping.
fn physical_target_size(width: f32, height: f32, scale: f32) -> (u32, u32) {
    let scale = f64::from(valid_scale(scale));
    let to_px = |value: f32| -> u32 {
        let physical = (f64::from(value) * scale).round();
        if !physical.is_finite() || physical < 1.0 {
            1
        } else if physical >= f64::from(u32::MAX) {
            u32::MAX
        } else {
            physical as u32
        }
    };
    (to_px(width), to_px(height))
}

fn validate_target_size(
    width: u32,
    height: u32,
    max_dimension: u32,
    what: &str,
) -> Result<(), PaintError> {
    if width == 0 || height == 0 {
        return Err(PaintError::new(format!("{what} has zero size")));
    }
    if width > max_dimension || height > max_dimension {
        return Err(PaintError::new(format!(
            "{what} {width}x{height} exceeds device max_texture_dimension_2d {max_dimension}"
        )));
    }
    Ok(())
}

/// Computes the 256-byte-aligned readback stride and total buffer size,
/// rejecting buffers larger than the device's `max_buffer_size`.
fn aligned_readback_layout(
    width: u32,
    height: u32,
    max_buffer_size: u64,
) -> Result<(u32, u64), PaintError> {
    let unpadded = u64::from(width)
        .checked_mul(4)
        .ok_or_else(|| PaintError::new("readback width overflow"))?;
    let align = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let padded = unpadded
        .checked_add(align - 1)
        .map(|value| value / align * align)
        .ok_or_else(|| PaintError::new("readback stride overflow"))?;
    let bytes_per_row =
        u32::try_from(padded).map_err(|_| PaintError::new("readback stride exceeds u32"))?;
    let size = padded
        .checked_mul(u64::from(height))
        .ok_or_else(|| PaintError::new("readback buffer size overflow"))?;
    if size > max_buffer_size {
        return Err(PaintError::new(format!(
            "offscreen readback buffer for {width}x{height} RGBA requires {size} bytes, exceeding device max_buffer_size {max_buffer_size}"
        )));
    }
    Ok((bytes_per_row, size))
}

fn texture_view_descriptor() -> wgpu::TextureViewDescriptor<'static> {
    wgpu::TextureViewDescriptor {
        label: Some("trel-view"),
        format: None,
        dimension: Some(wgpu::TextureViewDimension::D2),
        usage: None,
        aspect: wgpu::TextureAspect::All,
        base_mip_level: 0,
        mip_level_count: Some(1),
        base_array_layer: 0,
        array_layer_count: Some(1),
        swizzle: wgpu::TextureComponentSwizzle::default(),
    }
}

fn create_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("trel-text-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    })
}

fn create_text_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("trel-text-bind-group-layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn create_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    text_layout: &wgpu::BindGroupLayout,
) -> Pipelines {
    let rect_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("trel-rect-shader"),
        source: wgpu::ShaderSource::Wgsl(RECT_SHADER.into()),
    });
    let text_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("trel-text-shader"),
        source: wgpu::ShaderSource::Wgsl(TEXT_SHADER.into()),
    });

    let rect_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("trel-rect-pipeline-layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let text_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("trel-text-pipeline-layout"),
        bind_group_layouts: &[Some(text_layout)],
        immediate_size: 0,
    });

    let rect_target = wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    };
    let text_target = wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    };

    let rect = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("trel-rect-pipeline"),
        layout: Some(&rect_layout),
        vertex: wgpu::VertexState {
            module: &rect_shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<RectInstance>() as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &RECT_ATTRS,
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &rect_shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(rect_target)],
        }),
        multiview_mask: None,
        cache: None,
    });

    let text = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("trel-text-pipeline"),
        layout: Some(&text_pipeline_layout),
        vertex: wgpu::VertexState {
            module: &text_shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<TextVertex>() as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &TEXT_ATTRS,
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &text_shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(text_target)],
        }),
        multiview_mask: None,
        cache: None,
    });

    Pipelines { rect, text }
}

fn request_device(
    instance: &wgpu::Instance,
    compatible_surface: Option<&wgpu::Surface<'static>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), PaintError> {
    let options = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        force_fallback_adapter: false,
        compatible_surface,
        apply_limit_buckets: false,
    };
    let adapter = match pollster::block_on(instance.request_adapter(&options)) {
        Ok(adapter) => adapter,
        Err(_) => {
            let fallback = wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..options
            };
            pollster::block_on(instance.request_adapter(&fallback))
                .map_err(|error| PaintError::new(format!("no wgpu adapter available: {error}")))?
        }
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("trel-render-wgpu"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        default_queue: wgpu::QueueDescriptor {
            label: Some("trel-render-wgpu-queue"),
        },
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::default(),
        trace: wgpu::Trace::Off,
    }))
    .map_err(|error| PaintError::new(format!("wgpu device request failed: {error}")))?;
    Ok((adapter, device, queue))
}

#[derive(Clone)]
struct CopyTarget {
    buffer: wgpu::Buffer,
    bytes_per_row: u32,
    height: u32,
    width: u32,
}

enum DrawStep {
    Rects {
        start: u32,
        count: u32,
    },
    Textured {
        binding: TextureBinding,
        start: u32,
        count: u32,
    },
}

struct PreparedQuad {
    binding: TextureBinding,
    vertices: [TextVertex; 6],
}

fn push_prepared_quad(
    steps: &mut Vec<DrawStep>,
    quad_vertices: &mut Vec<TextVertex>,
    binding: TextureBinding,
    vertices: [TextVertex; 6],
) {
    let vertex_start = quad_vertices.len() as u32;
    let vertex_count = vertices.len() as u32;
    quad_vertices.extend_from_slice(&vertices);
    if let Some(DrawStep::Textured {
        binding: last_binding,
        start,
        count,
    }) = steps.last_mut()
    {
        if *last_binding == binding && *start + *count == vertex_start {
            *count += vertex_count;
            return;
        }
    }
    steps.push(DrawStep::Textured {
        binding,
        start: vertex_start,
        count: vertex_count,
    });
}

#[allow(clippy::too_many_arguments)]
fn render_scene_into(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipelines: &Pipelines,
    target_texture: &wgpu::Texture,
    target_view: &wgpu::TextureView,
    target_w: u32,
    target_h: u32,
    scene: &Scene,
    text: &mut TextEngine,
    scale: f32,
    readback: bool,
    cache: &mut TextureCache,
    path_rasters: &mut PathRasterCache,
    stats: &mut PaintStats,
) -> Result<Option<RgbaImage>, PaintError> {
    if target_w == 0 || target_h == 0 {
        return Err(PaintError::new("render target has zero size"));
    }
    cache.begin_frame();
    let target_w_f = target_w as f32;
    let target_h_f = target_h as f32;

    let mut rect_instances: Vec<RectInstance> = Vec::new();
    let mut steps: Vec<DrawStep> = Vec::new();
    let mut quad_vertices: Vec<TextVertex> = Vec::new();

    // Stable sort by z-index: scene builders already emit sorted commands, and
    // sorting here makes hand-built scenes honor z-order too.
    let mut ordered: Vec<&SceneCommand> = scene.commands.iter().collect();
    ordered.sort_by_key(|command| command.z_index());
    for command in ordered {
        match command {
            SceneCommand::Rect(cmd) => {
                let before = rect_instances.len();
                push_rect_instances(&mut rect_instances, cmd, scale, target_w_f, target_h_f);
                push_rect_step(&mut steps, before, rect_instances.len());
            }
            SceneCommand::Gradient(cmd) => {
                let before = rect_instances.len();
                push_gradient_instance(&mut rect_instances, cmd, scale, target_w_f, target_h_f);
                push_rect_step(&mut steps, before, rect_instances.len());
            }
            SceneCommand::Text(cmd) => {
                if let Some(prepared) = prepare_text(
                    cmd, scene, text, scale, target_w_f, target_h_f, cache, stats,
                ) {
                    push_prepared_quad(
                        &mut steps,
                        &mut quad_vertices,
                        prepared.binding,
                        prepared.vertices,
                    );
                }
            }
            SceneCommand::Image(cmd) => {
                if let Some(prepared) =
                    prepare_image(cmd, scene, scale, target_w_f, target_h_f, cache, stats)
                {
                    push_prepared_quad(
                        &mut steps,
                        &mut quad_vertices,
                        prepared.binding,
                        prepared.vertices,
                    );
                }
            }
            SceneCommand::Path(cmd) => {
                if let Some(prepared) = prepare_path(
                    cmd,
                    scene,
                    scale,
                    target_w_f,
                    target_h_f,
                    cache,
                    path_rasters,
                    stats,
                ) {
                    push_prepared_quad(
                        &mut steps,
                        &mut quad_vertices,
                        prepared.binding,
                        prepared.vertices,
                    );
                }
            }
        }
    }

    let rect_buffer = if rect_instances.is_empty() {
        None
    } else {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("trel-rect-instances"),
            size: std::mem::size_of_val(rect_instances.as_slice()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&rect_instances));
        Some(buffer)
    };

    let quad_buffer = if quad_vertices.is_empty() {
        None
    } else {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("trel-quad-vertices"),
            size: std::mem::size_of_val(quad_vertices.as_slice()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&quad_vertices));
        Some(buffer)
    };

    let copy_target = if readback {
        let (bytes_per_row, size) =
            aligned_readback_layout(target_w, target_h, device.limits().max_buffer_size)?;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("trel-readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Some(CopyTarget {
            buffer,
            bytes_per_row,
            width: target_w,
            height: target_h,
        })
    } else {
        None
    };

    let clear = scene.background.to_linear();
    let clear_color = wgpu::Color {
        r: f64::from(clear[0]),
        g: f64::from(clear[1]),
        b: f64::from(clear[2]),
        a: f64::from(clear[3]),
    };

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("trel-scene-encoder"),
    });

    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("trel-scene-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear_color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_scissor_rect(0, 0, target_w, target_h);
        for step in &steps {
            match step {
                DrawStep::Rects { start, count } => {
                    let Some(buffer) = rect_buffer.as_ref() else {
                        continue;
                    };
                    pass.set_pipeline(&pipelines.rect);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..6, *start..*start + *count);
                }
                DrawStep::Textured {
                    binding,
                    start,
                    count,
                } => {
                    let Some(buffer) = quad_buffer.as_ref() else {
                        continue;
                    };
                    let bind_group = match binding {
                        TextureBinding::Atlas(page) => {
                            let Some(bind_group) = cache.atlas_bind_group(*page) else {
                                continue;
                            };
                            bind_group
                        }
                        TextureBinding::Standalone(index) => {
                            let Some(bind_group) = cache.standalone_bind_group(*index) else {
                                continue;
                            };
                            bind_group
                        }
                    };
                    pass.set_pipeline(&pipelines.text);
                    pass.set_bind_group(0, bind_group, &[]);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(*start..*start + *count, 0..1);
                }
            }
        }
    }

    if let Some(copy) = copy_target.as_ref() {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: target_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &copy.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(copy.bytes_per_row),
                    rows_per_image: Some(copy.height),
                },
            },
            wgpu::Extent3d {
                width: copy.width,
                height: copy.height,
                depth_or_array_layers: 1,
            },
        );
    }

    queue.submit(Some(encoder.finish()));

    let image = if let Some(copy) = copy_target {
        let slice = copy.buffer.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| PaintError::new(format!("wgpu poll failed: {error}")))?;
        let map_result = receiver
            .recv()
            .map_err(|_| PaintError::new("wgpu map callback dropped"))?;
        map_result.map_err(|error| PaintError::new(format!("wgpu buffer map failed: {error}")))?;

        let mut pixels = vec![0u8; (copy.width as usize) * (copy.height as usize) * 4];
        {
            let mapped = slice
                .get_mapped_range()
                .map_err(|error| PaintError::new(format!("wgpu mapped range failed: {error}")))?;
            let row_bytes = (copy.width as usize) * 4;
            let stride = copy.bytes_per_row as usize;
            for row in 0..copy.height as usize {
                let src_start = row * stride;
                let dst_start = row * row_bytes;
                if let (Some(src), Some(dst)) = (
                    mapped.get(src_start..src_start + row_bytes),
                    pixels.get_mut(dst_start..dst_start + row_bytes),
                ) {
                    dst.copy_from_slice(src);
                }
            }
        }
        copy.buffer.unmap();
        Some(RgbaImage {
            width: copy.width,
            height: copy.height,
            pixels,
        })
    } else {
        None
    };

    Ok(image)
}

fn push_rect_step(steps: &mut Vec<DrawStep>, before: usize, after: usize) {
    if after <= before {
        return;
    }
    let added = (after - before) as u32;
    if let Some(DrawStep::Rects { start, count }) = steps.last_mut() {
        if *start + *count == before as u32 {
            *count += added;
            return;
        }
    }
    steps.push(DrawStep::Rects {
        start: before as u32,
        count: added,
    });
}

fn physical_clip(clip: Option<Rect>, scale: f32, target_w: f32, target_h: f32) -> Option<[f32; 4]> {
    match clip {
        Some(clip) => {
            let x = clip.x * scale;
            let y = clip.y * scale;
            let w = clip.width * scale;
            let h = clip.height * scale;
            if w <= 0.0 || h <= 0.0 {
                None
            } else {
                Some([x, y, w, h])
            }
        }
        None => Some([0.0, 0.0, target_w, target_h]),
    }
}

fn scaled_radii(radii: [f32; 4], scale: f32) -> [f32; 4] {
    let mut out = [0.0; 4];
    for (dst, value) in out.iter_mut().zip(radii) {
        *dst = if value.is_finite() {
            (value.max(0.0) * scale).max(0.0)
        } else {
            0.0
        };
    }
    out
}

fn push_rect_instances(
    out: &mut Vec<RectInstance>,
    cmd: &RectCommand,
    scale: f32,
    target_w: f32,
    target_h: f32,
) {
    if cmd.rect.is_empty() {
        return;
    }
    let opacity = cmd.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let Some(clip) = physical_clip(cmd.clip, scale, target_w, target_h) else {
        return;
    };
    if let Some(clipped) = cmd.rect.intersect(Rect::new(
        clip[0] / scale,
        clip[1] / scale,
        clip[2] / scale,
        clip[3] / scale,
    )) {
        if clipped.is_empty() {
            return;
        }
    } else {
        return;
    }

    let rect = [
        cmd.rect.x * scale,
        cmd.rect.y * scale,
        cmd.rect.width * scale,
        cmd.rect.height * scale,
    ];
    let radii = scaled_radii(cmd.radii.to_array(), scale);

    if let Some(shadow) = &cmd.shadow {
        let expand = (shadow.spread + shadow.blur * 0.5) * scale;
        let shadow_rect = [
            rect[0] + shadow.offset_x * scale - expand,
            rect[1] + shadow.offset_y * scale - expand,
            rect[2] + expand * 2.0,
            rect[3] + expand * 2.0,
        ];
        if shadow_rect[2] > 0.0 && shadow_rect[3] > 0.0 {
            let lin = shadow.color.to_linear();
            let mut instance = RectInstance::blank(shadow_rect, clip, [target_w, target_h]);
            instance.fill = lin;
            for (radius, value) in instance.radii.iter_mut().zip(radii) {
                *radius = (value + expand).max(0.0);
            }
            instance.params = [0.0, 0.0, opacity, 0.0];
            instance.params2 = [2.0, shadow.blur * scale, target_w, target_h];
            out.push(instance);
        }
    }

    let has_fill = cmd.fill.is_some();
    let has_border = cmd.border.as_ref().is_some_and(|border| border.width > 0.0);
    if !has_fill && !has_border {
        return;
    }

    let mut instance = RectInstance::blank(rect, clip, [target_w, target_h]);
    instance.radii = radii;
    if let Some(fill) = cmd.fill {
        instance.fill = fill.to_linear();
    }
    let mut border_width = 0.0;
    if let Some(border) = &cmd.border {
        border_width = (border.width * scale).max(0.0);
        instance.btop = border.colors[0].to_linear();
        instance.bright = border.colors[1].to_linear();
        instance.bbottom = border.colors[2].to_linear();
        instance.bleft = border.colors[3].to_linear();
    }
    instance.params = [0.0, border_width, opacity, 0.0];
    instance.params2 = [0.0, 0.0, target_w, target_h];
    out.push(instance);
}

fn mix_linear(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    let mut out = [0.0; 4];
    for (index, value) in out.iter_mut().enumerate() {
        *value = a[index] + (b[index] - a[index]) * t;
    }
    out
}

/// Evaluates the piecewise-linear gradient at `t` in linear color space.
fn eval_linear_gradient(stops: &[([f32; 4], f32)], t: f32) -> [f32; 4] {
    let Some(first) = stops.first() else {
        return [0.0; 4];
    };
    if t <= first.1 {
        return first.0;
    }
    for pair in stops.windows(2) {
        let (c0, p0) = pair[0];
        let (c1, p1) = pair[1];
        if t <= p1 {
            let span = p1 - p0;
            let f = if span > 0.00001 {
                ((t - p0) / span).clamp(0.0, 1.0)
            } else {
                1.0
            };
            return mix_linear(c0, c1, f);
        }
    }
    stops.last().map(|(color, _)| *color).unwrap_or([0.0; 4])
}

/// Normalizes gradient stops into at most four linear-space stops.
///
/// Stops are sorted by clamped position. Gradients with more than four stops
/// are deterministically resampled at `0`, `1/3`, `2/3` and `1`.
fn linear_gradient_stops(stops: &[GradientStopSpec]) -> Option<([[f32; 4]; 4], [f32; 4], f32)> {
    if stops.is_empty() {
        return None;
    }
    let mut source: Vec<([f32; 4], f32)> = stops
        .iter()
        .map(|stop| {
            let position = if stop.position.is_finite() {
                stop.position.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (stop.color.to_linear(), position)
        })
        .collect();
    source.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let selected: Vec<([f32; 4], f32)> = if source.len() > 4 {
        [0.0f32, 1.0 / 3.0, 2.0 / 3.0, 1.0]
            .iter()
            .map(|&t| (eval_linear_gradient(&source, t), t))
            .collect()
    } else {
        source
    };
    let mut colors = [[0.0f32; 4]; 4];
    let mut positions = [0.0f32; 4];
    for (index, (color, position)) in selected.iter().enumerate() {
        colors[index] = *color;
        positions[index] = *position;
    }
    Some((colors, positions, selected.len() as f32))
}

fn push_gradient_instance(
    out: &mut Vec<RectInstance>,
    cmd: &GradientCommand,
    scale: f32,
    target_w: f32,
    target_h: f32,
) {
    if cmd.rect.is_empty() {
        return;
    }
    let opacity = cmd.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let Some((colors, positions, count)) = linear_gradient_stops(&cmd.stops) else {
        return;
    };
    let Some(clip) = physical_clip(cmd.clip, scale, target_w, target_h) else {
        return;
    };
    let rect = [
        cmd.rect.x * scale,
        cmd.rect.y * scale,
        cmd.rect.width * scale,
        cmd.rect.height * scale,
    ];
    let mut instance = RectInstance::blank(rect, clip, [target_w, target_h]);
    instance.fill = colors[0];
    instance.fill2 = colors[1];
    instance.btop = colors[2];
    instance.bright = colors[3];
    instance.bbottom = positions;
    instance.radii = scaled_radii(cmd.radii.to_array(), scale);
    instance.params = [count, 0.0, opacity, cmd.angle_deg];
    instance.params2 = [1.0, 0.0, target_w, target_h];
    out.push(instance);
}

#[allow(clippy::too_many_arguments)]
fn clip_scissor(
    clip: Option<Rect>,
    rect: Rect,
    scene: &Scene,
    scale: f32,
    target_w: f32,
    target_h: f32,
) -> Option<[u32; 4]> {
    let clip_logical =
        clip.unwrap_or_else(|| Rect::new(0.0, 0.0, scene.size.width, scene.size.height));
    if clip_logical.is_empty() || rect.intersect(clip_logical).is_none() {
        return None;
    }
    let cx0 = (clip_logical.x * scale).floor().clamp(0.0, target_w);
    let cy0 = (clip_logical.y * scale).floor().clamp(0.0, target_h);
    let cx1 = ((clip_logical.x + clip_logical.width) * scale)
        .ceil()
        .clamp(0.0, target_w);
    let cy1 = ((clip_logical.y + clip_logical.height) * scale)
        .ceil()
        .clamp(0.0, target_h);
    if cx1 <= cx0 || cy1 <= cy0 {
        return None;
    }
    Some([
        cx0 as u32,
        cy0 as u32,
        (cx1 - cx0) as u32,
        (cy1 - cy0) as u32,
    ])
}

fn scissor_clip([sx, sy, sw, sh]: [u32; 4]) -> [f32; 4] {
    [sx as f32, sy as f32, (sx + sw) as f32, (sy + sh) as f32]
}

fn hash_f32(hasher: &mut DefaultHasher, value: f32) {
    value.to_bits().hash(hasher);
}

fn hash_point(hasher: &mut DefaultHasher, point: crate::types::Point) {
    hash_f32(hasher, point.x);
    hash_f32(hasher, point.y);
}

fn hash_color(hasher: &mut DefaultHasher, color: Color) {
    hash_f32(hasher, color.r);
    hash_f32(hasher, color.g);
    hash_f32(hasher, color.b);
    hash_f32(hasher, color.a);
}

fn hash_text_style(hasher: &mut DefaultHasher, style: &TextStyleSpec) {
    for family in &style.families {
        family.hash(hasher);
    }
    0xffu8.hash(hasher);
    hash_f32(hasher, style.size);
    style.weight.hash(hasher);
    hash_f32(hasher, style.line_height);
    hash_f32(hasher, style.letter_spacing);
    style.italic.hash(hasher);
    (style.text_align as u8).hash(hasher);
    match style.text_transform {
        TextTransform::None => 0u8.hash(hasher),
        TextTransform::Uppercase => 1u8.hash(hasher),
        TextTransform::Lowercase => 2u8.hash(hasher),
        TextTransform::Capitalize => 3u8.hash(hasher),
    }
    style.underline.hash(hasher);
    match style.truncate {
        None => 0u8.hash(hasher),
        Some(Truncate::Ellipsis) => 1u8.hash(hasher),
        Some(Truncate::Clamp(lines)) => {
            2u8.hash(hasher);
            lines.hash(hasher);
        }
    }
    hash_color(hasher, style.color);
}

fn text_texture_key(cmd: &TextCommand, raster_width: f32, raster_height: f32, scale: f32) -> u64 {
    let mut hasher = DefaultHasher::new();
    1u8.hash(&mut hasher);
    cmd.text.hash(&mut hasher);
    hash_text_style(&mut hasher, &cmd.style);
    hash_f32(&mut hasher, raster_width);
    hash_f32(&mut hasher, raster_height);
    hash_f32(&mut hasher, scale);
    hasher.finish()
}

/// Stable key for the GPU image texture cache.
///
/// The key combines the `Arc<RgbaImage>` allocation address with dimensions
/// and pixel-buffer length instead of hashing every pixel each frame. Images
/// returned by [`crate::content`] and [`crate::icons`] reuse the same `Arc`
/// across frames, so repeated frames hit the cache. The only theoretical
/// collision is allocator reuse of the same address for a different image of
/// identical dimensions and length after the previous `Arc` was dropped; in
/// practice cached `Arc`s stay alive while their textures are reused.
fn image_texture_key(image: &Arc<RgbaImage>, expected: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    2u8.hash(&mut hasher);
    (Arc::as_ptr(image) as usize).hash(&mut hasher);
    image.width.hash(&mut hasher);
    image.height.hash(&mut hasher);
    image.pixels.len().hash(&mut hasher);
    expected.hash(&mut hasher);
    hasher.finish()
}

fn path_texture_key(cmd: &PathCommand, scale: f32) -> u64 {
    let mut hasher = DefaultHasher::new();
    3u8.hash(&mut hasher);
    PATH_TEXTURE_KEY_VERSION.hash(&mut hasher);
    cmd.ops.len().hash(&mut hasher);
    for op in &cmd.ops {
        match *op {
            PathOp::MoveTo(point) => {
                0u8.hash(&mut hasher);
                hash_point(&mut hasher, point);
            }
            PathOp::LineTo(point) => {
                1u8.hash(&mut hasher);
                hash_point(&mut hasher, point);
            }
            PathOp::CubicTo { c1, c2, to } => {
                2u8.hash(&mut hasher);
                hash_point(&mut hasher, c1);
                hash_point(&mut hasher, c2);
                hash_point(&mut hasher, to);
            }
            PathOp::Close => 3u8.hash(&mut hasher),
        }
    }
    hash_f32(&mut hasher, cmd.rect.width);
    hash_f32(&mut hasher, cmd.rect.height);
    hash_f32(&mut hasher, scale);
    match cmd.fill {
        Some(color) => {
            1u8.hash(&mut hasher);
            hash_color(&mut hasher, color);
        }
        None => 0u8.hash(&mut hasher),
    }
    match cmd.stroke {
        Some((width, color)) => {
            1u8.hash(&mut hasher);
            hash_f32(&mut hasher, width);
            hash_color(&mut hasher, color);
        }
        None => 0u8.hash(&mut hasher),
    }
    hasher.finish()
}

fn quad_vertices(
    rect: Rect,
    uv_rect: [f32; 4],
    opacity: f32,
    scale: f32,
    target_w: f32,
    target_h: f32,
    clip: [f32; 4],
) -> [TextVertex; 6] {
    let x0 = rect.x * scale;
    let y0 = rect.y * scale;
    let x1 = (rect.x + rect.width) * scale;
    let y1 = (rect.y + rect.height) * scale;
    let nx0 = (x0 / target_w) * 2.0 - 1.0;
    let nx1 = (x1 / target_w) * 2.0 - 1.0;
    let ny0 = 1.0 - (y0 / target_h) * 2.0;
    let ny1 = 1.0 - (y1 / target_h) * 2.0;
    let [u0, v0, u1, v1] = uv_rect;
    [
        TextVertex {
            pos: [nx0, ny0],
            uv: [u0, v0],
            opacity,
            clip,
        },
        TextVertex {
            pos: [nx1, ny0],
            uv: [u1, v0],
            opacity,
            clip,
        },
        TextVertex {
            pos: [nx0, ny1],
            uv: [u0, v1],
            opacity,
            clip,
        },
        TextVertex {
            pos: [nx0, ny1],
            uv: [u0, v1],
            opacity,
            clip,
        },
        TextVertex {
            pos: [nx1, ny0],
            uv: [u1, v0],
            opacity,
            clip,
        },
        TextVertex {
            pos: [nx1, ny1],
            uv: [u1, v1],
            opacity,
            clip,
        },
    ]
}

#[allow(clippy::too_many_arguments)]
fn prepare_text(
    cmd: &TextCommand,
    scene: &Scene,
    text: &mut TextEngine,
    scale: f32,
    target_w: f32,
    target_h: f32,
    cache: &mut TextureCache,
    stats: &mut PaintStats,
) -> Option<PreparedQuad> {
    if cmd.text.is_empty() || cmd.rect.is_empty() {
        return None;
    }
    let opacity = cmd.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return None;
    }
    let scissor = clip_scissor(cmd.clip, cmd.rect, scene, scale, target_w, target_h)?;
    // Taffy rounds measured text sizes to whole logical pixels (flooring a
    // 155.14px line to 155px), so rasterizing at exactly the box width would
    // re-wrap the final word. Rasterize one extra logical pixel in each axis
    // and sample only the original rect via the quad UVs below.
    let raster_width = cmd.rect.width + 1.0;
    let render_height =
        if cmd.rect.height > (cmd.style.size * cmd.style.line_height.max(1.0) * 4.0).max(1.0) {
            let metrics = text.measure(&cmd.text, &cmd.style, Some(raster_width));
            if metrics.height.is_finite() && metrics.height > 0.0 {
                cmd.rect.height.min(metrics.height.ceil().max(1.0))
            } else {
                cmd.rect.height
            }
        } else {
            cmd.rect.height
        };
    let raster_height = render_height + 1.0;
    let key = text_texture_key(cmd, raster_width, raster_height, scale);
    let texture = if let Some(texture) = cache.lookup(key) {
        stats.text_cache_hits += 1;
        texture
    } else {
        stats.text_cache_misses += 1;
        let image: TextImage =
            text.rasterize(&cmd.text, &cmd.style, raster_width, raster_height, scale);
        if image.width == 0 || image.height == 0 {
            return None;
        }
        let expected = (image.width as usize)
            .checked_mul(image.height as usize)?
            .checked_mul(4)?;
        if image.pixels.len() < expected {
            return None;
        }
        cache.insert(key, image.width, image.height, &image.pixels[..expected])?
    };

    let [u0, v0, u1, v1] = cache.uv(texture);
    let u_max = u0 + (u1 - u0) * (cmd.rect.width / raster_width).clamp(0.0, 1.0);
    let v_max = v0 + (v1 - v0) * (render_height / raster_height).clamp(0.0, 1.0);
    let mut quad_rect = cmd.rect;
    quad_rect.height = render_height;
    Some(PreparedQuad {
        binding: texture.binding(),
        vertices: quad_vertices(
            quad_rect,
            [u0, v0, u_max, v_max],
            opacity,
            scale,
            target_w,
            target_h,
            scissor_clip(scissor),
        ),
    })
}

#[allow(clippy::too_many_arguments)]
fn prepare_image(
    cmd: &ImageCommand,
    scene: &Scene,
    scale: f32,
    target_w: f32,
    target_h: f32,
    cache: &mut TextureCache,
    stats: &mut PaintStats,
) -> Option<PreparedQuad> {
    if cmd.rect.is_empty() {
        return None;
    }
    let opacity = cmd.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return None;
    }
    let width = cmd.image.width;
    let height = cmd.image.height;
    if width == 0 || height == 0 {
        return None;
    }
    let scissor = clip_scissor(cmd.clip, cmd.rect, scene, scale, target_w, target_h)?;

    let max_texture_dimension = cache.max_texture_dimension();
    if width > max_texture_dimension || height > max_texture_dimension {
        // Skip images the device cannot allocate instead of panicking in wgpu.
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if cmd.image.pixels.len() < expected {
        return None;
    }
    let key = image_texture_key(&cmd.image, expected);
    let texture = if let Some(texture) = cache.lookup(key) {
        stats.image_cache_hits += 1;
        texture
    } else {
        stats.image_cache_misses += 1;
        cache.insert(key, width, height, &cmd.image.pixels[..expected])?
    };

    let uv = cache.uv(texture);
    Some(PreparedQuad {
        binding: texture.binding(),
        vertices: quad_vertices(
            cmd.rect,
            uv,
            opacity,
            scale,
            target_w,
            target_h,
            scissor_clip(scissor),
        ),
    })
}

#[allow(clippy::too_many_arguments)]
fn prepare_path(
    cmd: &PathCommand,
    scene: &Scene,
    scale: f32,
    target_w: f32,
    target_h: f32,
    cache: &mut TextureCache,
    path_rasters: &mut PathRasterCache,
    stats: &mut PaintStats,
) -> Option<PreparedQuad> {
    if cmd.rect.is_empty() {
        return None;
    }
    if !cmd.rect.x.is_finite()
        || !cmd.rect.y.is_finite()
        || !cmd.rect.width.is_finite()
        || !cmd.rect.height.is_finite()
    {
        return None;
    }
    if cmd.ops.is_empty() || cmd.ops.len() > MAX_PATH_OPS || !path_ops_finite(&cmd.ops) {
        return None;
    }
    let opacity = cmd.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return None;
    }
    let has_fill = cmd.fill.is_some_and(|color| color.a > 0.0);
    let has_stroke = cmd
        .stroke
        .is_some_and(|(width, color)| width.is_finite() && width > 0.0 && color.a > 0.0);
    if !has_fill && !has_stroke {
        return None;
    }
    let scissor = clip_scissor(cmd.clip, cmd.rect, scene, scale, target_w, target_h)?;
    let max_texture_dimension = cache.max_texture_dimension();
    path_raster_size(cmd, scale, max_texture_dimension)?;
    let key = path_texture_key(cmd, scale);
    let texture = if let Some(texture) = cache.lookup(key) {
        stats.path_cache_hits += 1;
        texture
    } else {
        stats.path_cache_misses += 1;
        let image = if let Some(cached) = path_rasters.get(key) {
            cached
        } else {
            let image = rasterize_path_command(cmd, scale, max_texture_dimension)?;
            path_rasters.insert(key, image.clone());
            image
        };
        if image.width == 0
            || image.height == 0
            || image.width > max_texture_dimension
            || image.height > max_texture_dimension
        {
            return None;
        }
        let expected = (image.width as usize)
            .checked_mul(image.height as usize)?
            .checked_mul(4)?;
        if image.pixels.len() < expected {
            return None;
        }
        cache.insert(key, image.width, image.height, &image.pixels[..expected])?
    };

    let uv = cache.uv(texture);
    Some(PreparedQuad {
        binding: texture.binding(),
        vertices: quad_vertices(
            cmd.rect,
            uv,
            opacity,
            scale,
            target_w,
            target_h,
            scissor_clip(scissor),
        ),
    })
}

fn path_pixel_dimension(logical: f32, scale: f32, max_dimension: u32) -> Option<u32> {
    if !logical.is_finite() || !scale.is_finite() || logical <= 0.0 || scale <= 0.0 {
        return None;
    }
    let physical = (f64::from(logical) * f64::from(scale)).ceil();
    if !physical.is_finite() {
        return None;
    }
    if physical < 1.0 {
        return Some(1);
    }
    if physical > f64::from(max_dimension) {
        return None;
    }
    Some(physical as u32)
}

fn path_ops_finite(ops: &[PathOp]) -> bool {
    ops.iter().all(|op| match *op {
        PathOp::MoveTo(point) | PathOp::LineTo(point) => point.x.is_finite() && point.y.is_finite(),
        PathOp::CubicTo { c1, c2, to } => {
            c1.x.is_finite()
                && c1.y.is_finite()
                && c2.x.is_finite()
                && c2.y.is_finite()
                && to.x.is_finite()
                && to.y.is_finite()
        }
        PathOp::Close => true,
    })
}

/// Physical raster dimensions for a path, enforcing device texture limits and
/// the per-path pixel budget before any allocation.
fn path_raster_size(cmd: &PathCommand, scale: f32, max_dimension: u32) -> Option<(u32, u32)> {
    if cmd.ops.is_empty() || cmd.ops.len() > MAX_PATH_OPS {
        return None;
    }
    let width = path_pixel_dimension(cmd.rect.width, scale, max_dimension)?;
    let height = path_pixel_dimension(cmd.rect.height, scale, max_dimension)?;
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    if pixels > MAX_PATH_PIXELS {
        return None;
    }
    Some((width, height))
}

/// Software-rasterizes a vector path through tiny-skia into straight-alpha
/// sRGB RGBA8 pixels suitable for the textured-quad pipeline.
///
/// Path points are translated by `-rect.origin` and scaled by `scale`; the
/// pixmap is clamped to at least 1x1 and skipped when it exceeds
/// `max_dimension`, [`MAX_PATH_OPS`] operations or [`MAX_PATH_PIXELS`] pixels.
/// All dimensions, limits and point finiteness are validated before the
/// pixmap is allocated. tiny-skia outputs premultiplied RGBA8, which is
/// unpremultiplied here because the shader premultiplies after sampling.
fn rasterize_path_command(cmd: &PathCommand, scale: f32, max_dimension: u32) -> Option<RgbaImage> {
    if cmd.ops.is_empty() || cmd.ops.len() > MAX_PATH_OPS || !path_ops_finite(&cmd.ops) {
        return None;
    }
    if !cmd.rect.x.is_finite()
        || !cmd.rect.y.is_finite()
        || !cmd.rect.width.is_finite()
        || !cmd.rect.height.is_finite()
        || cmd.rect.is_empty()
    {
        return None;
    }
    let fill = cmd.fill.filter(|color| color.a > 0.0);
    let stroke_color = cmd
        .stroke
        .filter(|(width, color)| width.is_finite() && *width > 0.0 && color.a > 0.0);
    if fill.is_none() && stroke_color.is_none() {
        return None;
    }
    let (width, height) = path_raster_size(cmd, scale, max_dimension)?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    let mut builder = tiny_skia::PathBuilder::new();
    for op in &cmd.ops {
        match *op {
            PathOp::MoveTo(point) => {
                builder.move_to(
                    (point.x - cmd.rect.x) * scale,
                    (point.y - cmd.rect.y) * scale,
                );
            }
            PathOp::LineTo(point) => {
                builder.line_to(
                    (point.x - cmd.rect.x) * scale,
                    (point.y - cmd.rect.y) * scale,
                );
            }
            PathOp::CubicTo { c1, c2, to } => {
                builder.cubic_to(
                    (c1.x - cmd.rect.x) * scale,
                    (c1.y - cmd.rect.y) * scale,
                    (c2.x - cmd.rect.x) * scale,
                    (c2.y - cmd.rect.y) * scale,
                    (to.x - cmd.rect.x) * scale,
                    (to.y - cmd.rect.y) * scale,
                );
            }
            PathOp::Close => builder.close(),
        }
    }
    let path = builder.finish()?;

    if let Some(color) = fill {
        let mut paint = tiny_skia::Paint {
            anti_alias: true,
            ..Default::default()
        };
        let [r, g, b, a] = color.to_rgba8();
        paint.set_color_rgba8(r, g, b, a);
        pixmap.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            tiny_skia::Transform::identity(),
            None,
        );
    }
    if let Some((stroke_width, color)) = stroke_color {
        let mut paint = tiny_skia::Paint {
            anti_alias: true,
            ..Default::default()
        };
        let [r, g, b, a] = color.to_rgba8();
        paint.set_color_rgba8(r, g, b, a);
        let stroke = tiny_skia::Stroke {
            width: stroke_width * scale,
            ..Default::default()
        };
        pixmap.stroke_path(
            &path,
            &paint,
            &stroke,
            tiny_skia::Transform::identity(),
            None,
        );
    }

    let pixels = unpremultiply_rgba8(pixmap.data());
    Some(RgbaImage::new(width, height, pixels))
}

/// Converts tiny-skia's premultiplied RGBA8 pixels to straight alpha.
fn unpremultiply_rgba8(premultiplied: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(premultiplied.len());
    for pixel in premultiplied.as_chunks::<4>().0 {
        let alpha = pixel[3];
        if alpha == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let alpha32 = u32::from(alpha);
        let unpremultiply = |channel: u8| -> u8 {
            (((u32::from(channel) * 255) + alpha32 / 2) / alpha32).min(255) as u8
        };
        out.extend_from_slice(&[
            unpremultiply(pixel[0]),
            unpremultiply(pixel[1]),
            unpremultiply(pixel[2]),
            alpha,
        ]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{
        BorderSpec, GradientCommand, GradientStopSpec, ImageCommand, RectCommand, Scene,
        SceneCommand, TextCommand,
    };
    use crate::text::TextStyleSpec;
    use crate::types::{Color, PathCommand, PathOp, Point, Radii, Size};

    fn headless() -> Option<WgpuRenderer> {
        WgpuRenderer::new().ok()
    }

    fn solid_scene(commands: Vec<SceneCommand>) -> Scene {
        Scene {
            size: Size::new(40.0, 40.0),
            background: Color::WHITE,
            commands,
        }
    }

    fn red_rect() -> RectCommand {
        RectCommand {
            rect: Rect::new(8.0, 8.0, 24.0, 24.0),
            radii: Radii::uniform(4.0),
            fill: Some(Color::new(1.0, 0.0, 0.0, 1.0)),
            border: None,
            shadow: None,
            opacity: 1.0,
            clip: None,
            z_index: 0,
        }
    }

    #[test]
    fn renders_solid_rounded_rect() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let scene = solid_scene(vec![SceneCommand::Rect(red_rect())]);
        let image = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("render");
        assert_eq!((image.width, image.height), (40, 40));
        assert_eq!(image.as_rgba().len(), 40 * 40 * 4);

        let center = image.pixel(20, 20);
        assert!(
            center[0] > 240 && center[1] < 10 && center[2] < 10,
            "{center:?}"
        );
        assert_eq!(image.pixel(0, 0), [255, 255, 255, 255]);
        // Rounded corner falls outside the 4px radius and stays background.
        let corner = image.pixel(8, 8);
        assert!(corner[0] > 240 && corner[1] > 200, "corner {corner:?}");
        // Pixels outside the rect are untouched.
        assert_eq!(image.pixel(39, 39), [255, 255, 255, 255]);
    }

    #[test]
    fn renders_solid_border_and_per_side_border() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let mut rect = red_rect();
        rect.radii = Radii::uniform(0.0);
        rect.fill = Some(Color::WHITE);
        rect.border = Some(BorderSpec {
            width: 2.0,
            colors: [Color::BLACK; 4],
        });
        let image = renderer
            .render_to_image(&solid_scene(vec![SceneCommand::Rect(rect)]), &mut text, 1.0)
            .expect("render");
        let edge = image.pixel(8, 20);
        assert!(
            edge[0] < 30 && edge[1] < 30 && edge[2] < 30,
            "edge {edge:?}"
        );
        let center = image.pixel(20, 20);
        assert_eq!(center, [255, 255, 255, 255]);

        // Bottom-only border: top edge stays white, bottom edge is dark.
        let mut bottom = red_rect();
        bottom.radii = Radii::uniform(0.0);
        bottom.fill = Some(Color::WHITE);
        bottom.border = Some(BorderSpec {
            width: 2.0,
            colors: [
                Color::TRANSPARENT,
                Color::TRANSPARENT,
                Color::BLACK,
                Color::TRANSPARENT,
            ],
        });
        let image = renderer
            .render_to_image(
                &solid_scene(vec![SceneCommand::Rect(bottom)]),
                &mut text,
                1.0,
            )
            .expect("render");
        assert_eq!(image.pixel(20, 8), [255, 255, 255, 255]);
        let bottom_edge = image.pixel(20, 30);
        assert!(
            bottom_edge[0] < 60 && bottom_edge[1] < 60 && bottom_edge[2] < 60,
            "bottom edge {bottom_edge:?}"
        );
    }

    #[test]
    fn renders_linear_gradient_horizontal_and_vertical() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let scene = solid_scene(vec![
            SceneCommand::Gradient(GradientCommand {
                rect: Rect::new(0.0, 0.0, 40.0, 20.0),
                radii: Radii::uniform(0.0),
                stops: vec![
                    GradientStopSpec {
                        color: Color::new(1.0, 0.0, 0.0, 1.0),
                        position: 0.0,
                    },
                    GradientStopSpec {
                        color: Color::new(0.0, 0.0, 1.0, 1.0),
                        position: 1.0,
                    },
                ],
                angle_deg: 0.0,
                opacity: 1.0,
                clip: None,
                z_index: 0,
            }),
            SceneCommand::Gradient(GradientCommand {
                rect: Rect::new(0.0, 20.0, 40.0, 20.0),
                radii: Radii::uniform(0.0),
                stops: vec![
                    GradientStopSpec {
                        color: Color::new(1.0, 1.0, 1.0, 1.0),
                        position: 0.0,
                    },
                    GradientStopSpec {
                        color: Color::new(0.0, 0.0, 0.0, 1.0),
                        position: 1.0,
                    },
                ],
                angle_deg: 90.0,
                opacity: 1.0,
                clip: None,
                z_index: 0,
            }),
        ]);
        let image = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("render");

        let left = image.pixel(2, 10);
        let right = image.pixel(37, 10);
        assert!(left[0] > 200 && left[2] < 80, "left {left:?}");
        assert!(right[2] > 200 && right[0] < 80, "right {right:?}");

        let top = image.pixel(20, 21);
        let bottom = image.pixel(20, 38);
        assert!(top[0] > 200 && top[1] > 200, "top {top:?}");
        assert!(bottom[0] < 80 && bottom[1] < 80, "bottom {bottom:?}");
    }

    #[test]
    fn renders_shadow_and_opacity_and_clip() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let mut rect = red_rect();
        rect.rect = Rect::new(8.0, 8.0, 16.0, 16.0);
        rect.radii = Radii::uniform(2.0);
        rect.shadow = Some(crate::scene::ShadowSpec {
            offset_x: 6.0,
            offset_y: 6.0,
            blur: 8.0,
            spread: 0.0,
            color: Color::new(0.0, 0.0, 0.0, 0.6),
        });
        let image = renderer
            .render_to_image(&solid_scene(vec![SceneCommand::Rect(rect)]), &mut text, 1.0)
            .expect("render");
        // Shadow extends to the bottom-right of the 8..24 rect.
        let shadow = image.pixel(29, 29);
        assert!(shadow[0] < 240, "shadow pixel {shadow:?}");
        assert_eq!(image.pixel(0, 0), [255, 255, 255, 255]);

        // 50% opacity red over white gives a pink-ish pixel.
        let mut faded = red_rect();
        faded.opacity = 0.5;
        let image = renderer
            .render_to_image(
                &solid_scene(vec![SceneCommand::Rect(faded)]),
                &mut text,
                1.0,
            )
            .expect("render");
        let center = image.pixel(20, 20);
        // Blending happens in linear space (the target is sRGB), so 50% red
        // over white lands around #FFBCBC rather than #FF8080.
        assert!(
            center[0] > 240 && center[1] > 150 && center[1] < 215,
            "faded {center:?}"
        );

        // Clip restricts the fill to a narrow band.
        let mut clipped = red_rect();
        clipped.clip = Some(Rect::new(0.0, 0.0, 20.0, 40.0));
        let image = renderer
            .render_to_image(
                &solid_scene(vec![SceneCommand::Rect(clipped)]),
                &mut text,
                1.0,
            )
            .expect("render");
        let inside = image.pixel(12, 20);
        let outside = image.pixel(28, 20);
        assert!(inside[0] > 200 && inside[1] < 60, "inside {inside:?}");
        assert_eq!(outside, [255, 255, 255, 255]);
    }

    #[test]
    fn renders_text_command() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let scene = solid_scene(vec![SceneCommand::Text(TextCommand {
            rect: Rect::new(0.0, 0.0, 80.0, 32.0),
            text: "Hello".to_string(),
            style: TextStyleSpec {
                families: vec!["sans-serif".to_string()],
                size: 20.0,
                weight: 400,
                line_height: 1.2,
                letter_spacing: 0.0,
                italic: false,
                color: Color::BLACK,
                ..TextStyleSpec::default()
            },
            clip: None,
            z_index: 0,
            opacity: 1.0,
        })]);
        let scene = Scene {
            size: Size::new(80.0, 32.0),
            background: Color::WHITE,
            commands: scene.commands,
        };
        let image = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("render");
        assert_eq!((image.width, image.height), (80, 32));
        let mut dark = 0usize;
        for y in 0..image.height {
            for x in 0..image.width {
                let pixel = image.pixel(x, y);
                if pixel[0] < 200 && pixel[1] < 200 && pixel[2] < 200 {
                    dark += 1;
                }
            }
        }
        assert!(
            dark > 10,
            "expected visible text ink, got {dark} dark pixels"
        );
    }

    #[test]
    fn save_png_round_trip_header() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let image = renderer
            .render_to_image(
                &solid_scene(vec![SceneCommand::Rect(red_rect())]),
                &mut text,
                1.0,
            )
            .expect("render");
        let dir = std::env::temp_dir().join("trel-render-wgpu-test");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("paint-solid.png");
        image.save_png(&path).expect("save png");
        let bytes = std::fs::read(&path).expect("read png");
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]));
        let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
        let reader = decoder.read_info().expect("png info");
        assert_eq!((reader.info().width, reader.info().height), (40, 40));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn scale_factor_scales_target() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let scene = solid_scene(vec![SceneCommand::Rect(red_rect())]);
        let image = renderer
            .render_to_image(&scene, &mut text, 2.0)
            .expect("render");
        assert_eq!((image.width, image.height), (80, 80));
        let center = image.pixel(40, 40);
        assert!(center[0] > 240 && center[1] < 10 && center[2] < 10);
    }

    #[test]
    fn physical_target_size_handles_scale_and_extremes() {
        assert_eq!(physical_target_size(40.0, 20.0, 2.0), (80, 40));
        assert_eq!(physical_target_size(0.0, -5.0, 1.0), (1, 1));
        assert_eq!(physical_target_size(1.0e30, 10.0, 1.0), (u32::MAX, 10));
    }

    #[test]
    fn validate_target_size_rejects_above_device_limit() {
        let limits = wgpu::Limits::default();
        assert!(
            validate_target_size(8192, 8192, limits.max_texture_dimension_2d, "target").is_ok()
        );
        let err =
            validate_target_size(8193, 10, limits.max_texture_dimension_2d, "target").unwrap_err();
        assert!(err.message.contains("8193"), "{}", err.message);
        assert!(
            err.message.contains("max_texture_dimension_2d"),
            "{}",
            err.message
        );
    }

    #[test]
    fn aligned_readback_layout_aligns_rows_and_enforces_buffer_limit() {
        let limits = wgpu::Limits::default();
        // 1x1 RGBA reads back as one 256-byte aligned row.
        assert_eq!(
            aligned_readback_layout(1, 1, limits.max_buffer_size).unwrap(),
            (256, 256)
        );
        // 100 px wide = 400 bytes, padded up to the 256-byte alignment.
        assert_eq!(
            aligned_readback_layout(100, 2, limits.max_buffer_size).unwrap(),
            (512, 1024)
        );
        let err = aligned_readback_layout(100, 2, 600).unwrap_err();
        assert!(err.message.contains("max_buffer_size"), "{}", err.message);
        let err = aligned_readback_layout(u32::MAX, 1, limits.max_buffer_size).unwrap_err();
        assert!(err.message.contains("readback"), "{}", err.message);
    }

    #[test]
    fn window_arc_implements_wgpu_display_handle() {
        fn assert_display_handle<T: wgpu::wgt::WgpuHasDisplayHandle>() {}
        assert_display_handle::<std::sync::Arc<winit::window::Window>>();
    }

    #[test]
    fn renders_per_corner_radii() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let mut rect = red_rect();
        rect.radii = Radii {
            top_left: 12.0,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        };
        let image = renderer
            .render_to_image(&solid_scene(vec![SceneCommand::Rect(rect)]), &mut text, 1.0)
            .expect("render");
        // Large top-left radius cuts the very corner.
        let cut = image.pixel(8, 8);
        assert!(cut[0] > 240 && cut[1] > 200, "cut corner {cut:?}");
        // The other three corners have zero radius and stay filled.
        let top_right = image.pixel(31, 8);
        let bottom_right = image.pixel(31, 31);
        let bottom_left = image.pixel(8, 31);
        for corner in [top_right, bottom_right, bottom_left] {
            assert!(
                corner[0] > 240 && corner[1] < 10 && corner[2] < 10,
                "square corner {corner:?}"
            );
        }
    }

    #[test]
    fn renders_three_stop_gradient() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let scene = solid_scene(vec![SceneCommand::Gradient(GradientCommand {
            rect: Rect::new(0.0, 0.0, 40.0, 20.0),
            radii: Radii::uniform(0.0),
            stops: vec![
                GradientStopSpec {
                    color: Color::new(1.0, 0.0, 0.0, 1.0),
                    position: 0.0,
                },
                GradientStopSpec {
                    color: Color::new(0.0, 1.0, 0.0, 1.0),
                    position: 0.5,
                },
                GradientStopSpec {
                    color: Color::new(0.0, 0.0, 1.0, 1.0),
                    position: 1.0,
                },
            ],
            angle_deg: 0.0,
            opacity: 1.0,
            clip: None,
            z_index: 0,
        })]);
        let image = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("render");
        let left = image.pixel(1, 10);
        let middle = image.pixel(20, 10);
        let right = image.pixel(39, 10);
        assert!(left[0] > 200 && left[1] < 80, "left {left:?}");
        assert!(
            middle[1] > 200 && middle[0] < 40 && middle[2] < 90,
            "middle should be near the green stop: {middle:?}"
        );
        assert!(
            right[2] > 200 && right[0] < 80 && right[1] < 80,
            "right {right:?}"
        );
    }

    #[test]
    fn resamples_more_than_four_gradient_stops_deterministically() {
        let stops: Vec<GradientStopSpec> = (0..6)
            .map(|index| GradientStopSpec {
                color: Color::new(1.0, 0.0, 0.0, 1.0),
                position: index as f32 / 5.0,
            })
            .collect();
        let (colors, positions, count) = linear_gradient_stops(&stops).expect("stops");
        assert_eq!(count, 4.0);
        assert_eq!(positions, [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
        for color in colors {
            assert!((color[0] - 1.0).abs() < 1e-4, "{color:?}");
            assert!(color[1].abs() < 1e-4 && color[2].abs() < 1e-4, "{color:?}");
        }
    }

    fn solid_image(rgba: [u8; 4]) -> RgbaImage {
        RgbaImage::new(2, 2, rgba.repeat(4))
    }

    #[test]
    fn renders_image_command_with_clip_and_opacity() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let image_cmd = ImageCommand {
            rect: Rect::new(8.0, 8.0, 24.0, 24.0),
            image: Arc::new(solid_image([255, 0, 0, 255])),
            clip: None,
            z_index: 0,
            opacity: 1.0,
        };
        let image = renderer
            .render_to_image(
                &solid_scene(vec![SceneCommand::Image(image_cmd.clone())]),
                &mut text,
                1.0,
            )
            .expect("render");
        let center = image.pixel(20, 20);
        assert!(
            center[0] > 240 && center[1] < 10 && center[2] < 10,
            "center {center:?}"
        );
        assert_eq!(image.pixel(0, 0), [255, 255, 255, 255]);

        let mut faded = image_cmd.clone();
        faded.opacity = 0.5;
        let image = renderer
            .render_to_image(
                &solid_scene(vec![SceneCommand::Image(faded)]),
                &mut text,
                1.0,
            )
            .expect("render");
        let center = image.pixel(20, 20);
        assert!(
            center[0] > 240 && center[1] > 150 && center[1] < 215,
            "faded {center:?}"
        );

        let mut clipped = image_cmd;
        clipped.clip = Some(Rect::new(0.0, 0.0, 20.0, 40.0));
        let image = renderer
            .render_to_image(
                &solid_scene(vec![SceneCommand::Image(clipped)]),
                &mut text,
                1.0,
            )
            .expect("render");
        let inside = image.pixel(12, 20);
        let outside = image.pixel(28, 20);
        assert!(inside[0] > 240 && inside[1] < 10, "inside {inside:?}");
        assert_eq!(outside, [255, 255, 255, 255]);
    }

    #[test]
    fn renders_oversized_image_through_standalone_texture_cache() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let width = TEXTURE_ATLAS_SIZE + 8;
        let height = 2;
        let pixels = [0u8, 255, 0, 255].repeat((width * height) as usize);
        let image_cmd = ImageCommand {
            rect: Rect::new(8.0, 8.0, 24.0, 24.0),
            image: Arc::new(RgbaImage::new(width, height, pixels)),
            clip: None,
            z_index: 0,
            opacity: 1.0,
        };
        let scene = solid_scene(vec![SceneCommand::Image(image_cmd)]);
        for _ in 0..2 {
            let image = renderer
                .render_to_image(&scene, &mut text, 1.0)
                .expect("render oversized image");
            let center = image.pixel(20, 20);
            assert!(
                center[0] < 10 && center[1] > 240 && center[2] < 10,
                "center {center:?}"
            );
        }
        assert!(renderer.stats().image_cache_hits >= 1);
    }

    #[test]
    fn renders_image_alpha_with_straight_alpha_source() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let scene = Scene {
            size: Size::new(40.0, 40.0),
            background: Color::TRANSPARENT,
            commands: vec![SceneCommand::Image(ImageCommand {
                rect: Rect::new(0.0, 0.0, 40.0, 40.0),
                image: Arc::new(solid_image([0, 255, 0, 128])),
                clip: None,
                z_index: 0,
                opacity: 1.0,
            })],
        };
        let image = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("render");
        let center = image.pixel(20, 20);
        // Straight green at 50% alpha becomes premultiplied in the shader, so
        // the RGB channels are attenuated and alpha stays ~128.
        assert!((115..=141).contains(&center[3]), "alpha {center:?}");
        assert!(
            center[1] > 140 && center[0] < 10 && center[2] < 10,
            "premultiplied green {center:?}"
        );
    }

    #[test]
    fn skips_empty_or_oversized_image_commands() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let commands = vec![
            SceneCommand::Image(ImageCommand {
                rect: Rect::new(8.0, 8.0, 24.0, 24.0),
                image: Arc::new(RgbaImage::new(0, 2, Vec::new())),
                clip: None,
                z_index: 0,
                opacity: 1.0,
            }),
            SceneCommand::Image(ImageCommand {
                rect: Rect::new(8.0, 8.0, 24.0, 24.0),
                image: Arc::new(RgbaImage::new(2, 2, vec![255; 4])),
                clip: None,
                z_index: 0,
                opacity: 1.0,
            }),
            SceneCommand::Image(ImageCommand {
                rect: Rect::new(8.0, 8.0, 24.0, 24.0),
                image: Arc::new(RgbaImage::new(20000, 1, vec![255; 80])),
                clip: None,
                z_index: 0,
                opacity: 1.0,
            }),
        ];
        let image = renderer
            .render_to_image(&solid_scene(commands), &mut text, 1.0)
            .expect("render");
        assert_eq!(image.pixel(20, 20), [255, 255, 255, 255]);
    }

    fn path_rect(rect: Rect, fill: Option<Color>, stroke: Option<(f32, Color)>) -> PathCommand {
        PathCommand {
            rect,
            ops: vec![
                PathOp::MoveTo(Point::new(rect.x, rect.y)),
                PathOp::LineTo(Point::new(rect.x + rect.width, rect.y)),
                PathOp::LineTo(Point::new(rect.x + rect.width, rect.y + rect.height)),
                PathOp::LineTo(Point::new(rect.x, rect.y + rect.height)),
                PathOp::Close,
            ],
            fill,
            stroke,
            clip: None,
            z_index: 0,
            opacity: 1.0,
        }
    }

    #[test]
    fn renders_filled_rectangle_path() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let path = path_rect(
            Rect::new(8.0, 8.0, 24.0, 24.0),
            Some(Color::new(0.0, 0.0, 1.0, 1.0)),
            None,
        );
        let image = renderer
            .render_to_image(&solid_scene(vec![SceneCommand::Path(path)]), &mut text, 1.0)
            .expect("render");
        let center = image.pixel(20, 20);
        assert!(
            center[2] > 240 && center[0] < 10 && center[1] < 10,
            "center {center:?}"
        );
        assert_eq!(image.pixel(0, 0), [255, 255, 255, 255]);
        assert_eq!(image.pixel(39, 39), [255, 255, 255, 255]);
    }

    #[test]
    fn renders_stroked_line_path() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let path = PathCommand {
            rect: Rect::new(4.0, 4.0, 32.0, 32.0),
            ops: vec![
                PathOp::MoveTo(Point::new(4.0, 20.0)),
                PathOp::LineTo(Point::new(36.0, 20.0)),
            ],
            fill: None,
            stroke: Some((4.0, Color::new(0.0, 0.0, 0.0, 1.0))),
            clip: None,
            z_index: 0,
            opacity: 1.0,
        };
        let image = renderer
            .render_to_image(&solid_scene(vec![SceneCommand::Path(path)]), &mut text, 1.0)
            .expect("render");
        let center = image.pixel(20, 20);
        assert!(
            center[0] < 40 && center[1] < 40 && center[2] < 40,
            "stroke {center:?}"
        );
        assert_eq!(image.pixel(20, 8), [255, 255, 255, 255]);
    }

    #[test]
    fn renders_cubic_curve_path_ink() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let path = PathCommand {
            rect: Rect::new(4.0, 4.0, 32.0, 32.0),
            ops: vec![
                PathOp::MoveTo(Point::new(4.0, 20.0)),
                PathOp::CubicTo {
                    c1: Point::new(12.0, 4.0),
                    c2: Point::new(28.0, 36.0),
                    to: Point::new(36.0, 20.0),
                },
            ],
            fill: None,
            stroke: Some((3.0, Color::BLACK)),
            clip: None,
            z_index: 0,
            opacity: 1.0,
        };
        let image = renderer
            .render_to_image(&solid_scene(vec![SceneCommand::Path(path)]), &mut text, 1.0)
            .expect("render");
        let mut ink = 0usize;
        for y in 0..image.height {
            for x in 0..image.width {
                let pixel = image.pixel(x, y);
                if pixel[0] < 200 && pixel[1] < 200 && pixel[2] < 200 {
                    ink += 1;
                }
            }
        }
        assert!(ink > 20, "expected cubic curve ink, got {ink}");
    }

    #[test]
    fn path_honors_clip_and_opacity() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let mut path = path_rect(
            Rect::new(8.0, 8.0, 24.0, 24.0),
            Some(Color::new(1.0, 0.0, 0.0, 1.0)),
            None,
        );
        path.opacity = 0.5;
        path.clip = Some(Rect::new(0.0, 0.0, 20.0, 40.0));
        let image = renderer
            .render_to_image(&solid_scene(vec![SceneCommand::Path(path)]), &mut text, 1.0)
            .expect("render");
        let inside = image.pixel(12, 20);
        assert!(
            inside[0] > 240 && inside[1] > 150 && inside[1] < 215,
            "faded inside {inside:?}"
        );
        assert_eq!(image.pixel(28, 20), [255, 255, 255, 255]);
    }

    #[test]
    fn honors_path_z_order() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let mut rect = red_rect();
        rect.rect = Rect::new(8.0, 8.0, 24.0, 24.0);
        rect.radii = Radii::uniform(0.0);
        rect.z_index = 2;
        let mut path = path_rect(
            Rect::new(8.0, 8.0, 24.0, 24.0),
            Some(Color::new(0.0, 0.0, 1.0, 1.0)),
            None,
        );
        path.z_index = 1;
        // Emitted higher-z rect first: the painter must still draw it on top
        // of the lower-z path command.
        let image = renderer
            .render_to_image(
                &solid_scene(vec![SceneCommand::Rect(rect), SceneCommand::Path(path)]),
                &mut text,
                1.0,
            )
            .expect("render");
        let center = image.pixel(20, 20);
        assert!(
            center[0] > 240 && center[2] < 10,
            "higher-z rect should cover path: {center:?}"
        );
    }

    #[test]
    fn skips_invalid_path_commands() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let mut oversized = path_rect(
            Rect::new(0.0, 0.0, 20_000.0, 4.0),
            Some(Color::new(1.0, 0.0, 0.0, 1.0)),
            None,
        );
        oversized.ops = vec![
            PathOp::MoveTo(Point::new(0.0, 0.0)),
            PathOp::LineTo(Point::new(20_000.0, 4.0)),
        ];
        let commands = vec![
            SceneCommand::Path(path_rect(
                Rect::new(8.0, 8.0, 0.0, 24.0),
                Some(Color::new(1.0, 0.0, 0.0, 1.0)),
                None,
            )),
            SceneCommand::Path(path_rect(
                Rect::new(f32::NAN, 8.0, 24.0, 24.0),
                Some(Color::new(1.0, 0.0, 0.0, 1.0)),
                None,
            )),
            SceneCommand::Path(PathCommand {
                rect: Rect::new(8.0, 8.0, 24.0, 24.0),
                ops: Vec::new(),
                fill: Some(Color::new(1.0, 0.0, 0.0, 1.0)),
                stroke: None,
                clip: None,
                z_index: 0,
                opacity: 1.0,
            }),
            SceneCommand::Path(oversized),
            SceneCommand::Path(PathCommand {
                rect: Rect::new(8.0, 8.0, 24.0, 24.0),
                ops: vec![
                    PathOp::MoveTo(Point::new(8.0, 8.0)),
                    PathOp::LineTo(Point::new(32.0, 32.0)),
                ],
                fill: None,
                stroke: Some((0.0, Color::BLACK)),
                clip: None,
                z_index: 0,
                opacity: 1.0,
            }),
        ];
        let image = renderer
            .render_to_image(&solid_scene(commands), &mut text, 1.0)
            .expect("render");
        for y in 0..image.height {
            for x in 0..image.width {
                assert_eq!(
                    image.pixel(x, y),
                    [255, 255, 255, 255],
                    "unexpected ink at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn path_raster_unpremultiplies_semi_transparent_fill() {
        assert_eq!(unpremultiply_rgba8(&[128, 0, 0, 128]), vec![255, 0, 0, 128]);
        assert_eq!(unpremultiply_rgba8(&[0, 0, 0, 0]), vec![0, 0, 0, 0]);

        let cmd = path_rect(
            Rect::new(0.0, 0.0, 8.0, 8.0),
            Some(Color::new(1.0, 0.0, 0.0, 0.5)),
            None,
        );
        let image = rasterize_path_command(&cmd, 1.0, 8192).expect("raster path");
        assert_eq!((image.width, image.height), (8, 8));
        let pixel = image.pixel(4, 4);
        assert!(
            (120..=135).contains(&pixel[3]),
            "semi-transparent alpha {pixel:?}"
        );
        assert!(
            pixel[0] >= 250 && pixel[1] <= 5 && pixel[2] <= 5,
            "straight red {pixel:?}"
        );

        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let scene = Scene {
            size: Size::new(40.0, 40.0),
            background: Color::TRANSPARENT,
            commands: vec![SceneCommand::Path(path_rect(
                Rect::new(0.0, 0.0, 40.0, 40.0),
                Some(Color::new(1.0, 0.0, 0.0, 0.5)),
                None,
            ))],
        };
        let rendered = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("render");
        let center = rendered.pixel(20, 20);
        assert!((120..=135).contains(&center[3]), "gpu alpha {center:?}");
        // Straight red is premultiplied by the shader, not twice.
        assert!(
            center[0] > 160 && center[1] < 10 && center[2] < 10,
            "gpu straight alpha red {center:?}"
        );
    }

    #[test]
    fn atlas_pages_keep_retina_working_set_cached_across_frames() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let cache = &mut renderer.texture_cache;
        let width = 600;
        let height = 40;
        let pixels = vec![255u8; (width * height * 4) as usize];
        let keys = 0..140u64;
        for frame in 0..2 {
            cache.begin_frame();
            for key in keys.clone() {
                let lookup = cache.lookup(key);
                if frame == 1 {
                    assert!(
                        lookup.is_some(),
                        "cached atlas entry {key} should survive the next frame"
                    );
                } else if lookup.is_none() {
                    assert!(
                        cache.insert(key, width, height, &pixels).is_some(),
                        "insert atlas entry {key}"
                    );
                }
            }
            if frame == 0 {
                assert!(
                    cache.pages.len() >= 2,
                    "Retina-scale working set should span multiple atlas pages"
                );
                assert_eq!(cache.entries.len(), 140);
            }
        }
        assert_eq!(cache.entries.len(), 140);
    }

    #[test]
    fn atlas_pages_defer_recycling_until_the_next_frame() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let cache = &mut renderer.texture_cache;
        let width = 800;
        let height = 1500;
        let pixels = vec![255u8; (width * height * 4) as usize];
        cache.begin_frame();
        for key in 0..4u64 {
            assert!(matches!(
                cache.insert(key, width, height, &pixels),
                Some(TextureRef::Atlas { .. })
            ));
        }
        assert_eq!(cache.pages.len(), TEXTURE_ATLAS_MAX_PAGES);
        // All atlas pages are live in this frame, so the fifth entry must not
        // recycle one mid-frame and overwrite pixels used by earlier draws.
        assert!(matches!(
            cache.insert(4, width, height, &pixels),
            Some(TextureRef::Standalone(_))
        ));
        assert_eq!(cache.entries.len(), 4);

        cache.begin_frame();
        assert!(matches!(
            cache.insert(5, width, height, &pixels),
            Some(TextureRef::Atlas { page: 0, .. })
        ));
        assert_eq!(cache.entries.len(), 4);
        assert!(cache.lookup(0).is_none());
        assert!(cache.lookup(1).is_some());
        assert!(cache.lookup(5).is_some());
    }

    #[test]
    fn texture_cache_reuses_unchanged_text_image_and_path_across_frames() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let scene = Scene {
            size: Size::new(80.0, 40.0),
            background: Color::WHITE,
            commands: vec![
                SceneCommand::Text(TextCommand {
                    rect: Rect::new(0.0, 0.0, 80.0, 24.0),
                    text: "Cache".to_string(),
                    style: TextStyleSpec::default(),
                    clip: None,
                    z_index: 0,
                    opacity: 1.0,
                }),
                SceneCommand::Image(ImageCommand {
                    rect: Rect::new(8.0, 20.0, 16.0, 16.0),
                    image: Arc::new(solid_image([255, 0, 0, 255])),
                    clip: None,
                    z_index: 0,
                    opacity: 1.0,
                }),
                SceneCommand::Path(path_rect(
                    Rect::new(40.0, 20.0, 16.0, 16.0),
                    Some(Color::new(0.0, 0.0, 1.0, 1.0)),
                    None,
                )),
            ],
        };
        renderer.reset_stats();
        let first = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("first render");
        let first_stats = renderer.stats();
        assert_eq!(first_stats.text_cache_misses, 1, "{first_stats:?}");
        assert_eq!(first_stats.image_cache_misses, 1, "{first_stats:?}");
        assert_eq!(first_stats.path_cache_misses, 1, "{first_stats:?}");
        assert_eq!(first_stats.text_cache_hits, 0, "{first_stats:?}");

        renderer.reset_stats();
        let second = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("second render");
        let second_stats = renderer.stats();
        assert_eq!(second_stats.text_cache_hits, 1, "{second_stats:?}");
        assert_eq!(second_stats.image_cache_hits, 1, "{second_stats:?}");
        assert_eq!(second_stats.path_cache_hits, 1, "{second_stats:?}");
        assert_eq!(second_stats.text_cache_misses, 0, "{second_stats:?}");
        assert_eq!(second_stats.image_cache_misses, 0, "{second_stats:?}");
        assert_eq!(second_stats.path_cache_misses, 0, "{second_stats:?}");
        assert_eq!(first, second);
    }

    #[test]
    fn image_texture_cache_keys_distinguish_distinct_arc_images() {
        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let make_scene = |rgba: [u8; 4]| Scene {
            size: Size::new(40.0, 40.0),
            background: Color::WHITE,
            commands: vec![SceneCommand::Image(ImageCommand {
                rect: Rect::new(0.0, 0.0, 40.0, 40.0),
                image: Arc::new(solid_image(rgba)),
                clip: None,
                z_index: 0,
                opacity: 1.0,
            })],
        };
        let red_scene = make_scene([255, 0, 0, 255]);
        let blue_scene = make_scene([0, 0, 255, 255]);

        renderer.reset_stats();
        let red = renderer
            .render_to_image(&red_scene, &mut text, 1.0)
            .expect("render red");
        assert_eq!(renderer.stats().image_cache_misses, 1);
        assert!(red.pixel(20, 20)[0] > 200 && red.pixel(20, 20)[2] < 50);

        renderer.reset_stats();
        let blue = renderer
            .render_to_image(&blue_scene, &mut text, 1.0)
            .expect("render blue");
        assert_eq!(renderer.stats().image_cache_misses, 1);
        assert!(blue.pixel(20, 20)[2] > 200 && blue.pixel(20, 20)[0] < 50);

        renderer.reset_stats();
        let blue_again = renderer
            .render_to_image(&blue_scene, &mut text, 1.0)
            .expect("render blue again");
        assert_eq!(renderer.stats().image_cache_hits, 1);
        assert_eq!(blue, blue_again);
    }

    #[test]
    fn skips_paths_over_op_and_pixel_limits_before_rasterizing() {
        let mut too_many = path_rect(
            Rect::new(8.0, 8.0, 24.0, 24.0),
            Some(Color::new(1.0, 0.0, 0.0, 1.0)),
            None,
        );
        too_many.ops = vec![PathOp::MoveTo(Point::new(8.0, 8.0)); MAX_PATH_OPS + 1];
        assert!(rasterize_path_command(&too_many, 1.0, 8192).is_none());

        let too_many_pixels = path_rect(
            Rect::new(0.0, 0.0, 5000.0, 5000.0),
            Some(Color::new(1.0, 0.0, 0.0, 1.0)),
            None,
        );
        assert!(rasterize_path_command(&too_many_pixels, 1.0, 8192).is_none());
        // 16M pixels is the inclusive cap: the check itself must not reject
        // smaller paths (a 100x100 raster still succeeds).
        let normal = path_rect(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            Some(Color::new(1.0, 0.0, 0.0, 1.0)),
            None,
        );
        assert!(rasterize_path_command(&normal, 1.0, 8192).is_some());

        let Some(mut renderer) = headless() else {
            return;
        };
        let mut text = TextEngine::new();
        let mut too_many_small = path_rect(
            Rect::new(8.0, 8.0, 24.0, 24.0),
            Some(Color::new(1.0, 0.0, 0.0, 1.0)),
            None,
        );
        too_many_small.ops = vec![PathOp::MoveTo(Point::new(8.0, 8.0)); MAX_PATH_OPS + 1];
        let scene = solid_scene(vec![
            SceneCommand::Path(too_many_pixels),
            SceneCommand::Path(too_many_small),
        ]);
        let image = renderer
            .render_to_image(&scene, &mut text, 1.0)
            .expect("render");
        assert_eq!(image.pixel(20, 20), [255, 255, 255, 255]);
    }

    #[test]
    fn path_raster_cache_tracks_bytes_and_evicts_lru() {
        let image = |len: usize, fill: u8| RgbaImage::new(1, 1, vec![fill; len]);
        let mut cache = PathRasterCache::new();
        cache.insert_with_limits(1, image(4, 1), 2, 8);
        cache.insert_with_limits(2, image(4, 2), 2, 8);
        assert_eq!(cache.bytes, 8);
        assert!(cache.get(1).is_some());
        // Key 2 is now the least-recently used; inserting 3 evicts it.
        cache.insert_with_limits(3, image(4, 3), 2, 8);
        assert!(cache.get(2).is_none());
        assert!(cache.get(1).is_some());
        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.bytes, 8);

        // An 8-byte entry evicts both 4-byte entries to stay within 8 bytes.
        cache.insert_with_limits(4, image(8, 4), 10, 8);
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.bytes, 8);
        assert!(cache.entries.contains_key(&4));

        // Entries larger than the byte cap are rejected without touching the
        // existing cache state.
        cache.insert_with_limits(5, image(9, 5), 10, 8);
        assert!(!cache.entries.contains_key(&5));
        assert_eq!(cache.bytes, 8);
        assert!(cache.entries.contains_key(&4));
    }
}
