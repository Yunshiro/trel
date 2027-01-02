//! Text shaping, measurement and software rasterization backed by `cosmic-text`.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use cosmic_text::{
    Align as CosmicAlign, Attrs, Buffer, Color as CosmicColor, Cursor, Ellipsize,
    EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping, SwashCache, UnderlineStyle, Weight,
    Wrap,
};
use trel_core::{LineHeight, TextAlign, TextTransform, Truncate};
use trel_theme::{CompiledFontSize, CompiledStyle};

use crate::theme::{parse_font_stack, FontRole, WgpuTheme};
use crate::types::Color;

const DEFAULT_FONT_SIZE: f32 = 14.0;
const DEFAULT_LINE_HEIGHT: f32 = 1.4;
const DEFAULT_FONT_WEIGHT: u16 = 400;

/// Renderer-neutral text style used for shaping and rasterization.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyleSpec {
    pub families: Vec<String>,
    pub size: f32,
    pub weight: u16,
    /// Line-height multiplier (for example `1.45`).
    pub line_height: f32,
    /// Tracking in logical pixels.
    pub letter_spacing: f32,
    pub italic: bool,
    pub text_align: TextAlign,
    pub truncate: Option<Truncate>,
    pub text_transform: TextTransform,
    pub underline: bool,
    pub color: Color,
}

impl Default for TextStyleSpec {
    fn default() -> Self {
        Self {
            families: Vec::new(),
            size: DEFAULT_FONT_SIZE,
            weight: DEFAULT_FONT_WEIGHT,
            line_height: DEFAULT_LINE_HEIGHT,
            letter_spacing: 0.0,
            italic: false,
            text_align: TextAlign::Start,
            truncate: None,
            text_transform: TextTransform::None,
            underline: false,
            color: Color::BLACK,
        }
    }
}

impl TextStyleSpec {
    /// Derives a text style from a compiled semantic style and the active theme.
    pub fn from_compiled(compiled: &CompiledStyle, theme: &WgpuTheme) -> Self {
        let text = compiled.text.as_ref();

        let families = text
            .and_then(|text| text.font_family.as_deref())
            .and_then(|raw| {
                let resolved = theme
                    .raw_token(raw)
                    .or_else(|| theme.raw_token(&format!("font.{raw}")))
                    .or_else(|| theme.raw_token(&format!("--font-{raw}")))
                    .unwrap_or(raw);
                let parsed = parse_font_stack(resolved);
                (!parsed.is_empty()).then_some(parsed)
            })
            .unwrap_or_else(|| theme.font_families(FontRole::Body));

        let size = match text.and_then(|text| text.font_size) {
            Some(CompiledFontSize::Px(px)) if px.is_finite() && px > 0.0 => px,
            _ => DEFAULT_FONT_SIZE,
        };
        let weight = text
            .and_then(|text| text.font_weight)
            .unwrap_or(DEFAULT_FONT_WEIGHT);
        let line_height = match text.and_then(|text| text.line_height.as_ref()) {
            Some(LineHeight::Multiple(multiple)) if multiple.is_finite() && *multiple > 0.0 => {
                *multiple
            }
            Some(LineHeight::Px(px)) if px.is_finite() && *px > 0.0 => *px / size,
            _ => DEFAULT_LINE_HEIGHT,
        };
        let letter_spacing = text
            .and_then(|text| text.letter_spacing)
            .filter(|spacing| spacing.is_finite())
            .unwrap_or(0.0);
        let italic = text.and_then(|text| text.italic).unwrap_or(false);
        let text_align = text
            .and_then(|text| text.text_align)
            .unwrap_or(TextAlign::Start);
        let truncate = text.and_then(|text| text.truncate);
        let text_transform = text
            .and_then(|text| text.text_transform)
            .unwrap_or(TextTransform::None);
        let underline = text.and_then(|text| text.underline).unwrap_or(false);
        let color = text
            .and_then(|text| text.color)
            .or(compiled.foreground)
            .map(Color::from_resolved)
            .unwrap_or_else(|| theme.foreground());

        Self {
            families,
            size,
            weight,
            line_height,
            letter_spacing,
            italic,
            text_align,
            truncate,
            text_transform,
            underline,
            color,
        }
    }
}

/// Logical-pixel text layout measurements.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub line_count: usize,
}

/// Rasterized text image.
#[derive(Clone, Debug)]
pub struct TextImage {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    /// RGBA8, straight alpha, row-major; width/height are physical pixels.
    pub pixels: Vec<u8>,
}

/// Report of font-family fallbacks observed by a [`TextEngine`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontFallbackReport {
    /// Number of requested named families that were unavailable.
    pub unavailable_requests: usize,
    /// Number of times the generic sans-serif fallback was selected because
    /// none of the requested families resolved.
    pub generic_fallbacks: usize,
    /// Unique requested family names that were unavailable.
    pub families: Vec<String>,
}

/// Shared cosmic-text shaping and rasterization engine.
pub struct TextEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
    raster_cache: HashMap<u64, TextImage>,
    measure_cache: HashMap<u64, TextMetrics>,
    family_available: HashMap<String, bool>,
    fallback_events: usize,
    generic_fallbacks: usize,
    fallback_families: Vec<String>,
}

impl TextEngine {
    /// Creates a text engine with bundled Geist/Geist Mono faces loaded ahead
    /// of host system fonts. System fonts remain available for CJK fallback.
    pub fn new() -> Self {
        let mut font_system = FontSystem::new();
        for data in bundled_font_data() {
            font_system.db_mut().load_font_data(data.to_vec());
        }
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            raster_cache: HashMap::new(),
            measure_cache: HashMap::new(),
            family_available: HashMap::new(),
            fallback_events: 0,
            generic_fallbacks: 0,
            fallback_families: Vec::new(),
        }
    }

    /// Total number of unavailable named font-family requests observed.
    pub fn fallback_count(&self) -> usize {
        self.fallback_events
    }

    /// Unique requested font-family names that were unavailable.
    pub fn fallback_families(&self) -> &[String] {
        &self.fallback_families
    }

    /// Number of times the generic sans-serif fallback was selected.
    pub fn generic_fallback_count(&self) -> usize {
        self.generic_fallbacks
    }

    /// Full fallback diagnostics observed so far.
    pub fn fallback_report(&self) -> FontFallbackReport {
        FontFallbackReport {
            unavailable_requests: self.fallback_events,
            generic_fallbacks: self.generic_fallbacks,
            families: self.fallback_families.clone(),
        }
    }

    /// Returns the fallback report and resets the counters.
    pub fn take_fallback_report(&mut self) -> FontFallbackReport {
        let report = self.fallback_report();
        self.fallback_events = 0;
        self.generic_fallbacks = 0;
        self.fallback_families.clear();
        report
    }

    /// Measures shaped/wrapped text. `max_width` is logical px; None means unconstrained.
    pub fn measure(
        &mut self,
        text: &str,
        style: &TextStyleSpec,
        max_width: Option<f32>,
    ) -> TextMetrics {
        let key = measure_cache_key(text, style, max_width);
        if let Some(cached) = self.measure_cache.get(&key) {
            return *cached;
        }
        let buffer = self.build_buffer(text, style, max_width, None, 1.0);
        let mut width = 0.0f32;
        let mut line_count = 0usize;
        for run in buffer.layout_runs() {
            width = width.max(run.line_w.max(0.0));
            line_count += 1;
        }
        let line_height = logical_line_height(style);
        let metrics = TextMetrics {
            width,
            height: line_count as f32 * line_height,
            line_count,
        };
        if self.measure_cache.len() >= 512 {
            self.measure_cache.clear();
        }
        self.measure_cache.insert(key, metrics);
        metrics
    }

    /// Rasterizes text into a logical-size*scale RGBA image.
    pub fn rasterize(
        &mut self,
        text: &str,
        style: &TextStyleSpec,
        width: f32,
        height: f32,
        scale_factor: f32,
    ) -> TextImage {
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        if width.is_finite() && height.is_finite() && width >= 0.0 && height >= 0.0 {
            let key = raster_cache_key(text, style, width, height, scale);
            if let Some(cached) = self.raster_cache.get(&key) {
                return cached.clone();
            }
        }
        let logical_width = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        let logical_height = if height.is_finite() {
            height.max(0.0)
        } else {
            0.0
        };

        let physical_width = (logical_width * scale).ceil();
        let physical_height = (logical_height * scale).ceil();
        if physical_width <= 0.0 || physical_height <= 0.0 {
            return TextImage {
                width: 0,
                height: 0,
                scale_factor: scale,
                pixels: Vec::new(),
            };
        }
        let image_width = physical_width as u32;
        let image_height = physical_height as u32;
        let Some(pixel_count) = (image_width as usize).checked_mul(image_height as usize) else {
            return TextImage {
                width: 0,
                height: 0,
                scale_factor: scale,
                pixels: Vec::new(),
            };
        };
        let mut pixels = vec![0u8; pixel_count.saturating_mul(4)];

        let mut buffer = self.build_buffer(
            text,
            style,
            Some(logical_width),
            Some(logical_height),
            scale,
        );

        let rgba = style.color.to_rgba8();
        let base_color = CosmicColor::rgba(rgba[0], rgba[1], rgba[2], 255);
        let color_alpha = style.color.a.clamp(0.0, 1.0);
        let width_i32 = image_width as i32;
        let height_i32 = image_height as i32;

        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            base_color,
            |x, y, w, h, pixel| {
                let (r, g, b, mask_alpha) = pixel.as_rgba_tuple();
                if mask_alpha == 0 {
                    return;
                }
                let source_alpha = (f32::from(mask_alpha) / 255.0) * color_alpha;
                if source_alpha <= 0.0 {
                    return;
                }
                let source = [
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                ];
                for dy in 0..h as i32 {
                    let py = y + dy;
                    if py < 0 || py >= height_i32 {
                        continue;
                    }
                    for dx in 0..w as i32 {
                        let px = x + dx;
                        if px < 0 || px >= width_i32 {
                            continue;
                        }
                        blend_straight(
                            &mut pixels,
                            width_i32 as usize,
                            px as usize,
                            py as usize,
                            source,
                            source_alpha,
                        );
                    }
                }
            },
        );

        let image = TextImage {
            width: image_width,
            height: image_height,
            scale_factor: scale,
            pixels,
        };
        if width.is_finite() && height.is_finite() && width >= 0.0 && height >= 0.0 {
            if self.raster_cache.len() >= 256 {
                self.raster_cache.clear();
            }
            let key = raster_cache_key(text, style, width, height, scale);
            self.raster_cache.insert(key, image.clone());
        }
        image
    }

    /// Horizontal caret x for a byte offset in the laid-out text (logical px).
    pub fn caret_x(
        &mut self,
        text: &str,
        style: &TextStyleSpec,
        caret_byte: usize,
        max_width: Option<f32>,
    ) -> f32 {
        let buffer = self.build_buffer(text, style, max_width, None, 1.0);
        if buffer.lines.is_empty() {
            return 0.0;
        }
        let line_starts = line_global_starts(&buffer);
        let caret = floor_char_boundary(text, caret_byte.min(text.len()));
        let line = match line_starts.binary_search(&caret) {
            Ok(index) => index,
            Err(index) => index.saturating_sub(1),
        }
        .min(buffer.lines.len() - 1);
        let local = caret
            .saturating_sub(line_starts[line])
            .min(buffer.lines[line].text().len());
        buffer
            .cursor_position(&Cursor::new(line, local))
            .map(|(x, _)| x)
            .unwrap_or_else(|| {
                buffer
                    .layout_runs()
                    .filter(|run| run.line_i == line)
                    .map(|run| run.line_w)
                    .fold(0.0f32, f32::max)
            })
    }

    /// Best-effort byte offset for a logical-pixel position within laid-out text.
    pub fn hit_test(
        &mut self,
        text: &str,
        style: &TextStyleSpec,
        x: f32,
        y: f32,
        max_width: Option<f32>,
    ) -> Option<usize> {
        let buffer = self.build_buffer(text, style, max_width, None, 1.0);
        if buffer.lines.is_empty() {
            return None;
        }
        let line_starts = line_global_starts(&buffer);
        let cursor = buffer.hit(x, y)?;
        let line = cursor.line.min(buffer.lines.len() - 1);
        let local = cursor.index.min(buffer.lines[line].text().len());
        let global = line_starts[line].saturating_add(local);
        Some(floor_char_boundary(text, global.min(text.len())))
    }

    fn build_buffer(
        &mut self,
        text: &str,
        style: &TextStyleSpec,
        max_width: Option<f32>,
        height: Option<f32>,
        scale: f32,
    ) -> Buffer {
        let base_size = if style.size.is_finite() && style.size > 0.0 {
            style.size
        } else {
            DEFAULT_FONT_SIZE
        };
        let line_height_multiplier = if style.line_height.is_finite() && style.line_height > 0.0 {
            style.line_height
        } else {
            DEFAULT_LINE_HEIGHT
        };
        let font_size = (base_size * scale).max(0.01);
        let line_height = (base_size * line_height_multiplier).max(0.01) * scale;

        let family = self.resolve_family(&style.families);
        let mut attrs = Attrs::new()
            .family(family)
            .weight(Weight(style.weight))
            .style(if style.italic {
                cosmic_text::Style::Italic
            } else {
                cosmic_text::Style::Normal
            });
        if style.letter_spacing.is_finite() && style.letter_spacing != 0.0 {
            // cosmic-text expects tracking in EM units, while the spec stores px.
            attrs = attrs.letter_spacing(style.letter_spacing / base_size);
        }
        if style.underline {
            attrs = attrs.underline(UnderlineStyle::Single);
        }

        let transformed = apply_text_transform(text, style.text_transform);
        let display_text = transformed.as_ref();

        let metrics = Metrics::new(font_size, line_height);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        let align = cosmic_align(style.text_align);
        buffer.set_text(display_text, &attrs, Shaping::Advanced, Some(align));
        // Tolerate sub-pixel floating-point drift between a hug-content
        // layout width and the shaped text width; an exact-boundary mismatch
        // would otherwise wrap a single-line label at its own measured width.
        const WRAP_EPSILON: f32 = 0.05;
        let width_opt = max_width
            .filter(|width| width.is_finite())
            .map(|width| (width.max(0.0) + WRAP_EPSILON) * scale);
        let height_opt = height
            .filter(|height| height.is_finite())
            .map(|height| height.max(0.0) * scale);
        match style.truncate {
            Some(Truncate::Ellipsis) if width_opt.is_some() => {
                buffer.set_wrap(Wrap::None);
                buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
            }
            Some(Truncate::Clamp(lines)) if lines > 0 => {
                if lines == 1 {
                    buffer.set_wrap(Wrap::None);
                }
                buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(
                    lines.min(100) as usize
                )));
            }
            _ => {}
        }
        buffer.set_size(width_opt, height_opt);
        buffer.shape_until_scroll(&mut self.font_system, false);
        buffer
    }

    fn resolve_family<'a>(&mut self, families: &'a [String]) -> Family<'a> {
        for raw in families {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(generic) = generic_family(trimmed) {
                return generic;
            }
            // Query through the immutable database accessor: `db_mut()`
            // invalidates cosmic-text's font match cache, making every shaped
            // run rescan the full system font database (~10ms per text).
            // Cache availability per family name as well, since scanning the
            // face list on every shaped run is still measurable on systems
            // with many installed fonts.
            let available = if let Some(&available) = self.family_available.get(trimmed) {
                available
            } else {
                let available = self.font_system.db().faces().any(|face| {
                    face.families
                        .iter()
                        .any(|(name, _)| name.eq_ignore_ascii_case(trimmed))
                });
                self.family_available.insert(trimmed.to_string(), available);
                available
            };
            if available {
                return Family::Name(trimmed);
            }
            self.fallback_events += 1;
            if !self
                .fallback_families
                .iter()
                .any(|family| family.eq_ignore_ascii_case(trimmed))
            {
                self.fallback_families.push(trimmed.to_string());
            }
        }
        if families.iter().any(|raw| !raw.trim().is_empty()) {
            self.generic_fallbacks += 1;
        }
        Family::SansSerif
    }
}

fn cosmic_align(align: TextAlign) -> CosmicAlign {
    match align {
        TextAlign::Start => CosmicAlign::Left,
        TextAlign::Center => CosmicAlign::Center,
        TextAlign::End => CosmicAlign::Right,
        TextAlign::Justify => CosmicAlign::Justified,
    }
}

fn apply_text_transform(text: &str, transform: TextTransform) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    match transform {
        TextTransform::None => Cow::Borrowed(text),
        TextTransform::Uppercase => Cow::Owned(text.to_uppercase()),
        TextTransform::Lowercase => Cow::Owned(text.to_lowercase()),
        TextTransform::Capitalize => {
            let mut out = String::with_capacity(text.len());
            let mut start_of_word = true;
            for ch in text.chars() {
                if ch.is_whitespace() {
                    out.push(ch);
                    start_of_word = true;
                } else if start_of_word {
                    out.extend(ch.to_uppercase());
                    start_of_word = false;
                } else {
                    out.push(ch);
                }
            }
            Cow::Owned(out)
        }
    }
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn measure_cache_key(text: &str, style: &TextStyleSpec, max_width: Option<f32>) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    for family in &style.families {
        family.hash(&mut hasher);
    }
    0xf2u8.hash(&mut hasher);
    style.size.to_bits().hash(&mut hasher);
    style.weight.hash(&mut hasher);
    style.line_height.to_bits().hash(&mut hasher);
    style.letter_spacing.to_bits().hash(&mut hasher);
    style.italic.hash(&mut hasher);
    format!(
        "{:?}|{:?}|{:?}|{:?}",
        style.text_align, style.truncate, style.text_transform, style.underline
    )
    .hash(&mut hasher);
    match max_width {
        Some(width) => {
            1u8.hash(&mut hasher);
            width.to_bits().hash(&mut hasher);
        }
        None => 0u8.hash(&mut hasher),
    }
    hasher.finish()
}

fn raster_cache_key(text: &str, style: &TextStyleSpec, width: f32, height: f32, scale: f32) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    for family in &style.families {
        family.hash(&mut hasher);
    }
    0xffu8.hash(&mut hasher);
    style.size.to_bits().hash(&mut hasher);
    style.weight.hash(&mut hasher);
    style.line_height.to_bits().hash(&mut hasher);
    style.letter_spacing.to_bits().hash(&mut hasher);
    style.italic.hash(&mut hasher);
    (style.text_align as u8).hash(&mut hasher);
    match style.text_transform {
        TextTransform::None => 0u8.hash(&mut hasher),
        TextTransform::Uppercase => 1u8.hash(&mut hasher),
        TextTransform::Lowercase => 2u8.hash(&mut hasher),
        TextTransform::Capitalize => 3u8.hash(&mut hasher),
    }
    style.underline.hash(&mut hasher);
    match style.truncate {
        None => 0u8.hash(&mut hasher),
        Some(Truncate::Ellipsis) => 1u8.hash(&mut hasher),
        Some(Truncate::Clamp(lines)) => {
            2u8.hash(&mut hasher);
            lines.hash(&mut hasher);
        }
    }
    style.color.r.to_bits().hash(&mut hasher);
    style.color.g.to_bits().hash(&mut hasher);
    style.color.b.to_bits().hash(&mut hasher);
    style.color.a.to_bits().hash(&mut hasher);
    width.to_bits().hash(&mut hasher);
    height.to_bits().hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    hasher.finish()
}

const BUNDLED_FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Geist-Regular.ttf"),
    include_bytes!("../assets/fonts/Geist-Italic.ttf"),
    include_bytes!("../assets/fonts/Geist-Medium.ttf"),
    include_bytes!("../assets/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Geist-Bold.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../assets/fonts/GeistMono-Medium.ttf"),
];

/// Font bytes bundled into the renderer (Geist + Geist Mono, SIL OFL).
pub(crate) fn bundled_font_data() -> &'static [&'static [u8]] {
    BUNDLED_FONTS
}

fn logical_line_height(style: &TextStyleSpec) -> f32 {
    let size = if style.size.is_finite() && style.size > 0.0 {
        style.size
    } else {
        DEFAULT_FONT_SIZE
    };
    let multiplier = if style.line_height.is_finite() && style.line_height > 0.0 {
        style.line_height
    } else {
        DEFAULT_LINE_HEIGHT
    };
    size * multiplier
}

fn generic_family(name: &str) -> Option<Family<'static>> {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "sans-serif" | "system-ui" | "ui-sans-serif" | "-apple-system" | "blinkmacsystemfont" => {
            Some(Family::SansSerif)
        }
        "serif" | "ui-serif" => Some(Family::Serif),
        "monospace" | "ui-monospace" => Some(Family::Monospace),
        "cursive" => Some(Family::Cursive),
        "fantasy" => Some(Family::Fantasy),
        _ => None,
    }
}

fn line_global_starts(buffer: &Buffer) -> Vec<usize> {
    let mut starts = Vec::with_capacity(buffer.lines.len());
    let mut offset = 0usize;
    for line in &buffer.lines {
        starts.push(offset);
        offset = offset
            .saturating_add(line.text().len())
            .saturating_add(line.ending().as_str().len());
    }
    starts
}

fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn blend_straight(
    pixels: &mut [u8],
    width: usize,
    x: usize,
    y: usize,
    source: [f32; 3],
    source_alpha: f32,
) {
    let Some(index) = y
        .checked_mul(width)
        .and_then(|row| row.checked_add(x))
        .and_then(|pixel| pixel.checked_mul(4))
    else {
        return;
    };
    let Some(dest) = pixels.get_mut(index..index + 4) else {
        return;
    };
    let dest_alpha = f32::from(dest[3]) / 255.0;
    let out_alpha = source_alpha + dest_alpha * (1.0 - source_alpha);
    if out_alpha <= 0.0 {
        dest.fill(0);
        return;
    }
    for (channel, source_value) in source.into_iter().enumerate() {
        let dest_value = f32::from(dest[channel]) / 255.0;
        let out = (source_value * source_alpha + dest_value * dest_alpha * (1.0 - source_alpha))
            / out_alpha;
        dest[channel] = (out.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    dest[3] = (out_alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_theme::{CompiledTextStyle, ResolvedColor};

    fn has_visible_pixel(image: &TextImage) -> bool {
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0)
    }

    #[test]
    fn default_and_compiled_style() {
        let default = TextStyleSpec::default();
        assert_eq!(default.size, 14.0);
        assert_eq!(default.line_height, 1.4);
        assert_eq!(default.weight, 400);
        assert!(default.families.is_empty());
        assert_eq!(default.color, Color::BLACK);

        let theme = WgpuTheme::light();
        let compiled = CompiledStyle {
            foreground: Some(ResolvedColor::new(10, 20, 30, 1.0)),
            text: Some(CompiledTextStyle {
                font_family: Some("'Geist', 'Noto Sans SC', sans-serif".into()),
                font_size: Some(CompiledFontSize::Px(20.0)),
                font_weight: Some(600),
                line_height: Some(LineHeight::Multiple(1.5)),
                letter_spacing: Some(0.5),
                italic: Some(true),
                text_transform: None,
                text_align: None,
                truncate: None,
                underline: None,
                color: None,
            }),
            ..CompiledStyle::default()
        };
        let spec = TextStyleSpec::from_compiled(&compiled, &theme);
        assert_eq!(spec.size, 20.0);
        assert_eq!(spec.weight, 600);
        assert_eq!(spec.line_height, 1.5);
        assert_eq!(spec.letter_spacing, 0.5);
        assert!(spec.italic);
        assert_eq!(spec.families[0], "Geist");
        assert_eq!(
            spec.color,
            Color::new(10.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0, 1.0)
        );

        let px_height = CompiledStyle {
            text: Some(CompiledTextStyle {
                font_family: None,
                font_size: Some(CompiledFontSize::Px(10.0)),
                font_weight: None,
                line_height: Some(LineHeight::Px(25.0)),
                letter_spacing: None,
                italic: None,
                text_transform: None,
                text_align: None,
                truncate: None,
                underline: None,
                color: Some(ResolvedColor::new(255, 0, 0, 1.0)),
            }),
            ..CompiledStyle::default()
        };
        let px_spec = TextStyleSpec::from_compiled(&px_height, &theme);
        assert!((px_spec.line_height - 2.5).abs() < 1e-6);
        assert_eq!(px_spec.color, Color::new(1.0, 0.0, 0.0, 1.0));
        assert!(!px_spec.families.is_empty());
    }

    #[test]
    fn near_width_single_line_text_does_not_wrap() {
        let mut engine = TextEngine::new();
        let style = TextStyleSpec {
            size: 13.5,
            line_height: 1.65,
            ..TextStyleSpec::default()
        };
        let natural = engine.measure("Card body copy", &style, None);
        assert_eq!(natural.line_count, 1);
        let near = engine.measure("Card body copy", &style, Some(natural.width - 0.001));
        assert_eq!(near.line_count, 1);
        assert!((near.height - natural.height).abs() < 0.01);
        let narrow = engine.measure("Card body copy", &style, Some(natural.width - 20.0));
        assert_eq!(narrow.line_count, 2);
    }

    #[test]
    fn measure_wrap_and_spacing() {
        let mut engine = TextEngine::new();
        let style = TextStyleSpec::default();

        let single = engine.measure("hello", &style, None);
        assert_eq!(single.line_count, 1);
        assert!(single.width > 0.0);
        assert!((single.height - 19.6).abs() < 0.05);

        let long = "the quick brown fox jumps over the lazy dog";
        let unconstrained = engine.measure(long, &style, None);
        assert_eq!(unconstrained.line_count, 1);
        let wrapped = engine.measure(long, &style, Some(70.0));
        assert!(wrapped.line_count > 1, "expected wrapping: {wrapped:?}");
        assert!(wrapped.height > unconstrained.height);
        assert!(wrapped.width <= 70.5, "wrapped width {}", wrapped.width);

        let spaced_style = TextStyleSpec {
            letter_spacing: 3.0,
            ..style.clone()
        };
        let spaced = engine.measure("hello", &spaced_style, None);
        assert!(spaced.width > single.width);

        let empty = engine.measure("", &style, None);
        assert_eq!(empty.width, 0.0);
        assert_eq!(empty.line_count, 1);
    }

    #[test]
    fn rasterize_and_cjk() {
        let mut engine = TextEngine::new();
        let red = TextStyleSpec {
            color: Color::new(1.0, 0.0, 0.0, 1.0),
            ..TextStyleSpec::default()
        };

        let image = engine.rasterize("Hello", &red, 120.0, 40.0, 2.0);
        assert_eq!(image.width, 240);
        assert_eq!(image.height, 80);
        assert_eq!(image.pixels.len(), 240 * 80 * 4);
        assert_eq!(image.scale_factor, 2.0);
        assert!(has_visible_pixel(&image));
        for pixel in image.pixels.as_chunks::<4>().0 {
            if pixel[3] > 0 {
                // Straight alpha keeps the source color, not premultiplied RGB.
                assert_eq!(pixel[0], 255);
                assert_eq!(pixel[1], 0);
                assert_eq!(pixel[2], 0);
            }
        }

        let cjk_metrics = engine.measure("你好世界", &TextStyleSpec::default(), None);
        assert_eq!(cjk_metrics.line_count, 1);
        assert!(cjk_metrics.width > 0.0);
        assert!(cjk_metrics.height >= 14.0 * 1.4);

        let cjk_image = engine.rasterize("你好世界", &red, 120.0, 40.0, 1.0);
        assert_eq!(cjk_image.width, 120);
        assert_eq!(cjk_image.height, 40);
        assert!(has_visible_pixel(&cjk_image));

        let empty = engine.rasterize("Hello", &red, 0.0, 40.0, 1.0);
        assert_eq!(empty.width, 0);
        assert_eq!(empty.height, 0);
        assert!(empty.pixels.is_empty());
    }

    #[test]
    fn caret_and_hit_test() {
        let mut engine = TextEngine::new();
        let style = TextStyleSpec::default();
        let text = "abc";

        let x0 = engine.caret_x(text, &style, 0, None);
        let x1 = engine.caret_x(text, &style, 1, None);
        let x3 = engine.caret_x(text, &style, 3, None);
        assert!(x0.abs() < 0.5);
        assert!(x1 > x0);
        assert!(x3 > x1);

        assert_eq!(engine.hit_test(text, &style, 0.0, 8.0, None), Some(0));
        assert_eq!(engine.hit_test(text, &style, 500.0, 8.0, None), Some(3));
        let middle = (x1 + engine.caret_x(text, &style, 2, None)) / 2.0;
        let hit = engine.hit_test(text, &style, middle, 8.0, None).unwrap();
        assert!((1..=2).contains(&hit), "middle hit offset {hit}");

        let wrapped_text = "hello world again";
        let wrapped = engine.measure(wrapped_text, &style, Some(60.0));
        assert!(wrapped.line_count >= 2);
        let caret = engine.caret_x(wrapped_text, &style, 12, Some(60.0));
        assert!(caret.is_finite() && caret >= 0.0);
        let hit = engine
            .hit_test(wrapped_text, &style, 5.0, 25.0, Some(60.0))
            .expect("wrapped hit");
        assert!(hit <= wrapped_text.len());
        assert!(wrapped_text.is_char_boundary(hit));

        let multiline = "ab\ncd";
        let second_line = engine.caret_x(multiline, &style, 3, None);
        assert!(second_line < engine.caret_x(multiline, &style, 5, None));
        let hit = engine
            .hit_test(multiline, &style, 0.5, 28.0, None)
            .expect("multiline hit");
        assert!((3..=5).contains(&hit), "second-line hit {hit}");
    }

    fn visible_bounds_x(image: &TextImage) -> Option<(u32, u32)> {
        let mut min_x = u32::MAX;
        let mut max_x = 0u32;
        let mut any = false;
        for y in 0..image.height {
            for x in 0..image.width {
                let idx = ((y * image.width + x) * 4 + 3) as usize;
                if image.pixels[idx] > 0 {
                    any = true;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        any.then_some((min_x, max_x))
    }

    #[test]
    fn compiled_text_style_fields_and_defaults() {
        let default = TextStyleSpec::default();
        assert_eq!(default.text_align, TextAlign::Start);
        assert_eq!(default.truncate, None);
        assert_eq!(default.text_transform, TextTransform::None);
        assert!(!default.underline);

        let theme = WgpuTheme::light();
        let compiled = CompiledStyle {
            text: Some(CompiledTextStyle {
                font_family: None,
                font_size: None,
                font_weight: None,
                line_height: None,
                letter_spacing: None,
                italic: None,
                text_transform: Some(TextTransform::Uppercase),
                text_align: Some(TextAlign::Center),
                truncate: Some(Truncate::Clamp(2)),
                underline: Some(true),
                color: None,
            }),
            ..CompiledStyle::default()
        };
        let spec = TextStyleSpec::from_compiled(&compiled, &theme);
        assert_eq!(spec.text_align, TextAlign::Center);
        assert_eq!(spec.truncate, Some(Truncate::Clamp(2)));
        assert_eq!(spec.text_transform, TextTransform::Uppercase);
        assert!(spec.underline);
    }

    #[test]
    fn text_alignment_positions_glyphs() {
        let mut engine = TextEngine::new();
        let base = TextStyleSpec {
            size: 20.0,
            color: Color::new(0.0, 0.0, 0.0, 1.0),
            ..TextStyleSpec::default()
        };
        let left = TextStyleSpec {
            text_align: TextAlign::Start,
            ..base.clone()
        };
        let center = TextStyleSpec {
            text_align: TextAlign::Center,
            ..base.clone()
        };
        let right = TextStyleSpec {
            text_align: TextAlign::End,
            ..base
        };
        let left_img = engine.rasterize("Hi", &left, 200.0, 40.0, 1.0);
        let center_img = engine.rasterize("Hi", &center, 200.0, 40.0, 1.0);
        let right_img = engine.rasterize("Hi", &right, 200.0, 40.0, 1.0);
        let (left_min, left_max) = visible_bounds_x(&left_img).expect("left pixels");
        let (center_min, center_max) = visible_bounds_x(&center_img).expect("center pixels");
        let (right_min, right_max) = visible_bounds_x(&right_img).expect("right pixels");
        assert!(left_min < 10, "left-aligned starts near x=0: {left_min}");
        assert!(
            center_min > left_max + 40,
            "centered text shifted right: left={left_min}..{left_max} center={center_min}..{center_max}"
        );
        assert!(
            right_max > center_max + 40,
            "right-aligned text near right edge: center={center_min}..{center_max} right={right_min}..{right_max}"
        );
        assert!(right_max >= 190, "right edge {right_max}");
    }

    #[test]
    fn underline_adds_pixels_in_style_color() {
        let mut engine = TextEngine::new();
        let red = Color::new(1.0, 0.0, 0.0, 1.0);
        let plain = TextStyleSpec {
            size: 20.0,
            color: red,
            ..TextStyleSpec::default()
        };
        let underlined = TextStyleSpec {
            underline: true,
            ..plain.clone()
        };
        let plain_img = engine.rasterize("Hi", &plain, 100.0, 40.0, 1.0);
        let underlined_img = engine.rasterize("Hi", &underlined, 100.0, 40.0, 1.0);
        let count = |image: &TextImage| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[3] > 0)
                .count()
        };
        assert!(
            count(&underlined_img) > count(&plain_img) + 4,
            "underline should add a visible line of pixels"
        );
        // The underline is drawn in the text color.
        let has_red = underlined_img
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0 && pixel[0] > 200 && pixel[1] < 40);
        assert!(has_red);
    }

    #[test]
    fn ellipsis_truncates_single_line_to_width() {
        let mut engine = TextEngine::new();
        let plain = TextStyleSpec::default();
        let ellipsis = TextStyleSpec {
            truncate: Some(Truncate::Ellipsis),
            ..TextStyleSpec::default()
        };
        let long = "The quick brown fox jumps over the lazy dog";
        let full = engine.measure(long, &plain, None);
        let wrapped = engine.measure(long, &plain, Some(80.0));
        assert!(wrapped.line_count > 1, "plain wraps: {wrapped:?}");
        let truncated = engine.measure(long, &ellipsis, Some(80.0));
        assert_eq!(truncated.line_count, 1);
        assert!(
            truncated.width <= 80.5,
            "truncated width {}",
            truncated.width
        );
        assert!(
            truncated.width < full.width,
            "truncated {} < full {}",
            truncated.width,
            full.width
        );
        let image = engine.rasterize(long, &ellipsis, 80.0, 30.0, 1.0);
        assert!(has_visible_pixel(&image));

        // Clamp limits line count and ends with an ellipsis when overflowing.
        let clamp = TextStyleSpec {
            truncate: Some(Truncate::Clamp(2)),
            ..TextStyleSpec::default()
        };
        let clamped = engine.measure(long, &clamp, Some(80.0));
        assert!(clamped.line_count <= 2, "clamped {clamped:?}");
    }

    #[test]
    fn text_transform_applies_consistently() {
        let mut engine = TextEngine::new();
        let plain = TextStyleSpec::default();
        let upper = TextStyleSpec {
            text_transform: TextTransform::Uppercase,
            ..TextStyleSpec::default()
        };
        let lower = TextStyleSpec {
            text_transform: TextTransform::Lowercase,
            ..TextStyleSpec::default()
        };
        let capitalize = TextStyleSpec {
            text_transform: TextTransform::Capitalize,
            ..TextStyleSpec::default()
        };

        let transformed_upper = engine.measure("hello", &upper, None);
        let expected_upper = engine.measure("HELLO", &plain, None);
        assert!((transformed_upper.width - expected_upper.width).abs() < 0.5);

        let transformed_lower = engine.measure("HELLO", &lower, None);
        let expected_lower = engine.measure("hello", &plain, None);
        assert!((transformed_lower.width - expected_lower.width).abs() < 0.5);

        let transformed_cap = engine.measure("hello world", &capitalize, None);
        let expected_cap = engine.measure("Hello World", &plain, None);
        assert!((transformed_cap.width - expected_cap.width).abs() < 0.5);

        // Transform participates in the raster cache key.
        let upper_img = engine.rasterize("hello", &upper, 80.0, 30.0, 1.0);
        let plain_img = engine.rasterize("HELLO", &plain, 80.0, 30.0, 1.0);
        assert_eq!(upper_img.width, plain_img.width);
        assert_eq!(upper_img.pixels.len(), plain_img.pixels.len());
    }

    #[test]
    fn bundled_geist_fonts_are_loaded() {
        let mut engine = TextEngine::new();
        let style = TextStyleSpec {
            families: vec!["Geist".into(), "Noto Sans SC".into(), "sans-serif".into()],
            ..Default::default()
        };
        let metrics = engine.measure("Geist typography", &style, None);
        assert!(metrics.width > 0.0 && metrics.height > 0.0);
        assert_eq!(engine.fallback_count(), 0, "{:?}", engine.fallback_report());
        let mono = TextStyleSpec {
            families: vec!["Geist Mono".into(), "monospace".into()],
            ..Default::default()
        };
        assert!(engine.measure("fn main() {}", &mono, None).width > 0.0);
        assert_eq!(engine.fallback_count(), 0, "{:?}", engine.fallback_report());
    }

    #[test]
    fn font_fallback_is_reported() {
        let mut engine = TextEngine::new();
        assert_eq!(engine.fallback_count(), 0);
        assert!(engine.fallback_families().is_empty());
        let style = TextStyleSpec {
            families: vec!["Definitely Not A Real Font 98765".to_string()],
            ..TextStyleSpec::default()
        };
        let metrics = engine.measure("hello", &style, None);
        assert!(metrics.width > 0.0);
        assert_eq!(engine.fallback_count(), 1);
        assert_eq!(
            engine.fallback_families(),
            &["Definitely Not A Real Font 98765".to_string()]
        );
        assert!(engine.generic_fallback_count() >= 1);
        let report = engine.take_fallback_report();
        assert_eq!(report.unavailable_requests, 1);
        assert_eq!(report.families.len(), 1);
        assert_eq!(engine.fallback_count(), 0);
        assert!(engine.fallback_families().is_empty());
    }
}
