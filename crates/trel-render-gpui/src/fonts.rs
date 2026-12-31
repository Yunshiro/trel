//! Host-provided font resource loading into GPUI's text system.
//!
//! Trel never bundles or downloads font files. Hosts may register local
//! `.ttf`/`.otf`/`.ttc` resources (or already-loaded bytes) with GPUI's
//! [`TextSystem::add_fonts`] before opening a window, or configure
//! [`crate::RenderOptions`] so `open_window`/`run` registers them automatically.
//! GPUI 0.3 backs this with DirectWrite's in-memory font loader on Windows,
//! CoreText/font-kit on macOS and cosmic-text/fontdb on Linux.
//!
//! Files are validated before being handed to GPUI: empty paths, unsupported
//! extensions, non-regular files/symlinks, oversized files and invalid font
//! container signatures are rejected with structured errors. Directory scans
//! are non-recursive, deterministic (sorted by file name) and report skipped
//! entries as warnings.

use std::borrow::Cow;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Font, FontFallbacks, FontStyle, FontWeight, SharedString, TextSystem};

/// Font file extensions accepted by [`load_font_file`]/[`scan_font_dir`].
pub const FONT_FILE_EXTENSIONS: [&str; 3] = ["ttf", "otf", "ttc"];
/// Maximum size of a single font file or in-memory font asset (32 MiB).
pub const MAX_FONT_FILE_BYTES: usize = 32 * 1024 * 1024;
/// Maximum number of font files accepted from one directory scan.
pub const MAX_FONT_DIR_FILES: usize = 32;
/// Maximum combined font bytes accepted from one directory/options batch (128 MiB).
pub const MAX_FONT_DIR_BYTES: usize = 128 * 1024 * 1024;

/// A validated in-memory font asset plus descriptor metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontAsset {
    /// Host-facing family/descriptor name (not a network or bundled asset id).
    pub name: String,
    /// Raw font container bytes (TTF/OTF/TTC).
    pub bytes: Arc<[u8]>,
    /// CSS-style weight (100..=900) recorded on the descriptor.
    pub weight: u16,
    /// Font style recorded on the descriptor.
    pub style: FontStyle,
}

impl FontAsset {
    /// Returns the raw font container bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Builds a GPUI [`Font`] descriptor for this asset with the shared CJK
    /// fallback chain appended so host-provided fonts do not lose mixed-script
    /// glyph coverage.
    pub fn font(&self) -> Font {
        let mut fallbacks = crate::text::cjk_fallbacks();
        fallbacks.retain(|family| !family.eq_ignore_ascii_case(&self.name));
        Font {
            family: SharedString::from(self.name.clone()),
            features: Default::default(),
            fallbacks: Some(FontFallbacks::from_fonts(fallbacks)),
            weight: FontWeight(self.weight as f32),
            style: self.style,
        }
    }
}

/// A non-fatal problem encountered while scanning/registering a font resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontWarning {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for FontWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

/// Result of registering one or more font resources into GPUI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontRegistration {
    /// Labels (font names or file paths) whose bytes were added to the text system.
    pub registered: Vec<String>,
    /// Combined bytes registered into GPUI's text system.
    pub total_bytes: usize,
    /// Non-fatal issues skipped while scanning/registering.
    pub warnings: Vec<FontWarning>,
}

/// Validated directory scan result (no bytes loaded yet).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontDirectoryScan {
    /// Sorted, validated font paths.
    pub files: Vec<PathBuf>,
    /// Skipped entries and reasons.
    pub warnings: Vec<FontWarning>,
    /// Combined metadata size of `files`.
    pub total_bytes: usize,
}

/// Errors from font resource validation or GPUI registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontError {
    EmptyPath,
    UnsupportedExtension {
        path: PathBuf,
        extension: Option<String>,
    },
    NotFound {
        path: PathBuf,
    },
    NotRegularFile {
        path: PathBuf,
    },
    SymbolicLink {
        path: PathBuf,
    },
    NotDirectory {
        path: PathBuf,
    },
    TooLarge {
        path: PathBuf,
        size: u64,
        limit: usize,
    },
    TooManyFonts {
        directory: PathBuf,
        count: usize,
        limit: usize,
    },
    TotalTooLarge {
        source: PathBuf,
        total: usize,
        limit: usize,
    },
    EmptyFontName,
    InvalidFontName {
        name: String,
    },
    InvalidWeight {
        weight: u16,
    },
    EmptyFontData {
        label: String,
    },
    InvalidFontData {
        label: String,
        reason: &'static str,
    },
    NoUsableFonts {
        directory: PathBuf,
        warnings: Vec<FontWarning>,
    },
    Io {
        path: PathBuf,
        message: String,
    },
    TextSystem {
        message: String,
    },
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyPath => write!(f, "font path is empty"),
            Self::UnsupportedExtension { path, extension } => match extension {
                Some(extension) => write!(
                    f,
                    "unsupported font extension '.{extension}' for {} (allowed: .ttf, .otf, .ttc)",
                    path.display()
                ),
                None => write!(
                    f,
                    "missing font extension for {} (allowed: .ttf, .otf, .ttc)",
                    path.display()
                ),
            },
            Self::NotFound { path } => write!(f, "font path does not exist: {}", path.display()),
            Self::NotRegularFile { path } => {
                write!(f, "font path is not a regular file: {}", path.display())
            }
            Self::SymbolicLink { path } => write!(
                f,
                "symbolic links are not allowed as font resources: {}",
                path.display()
            ),
            Self::NotDirectory { path } => {
                write!(f, "font directory path is not a directory: {}", path.display())
            }
            Self::TooLarge {
                path,
                size,
                limit,
            } => write!(
                f,
                "font file {} is too large ({size} bytes; limit {limit} bytes)",
                path.display()
            ),
            Self::TooManyFonts {
                directory,
                count,
                limit,
            } => write!(
                f,
                "font directory {} has too many font files ({count}; limit {limit})",
                directory.display()
            ),
            Self::TotalTooLarge {
                source,
                total,
                limit,
            } => write!(
                f,
                "font resources from {} exceed the total size limit ({total} bytes; limit {limit} bytes)",
                source.display()
            ),
            Self::EmptyFontName => write!(f, "font name must not be empty"),
            Self::InvalidFontName { name } => write!(
                f,
                "invalid font name {name:?} (must be at most 128 non-control characters)"
            ),
            Self::InvalidWeight { weight } => {
                write!(f, "invalid font weight {weight} (expected 100..=900)")
            }
            Self::EmptyFontData { label } => write!(f, "font data for {label} is empty"),
            Self::InvalidFontData { label, reason } => {
                write!(f, "invalid font data for {label}: {reason}")
            }
            Self::NoUsableFonts {
                directory,
                warnings,
            } => write!(
                f,
                "no usable .ttf/.otf/.ttc fonts found in {} ({} skipped)",
                directory.display(),
                warnings.len()
            ),
            Self::Io { path, message } => {
                write!(f, "I/O error for {}: {message}", path.display())
            }
            Self::TextSystem { message } => {
                write!(f, "GPUI text system rejected font registration: {message}")
            }
        }
    }
}

impl std::error::Error for FontError {}

/// Creates and validates an in-memory font asset for later registration.
///
/// `name` is the host-facing descriptor name (trimmed, non-empty, at most 128
/// non-control characters), `weight` must be a CSS-style 100..=900 value and
/// `style` is the GPUI [`FontStyle`]. `bytes` must be a non-empty TTF/OTF/TTC
/// container within [`MAX_FONT_FILE_BYTES`].
pub fn font_from_bytes(
    name: impl Into<String>,
    bytes: impl AsRef<[u8]>,
    weight: u16,
    style: FontStyle,
) -> Result<FontAsset, FontError> {
    let raw_name = name.into();
    let data = bytes.as_ref();
    let name = validate_font_parts(&raw_name, data, weight)?;
    Ok(FontAsset {
        name: name.to_string(),
        bytes: Arc::from(data),
        weight,
        style,
    })
}

fn validate_font_parts<'a>(
    raw_name: &'a str,
    data: &[u8],
    weight: u16,
) -> Result<&'a str, FontError> {
    let name = raw_name.trim();
    if name.is_empty() {
        return Err(FontError::EmptyFontName);
    }
    if name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err(FontError::InvalidFontName {
            name: raw_name.to_string(),
        });
    }
    if !(100..=900).contains(&weight) {
        return Err(FontError::InvalidWeight { weight });
    }
    if data.is_empty() {
        return Err(FontError::EmptyFontData {
            label: name.to_string(),
        });
    }
    if data.len() > MAX_FONT_FILE_BYTES {
        return Err(FontError::TooLarge {
            path: PathBuf::from(name),
            size: data.len() as u64,
            limit: MAX_FONT_FILE_BYTES,
        });
    }
    validate_font_magic(data, name)?;
    Ok(name)
}

fn validate_font_magic(data: &[u8], label: &str) -> Result<(), FontError> {
    if data.is_empty() {
        return Err(FontError::EmptyFontData {
            label: label.to_string(),
        });
    }
    if data.starts_with(&[0x00, 0x01, 0x00, 0x00])
        || data.starts_with(b"OTTO")
        || data.starts_with(b"ttcf")
        || data.starts_with(b"true")
    {
        Ok(())
    } else {
        Err(FontError::InvalidFontData {
            label: label.to_string(),
            reason: "unsupported or invalid font container signature (expected TTF/OTF/TTC)",
        })
    }
}

fn io_error(path: &Path, error: io::Error) -> FontError {
    if error.kind() == io::ErrorKind::NotFound {
        FontError::NotFound {
            path: path.to_path_buf(),
        }
    } else {
        FontError::Io {
            path: path.to_path_buf(),
            message: error.to_string(),
        }
    }
}

fn font_extension(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
}

fn is_allowed_extension(extension: &str) -> bool {
    FONT_FILE_EXTENSIONS.contains(&extension)
}

/// Validates a font file path without reading its contents.
///
/// Rejects empty paths, extensions other than `.ttf`/`.otf`/`.ttc`,
/// missing paths, symlinks, non-regular files, empty files and files larger
/// than [`MAX_FONT_FILE_BYTES`]. Returns the file size in bytes.
pub fn validate_font_file(path: &Path) -> Result<u64, FontError> {
    if path.as_os_str().is_empty() {
        return Err(FontError::EmptyPath);
    }
    let extension = font_extension(path);
    match extension.as_deref() {
        Some(extension) if is_allowed_extension(extension) => {}
        _ => {
            return Err(FontError::UnsupportedExtension {
                path: path.to_path_buf(),
                extension,
            });
        }
    }
    let metadata = fs::symlink_metadata(path).map_err(|error| io_error(path, error))?;
    if metadata.file_type().is_symlink() {
        return Err(FontError::SymbolicLink {
            path: path.to_path_buf(),
        });
    }
    if !metadata.file_type().is_file() {
        return Err(FontError::NotRegularFile {
            path: path.to_path_buf(),
        });
    }
    let size = metadata.len();
    if size == 0 {
        return Err(FontError::InvalidFontData {
            label: path.display().to_string(),
            reason: "font file is empty",
        });
    }
    if size > MAX_FONT_FILE_BYTES as u64 {
        return Err(FontError::TooLarge {
            path: path.to_path_buf(),
            size,
            limit: MAX_FONT_FILE_BYTES,
        });
    }
    Ok(size)
}

/// Validates and reads a font file, checking its container signature.
pub fn load_font_file(path: &Path) -> Result<Vec<u8>, FontError> {
    validate_font_file(path)?;
    let data = fs::read(path).map_err(|error| io_error(path, error))?;
    if data.len() > MAX_FONT_FILE_BYTES {
        return Err(FontError::TooLarge {
            path: path.to_path_buf(),
            size: data.len() as u64,
            limit: MAX_FONT_FILE_BYTES,
        });
    }
    validate_font_magic(&data, &path.display().to_string())?;
    Ok(data)
}

/// Scans a directory (non-recursively) for allowed font files.
///
/// Non-font files are ignored; files with unsupported font extensions,
/// symlinks, non-regular entries, oversized files and unreadable entries are
/// skipped with warnings. Font files are returned sorted by file name and
/// bounded by [`MAX_FONT_DIR_FILES`]/[`MAX_FONT_DIR_BYTES`]. Returns
/// [`FontError::NoUsableFonts`] when no allowed font file remains.
pub fn scan_font_dir(dir: &Path) -> Result<FontDirectoryScan, FontError> {
    if dir.as_os_str().is_empty() {
        return Err(FontError::EmptyPath);
    }
    let metadata = fs::symlink_metadata(dir).map_err(|error| io_error(dir, error))?;
    if metadata.file_type().is_symlink() {
        return Err(FontError::SymbolicLink {
            path: dir.to_path_buf(),
        });
    }
    if !metadata.is_dir() {
        return Err(FontError::NotDirectory {
            path: dir.to_path_buf(),
        });
    }
    let read_dir = fs::read_dir(dir).map_err(|error| io_error(dir, error))?;
    let mut entries = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|error| io_error(dir, error))?;
        entries.push(entry.path());
    }
    entries.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

    let mut files = Vec::new();
    let mut warnings = Vec::new();
    let mut total_bytes = 0u64;
    for path in entries {
        let extension = font_extension(&path);
        let is_font_extension = extension.as_deref().is_some_and(is_allowed_extension);
        let looks_like_unsupported_font = extension.as_deref().is_some_and(|extension| {
            matches!(
                extension,
                "woff" | "woff2" | "eot" | "pfb" | "pfa" | "t1" | "dfont"
            )
        });
        if !is_font_extension {
            if looks_like_unsupported_font {
                warnings.push(FontWarning {
                    path,
                    message: format!(
                        "skipped unsupported font extension '.{}' (allowed: .ttf, .otf, .ttc)",
                        extension.unwrap_or_default()
                    ),
                });
            }
            continue;
        }
        match validate_font_file(&path) {
            Ok(size) => {
                if files.len() >= MAX_FONT_DIR_FILES {
                    return Err(FontError::TooManyFonts {
                        directory: dir.to_path_buf(),
                        count: files.len() + 1,
                        limit: MAX_FONT_DIR_FILES,
                    });
                }
                let next_total = total_bytes.saturating_add(size);
                if next_total > MAX_FONT_DIR_BYTES as u64 {
                    return Err(FontError::TotalTooLarge {
                        source: dir.to_path_buf(),
                        total: usize::try_from(next_total).unwrap_or(usize::MAX),
                        limit: MAX_FONT_DIR_BYTES,
                    });
                }
                total_bytes = next_total;
                files.push(path);
            }
            Err(error) => warnings.push(FontWarning {
                path: path.clone(),
                message: error.to_string(),
            }),
        }
    }
    if files.is_empty() {
        return Err(FontError::NoUsableFonts {
            directory: dir.to_path_buf(),
            warnings,
        });
    }
    Ok(FontDirectoryScan {
        files,
        warnings,
        total_bytes: usize::try_from(total_bytes).unwrap_or(usize::MAX),
    })
}

type FontEntries = Vec<(String, Vec<u8>)>;

struct LoadedFontDir {
    entries: FontEntries,
    warnings: Vec<FontWarning>,
}

fn load_font_dir_entries(directory: &Path) -> Result<LoadedFontDir, FontError> {
    let scan = scan_font_dir(directory)?;
    let mut warnings = scan.warnings;
    let mut entries = FontEntries::new();
    let mut total = 0usize;
    for path in scan.files {
        match load_font_file(&path) {
            Ok(bytes) => {
                total = total.saturating_add(bytes.len());
                if total > MAX_FONT_DIR_BYTES {
                    return Err(FontError::TotalTooLarge {
                        source: directory.to_path_buf(),
                        total,
                        limit: MAX_FONT_DIR_BYTES,
                    });
                }
                entries.push((path.display().to_string(), bytes));
            }
            Err(error) => warnings.push(FontWarning {
                path: path.clone(),
                message: error.to_string(),
            }),
        }
    }
    if entries.is_empty() {
        return Err(FontError::NoUsableFonts {
            directory: directory.to_path_buf(),
            warnings,
        });
    }
    Ok(LoadedFontDir { entries, warnings })
}

pub(crate) fn register_prepared(
    text_system: &TextSystem,
    entries: Vec<(String, Vec<u8>)>,
    mut warnings: Vec<FontWarning>,
) -> Result<FontRegistration, FontError> {
    let mut unique: Vec<(String, Vec<u8>)> = Vec::new();
    for (label, bytes) in entries {
        if unique
            .iter()
            .any(|(_, existing)| existing.as_slice() == bytes.as_slice())
        {
            warnings.push(FontWarning {
                path: PathBuf::from(label),
                message: "skipped duplicate font data already queued in this batch".to_string(),
            });
            continue;
        }
        unique.push((label, bytes));
    }
    if unique.is_empty() {
        return Ok(FontRegistration {
            registered: Vec::new(),
            total_bytes: 0,
            warnings,
        });
    }
    let total_bytes = unique.iter().map(|(_, bytes)| bytes.len()).sum();
    let registered = unique
        .iter()
        .map(|(label, _)| label.clone())
        .collect::<Vec<_>>();
    let fonts: Vec<Cow<'static, [u8]>> = unique
        .into_iter()
        .map(|(_, bytes)| Cow::Owned(bytes))
        .collect();
    text_system
        .add_fonts(fonts)
        .map_err(|error| FontError::TextSystem {
            message: format!("{error:#}"),
        })?;
    Ok(FontRegistration {
        registered,
        total_bytes,
        warnings,
    })
}

/// Validates and registers in-memory font assets with a GPUI [`TextSystem`].
pub fn register_font_assets(
    text_system: &TextSystem,
    assets: impl IntoIterator<Item = FontAsset>,
) -> Result<FontRegistration, FontError> {
    let mut entries = Vec::new();
    let mut total = 0usize;
    for asset in assets {
        let name = validate_font_parts(&asset.name, &asset.bytes, asset.weight)?;
        total = total.saturating_add(asset.bytes.len());
        if total > MAX_FONT_DIR_BYTES {
            return Err(FontError::TotalTooLarge {
                source: PathBuf::from("in-memory font assets"),
                total,
                limit: MAX_FONT_DIR_BYTES,
            });
        }
        entries.push((name.to_string(), asset.bytes.to_vec()));
    }
    register_prepared(text_system, entries, Vec::new())
}

/// Validates and registers one font file with a GPUI [`TextSystem`].
pub fn register_font_file_in(
    text_system: &TextSystem,
    path: impl AsRef<Path>,
) -> Result<FontRegistration, FontError> {
    let path = path.as_ref();
    let bytes = load_font_file(path)?;
    register_prepared(
        text_system,
        vec![(path.display().to_string(), bytes)],
        Vec::new(),
    )
}

/// Validates and registers one font file with a GPUI [`App`]'s text system.
pub fn register_font_file(cx: &App, path: impl AsRef<Path>) -> Result<FontRegistration, FontError> {
    let text_system = cx.text_system();
    register_font_file_in(text_system.as_ref(), path)
}

/// Validates and registers every allowed font file in a directory with a GPUI
/// [`TextSystem`].
pub fn register_font_dir_in(
    text_system: &TextSystem,
    directory: impl AsRef<Path>,
) -> Result<FontRegistration, FontError> {
    let directory = directory.as_ref();
    let loaded = load_font_dir_entries(directory)?;
    register_prepared(text_system, loaded.entries, loaded.warnings)
}

/// Validates and registers every allowed font file in a directory with a GPUI
/// [`App`]'s text system.
pub fn register_font_dir(
    cx: &App,
    directory: impl AsRef<Path>,
) -> Result<FontRegistration, FontError> {
    let text_system = cx.text_system();
    register_font_dir_in(text_system.as_ref(), directory)
}

pub(crate) struct PreparedFontSources {
    pub(crate) entries: FontEntries,
    pub(crate) warnings: Vec<FontWarning>,
}

pub(crate) fn prepare_font_sources(
    files: &[PathBuf],
    dirs: &[PathBuf],
    assets: &[FontAsset],
) -> Result<PreparedFontSources, FontError> {
    let mut entries = FontEntries::new();
    let mut warnings = Vec::new();
    let mut total = 0usize;
    let mut push_entry =
        |label: String, bytes: Vec<u8>, total: &mut usize| -> Result<(), FontError> {
            *total = total.saturating_add(bytes.len());
            if *total > MAX_FONT_DIR_BYTES {
                return Err(FontError::TotalTooLarge {
                    source: PathBuf::from("configured font sources"),
                    total: *total,
                    limit: MAX_FONT_DIR_BYTES,
                });
            }
            entries.push((label, bytes));
            Ok(())
        };
    for asset in assets {
        let name = validate_font_parts(&asset.name, &asset.bytes, asset.weight)?;
        push_entry(name.to_string(), asset.bytes.to_vec(), &mut total)?;
    }
    for directory in dirs {
        let loaded = load_font_dir_entries(directory)?;
        warnings.extend(loaded.warnings);
        for (label, bytes) in loaded.entries {
            push_entry(label, bytes, &mut total)?;
        }
    }
    for file in files {
        let bytes = load_font_file(file)?;
        let label = file.display().to_string();
        push_entry(label, bytes, &mut total)?;
    }
    let _ = total;
    Ok(PreparedFontSources { entries, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp/trel-font-tests")
            .join(format!(
                "{}-{}-{}",
                label,
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or_default()
            ));
        fs::create_dir_all(&base).expect("create temp test dir");
        base
    }

    fn ttf_header() -> Vec<u8> {
        let mut bytes = vec![0x00, 0x01, 0x00, 0x00];
        bytes.extend_from_slice(&[0u8; 12]);
        bytes
    }

    struct RecordingTextSystem {
        added: Mutex<Vec<Vec<u8>>>,
        inner: gpui::NoopTextSystem,
    }

    impl Default for RecordingTextSystem {
        fn default() -> Self {
            Self {
                added: Mutex::default(),
                inner: gpui::NoopTextSystem::new(),
            }
        }
    }

    impl gpui::PlatformTextSystem for RecordingTextSystem {
        fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> gpui::Result<()> {
            let mut added = self.added.lock().expect("lock recording text system");
            for font in fonts {
                added.push(font.into_owned());
            }
            self.inner.add_fonts(Vec::new())
        }

        fn all_font_names(&self) -> Vec<String> {
            self.inner.all_font_names()
        }

        fn font_id(&self, descriptor: &Font) -> gpui::Result<gpui::FontId> {
            self.inner.font_id(descriptor)
        }

        fn font_metrics(&self, font_id: gpui::FontId) -> gpui::FontMetrics {
            self.inner.font_metrics(font_id)
        }

        fn typographic_bounds(
            &self,
            font_id: gpui::FontId,
            glyph_id: gpui::GlyphId,
        ) -> gpui::Result<gpui::Bounds<f32>> {
            self.inner.typographic_bounds(font_id, glyph_id)
        }

        fn advance(
            &self,
            font_id: gpui::FontId,
            glyph_id: gpui::GlyphId,
        ) -> gpui::Result<gpui::Size<f32>> {
            self.inner.advance(font_id, glyph_id)
        }

        fn glyph_for_char(&self, font_id: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
            self.inner.glyph_for_char(font_id, ch)
        }

        fn glyph_raster_bounds(
            &self,
            params: &gpui::RenderGlyphParams,
        ) -> gpui::Result<gpui::Bounds<gpui::DevicePixels>> {
            self.inner.glyph_raster_bounds(params)
        }

        fn rasterize_glyph(
            &self,
            params: &gpui::RenderGlyphParams,
            raster_bounds: gpui::Bounds<gpui::DevicePixels>,
        ) -> gpui::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
            self.inner.rasterize_glyph(params, raster_bounds)
        }

        fn layout_line(
            &self,
            text: &str,
            font_size: gpui::Pixels,
            runs: &[gpui::FontRun],
        ) -> gpui::LineLayout {
            self.inner.layout_line(text, font_size, runs)
        }

        fn recommended_rendering_mode(
            &self,
            font_id: gpui::FontId,
            font_size: gpui::Pixels,
        ) -> gpui::TextRenderingMode {
            self.inner.recommended_rendering_mode(font_id, font_size)
        }
    }

    #[test]
    fn font_from_bytes_validates_and_builds_descriptor() {
        let asset = font_from_bytes("  Trel Sans  ", ttf_header(), 650, FontStyle::Italic)
            .expect("valid asset");
        assert_eq!(asset.name, "Trel Sans");
        assert_eq!(asset.weight, 650);
        assert_eq!(asset.style, FontStyle::Italic);
        assert_eq!(asset.bytes(), ttf_header().as_slice());
        let descriptor = asset.font();
        assert_eq!(descriptor.family.as_ref(), "Trel Sans");
        assert_eq!(descriptor.weight, FontWeight(650.0));
        assert_eq!(descriptor.style, FontStyle::Italic);
        let fallbacks = descriptor.fallbacks.expect("asset font has fallbacks");
        assert!(fallbacks
            .fallback_list()
            .iter()
            .any(|family| family == crate::text::NOTO_SANS_SC));
        if cfg!(target_os = "windows") {
            assert!(fallbacks
                .fallback_list()
                .iter()
                .any(|family| family == crate::text::MICROSOFT_YAHEI));
        }
        let noto_asset = font_from_bytes(
            crate::text::NOTO_SANS_SC,
            ttf_header(),
            400,
            FontStyle::Normal,
        )
        .expect("valid CJK-named asset");
        assert!(!noto_asset
            .font()
            .fallbacks
            .expect("fallbacks")
            .fallback_list()
            .iter()
            .any(|family| family == crate::text::NOTO_SANS_SC));

        for signature in [&b"OTTO"[..], b"ttcf", b"true", &[0x00, 0x01, 0x00, 0x00]] {
            let mut bytes = signature.to_vec();
            bytes.extend_from_slice(&[0u8; 8]);
            assert!(font_from_bytes("Okay", bytes, 400, FontStyle::Normal).is_ok());
        }
    }

    #[test]
    fn font_from_bytes_rejects_bad_inputs() {
        assert_eq!(
            font_from_bytes("   ", ttf_header(), 400, FontStyle::Normal),
            Err(FontError::EmptyFontName)
        );
        assert!(matches!(
            font_from_bytes("Bad\nName", ttf_header(), 400, FontStyle::Normal),
            Err(FontError::InvalidFontName { .. })
        ));
        assert_eq!(
            font_from_bytes("x".repeat(129), ttf_header(), 400, FontStyle::Normal),
            Err(FontError::InvalidFontName {
                name: "x".repeat(129)
            })
        );
        assert_eq!(
            font_from_bytes("Trel", ttf_header(), 99, FontStyle::Normal),
            Err(FontError::InvalidWeight { weight: 99 })
        );
        assert_eq!(
            font_from_bytes("Trel", ttf_header(), 901, FontStyle::Normal),
            Err(FontError::InvalidWeight { weight: 901 })
        );
        assert_eq!(
            font_from_bytes("Trel", Vec::new(), 400, FontStyle::Normal),
            Err(FontError::EmptyFontData {
                label: "Trel".to_string()
            })
        );
        assert!(matches!(
            font_from_bytes("Trel", b"wOF2-not-a-ttf", 400, FontStyle::Normal),
            Err(FontError::InvalidFontData { .. })
        ));
        let oversized = vec![0u8; MAX_FONT_FILE_BYTES + 1];
        assert!(matches!(
            font_from_bytes("Huge", oversized, 400, FontStyle::Normal),
            Err(FontError::TooLarge { .. })
        ));
    }

    #[test]
    fn validate_and_load_font_file_checks_paths_and_contents() {
        assert_eq!(validate_font_file(Path::new("")), Err(FontError::EmptyPath));
        let dir = temp_dir("file-validation");
        let missing = dir.join("missing.ttf");
        assert_eq!(
            validate_font_file(&missing),
            Err(FontError::NotFound {
                path: missing.clone()
            })
        );
        let unsupported = dir.join("font.woff2");
        fs::write(&unsupported, ttf_header()).expect("write unsupported");
        assert_eq!(
            validate_font_file(&unsupported),
            Err(FontError::UnsupportedExtension {
                path: unsupported.clone(),
                extension: Some("woff2".to_string())
            })
        );
        let no_ext = dir.join("font");
        fs::write(&no_ext, ttf_header()).expect("write no extension");
        assert_eq!(
            validate_font_file(&no_ext),
            Err(FontError::UnsupportedExtension {
                path: no_ext.clone(),
                extension: None
            })
        );
        let directory_with_font_ext = dir.join("directory.ttf");
        fs::create_dir(&directory_with_font_ext).expect("create directory");
        assert_eq!(
            validate_font_file(&directory_with_font_ext),
            Err(FontError::NotRegularFile {
                path: directory_with_font_ext.clone()
            })
        );
        let empty = dir.join("empty.otf");
        fs::write(&empty, []).expect("write empty");
        assert!(matches!(
            validate_font_file(&empty),
            Err(FontError::InvalidFontData { .. })
        ));
        let fake = dir.join("fake.ttf");
        fs::write(&fake, b"not a real font file").expect("write fake");
        assert!(matches!(
            load_font_file(&fake),
            Err(FontError::InvalidFontData { .. })
        ));
        let good = dir.join("good.TTF");
        let header = ttf_header();
        fs::write(&good, &header).expect("write good");
        assert_eq!(validate_font_file(&good).unwrap(), header.len() as u64);
        assert_eq!(load_font_file(&good).unwrap(), header);

        let oversized = dir.join("oversized.ttf");
        let file = fs::File::create(&oversized).expect("create oversized");
        file.set_len(MAX_FONT_FILE_BYTES as u64 + 1)
            .expect("set length");
        assert!(matches!(
            validate_font_file(&oversized),
            Err(FontError::TooLarge { .. })
        ));
    }

    #[test]
    fn scan_font_dir_sorts_and_warns_about_bad_entries() {
        let dir = temp_dir("scan-dir");
        let header = ttf_header();
        fs::write(dir.join("b.ttf"), &header).expect("write b");
        fs::write(dir.join("a.otf"), &header).expect("write a");
        fs::write(dir.join("notes.txt"), b"ignore me").expect("write notes");
        fs::write(dir.join("web.woff2"), &header).expect("write woff2");
        fs::create_dir(dir.join("c.ttf")).expect("create dir with font extension");

        let scan = scan_font_dir(&dir).expect("scan directory");
        assert_eq!(scan.files, vec![dir.join("a.otf"), dir.join("b.ttf")]);
        assert_eq!(scan.total_bytes, header.len() * 2);
        assert_eq!(scan.warnings.len(), 2);
        assert!(scan
            .warnings
            .iter()
            .any(|warning| warning.path == dir.join("web.woff2")
                && warning.message.contains("unsupported font extension")));
        assert!(scan
            .warnings
            .iter()
            .any(|warning| warning.path == dir.join("c.ttf")
                && warning.message.contains("not a regular file")));

        let empty_dir = temp_dir("scan-empty");
        let error = scan_font_dir(&empty_dir).expect_err("empty dir rejected");
        assert!(matches!(
            error,
            FontError::NoUsableFonts { warnings, .. } if warnings.is_empty()
        ));
        let file_as_dir = dir.join("a.otf");
        assert_eq!(
            scan_font_dir(&file_as_dir),
            Err(FontError::NotDirectory { path: file_as_dir })
        );
    }

    #[test]
    fn scan_font_dir_enforces_file_count_limit() {
        let dir = temp_dir("scan-limit");
        let header = ttf_header();
        for index in 0..MAX_FONT_DIR_FILES {
            fs::write(dir.join(format!("{index:02}.ttf")), &header).expect("write font");
        }
        let scan = scan_font_dir(&dir).expect("scan at limit");
        assert_eq!(scan.files.len(), MAX_FONT_DIR_FILES);
        fs::write(dir.join("extra.ttf"), &header).expect("write extra font");
        assert!(matches!(
            scan_font_dir(&dir),
            Err(FontError::TooManyFonts { count, limit, .. })
                if count == MAX_FONT_DIR_FILES + 1 && limit == MAX_FONT_DIR_FILES
        ));
    }

    #[test]
    fn register_font_assets_calls_gpui_text_system_add_fonts() {
        let recorder = Arc::new(RecordingTextSystem::default());
        let text_system = TextSystem::new(recorder.clone());
        let asset = font_from_bytes("Brand Sans", ttf_header(), 500, FontStyle::Normal)
            .expect("valid asset");
        let report = register_font_assets(&text_system, [asset.clone()]).expect("register");
        assert_eq!(report.registered, vec!["Brand Sans".to_string()]);
        assert_eq!(report.total_bytes, asset.bytes.len());
        assert!(report.warnings.is_empty());
        let added = recorder.added.lock().expect("lock recording text system");
        assert_eq!(added.as_slice(), &[asset.bytes.to_vec()]);

        let empty = register_font_assets(&text_system, Vec::new()).expect("empty batch");
        assert!(empty.registered.is_empty());
        assert_eq!(empty.total_bytes, 0);
    }

    #[test]
    fn register_font_file_and_dir_paths_validate_before_gpui() {
        let recorder = Arc::new(RecordingTextSystem::default());
        let text_system = TextSystem::new(recorder.clone());
        let dir = temp_dir("register-files");
        let good = dir.join("good.ttf");
        let header = ttf_header();
        fs::write(&good, &header).expect("write good font");

        let report = register_font_file_in(&text_system, &good).expect("register file");
        assert_eq!(report.registered, vec![good.display().to_string()]);
        assert_eq!(report.total_bytes, header.len());

        let missing = dir.join("missing.ttf");
        assert_eq!(
            register_font_file_in(&text_system, &missing),
            Err(FontError::NotFound { path: missing })
        );

        let bad = dir.join("bad.ttf");
        fs::write(&bad, b"garbage").expect("write bad font");
        let dir_report = register_font_dir_in(&text_system, &dir).expect("register dir");
        assert_eq!(dir_report.registered, vec![good.display().to_string()]);
        assert_eq!(dir_report.warnings.len(), 1);
        assert!(dir_report.warnings[0].message.contains("invalid font data"));
    }

    #[test]
    fn register_font_assets_rejects_manually_constructed_invalid_assets() {
        let recorder = Arc::new(RecordingTextSystem::default());
        let text_system = TextSystem::new(recorder.clone());
        let invalid_name = FontAsset {
            name: "   ".to_string(),
            bytes: Arc::from(ttf_header()),
            weight: 400,
            style: FontStyle::Normal,
        };
        assert_eq!(
            register_font_assets(&text_system, [invalid_name]),
            Err(FontError::EmptyFontName)
        );
        let bad_weight = FontAsset {
            name: "Bad Weight".to_string(),
            bytes: Arc::from(ttf_header()),
            weight: 50,
            style: FontStyle::Normal,
        };
        assert_eq!(
            register_font_assets(&text_system, [bad_weight]),
            Err(FontError::InvalidWeight { weight: 50 })
        );
        let bad_data = FontAsset {
            name: "Bad Data".to_string(),
            bytes: Arc::from(&b"not a font"[..]),
            weight: 400,
            style: FontStyle::Normal,
        };
        assert!(matches!(
            register_font_assets(&text_system, [bad_data]),
            Err(FontError::InvalidFontData { .. })
        ));
        assert!(
            recorder
                .added
                .lock()
                .expect("lock recording text system")
                .is_empty(),
            "invalid assets must be rejected before reaching GPUI"
        );
    }

    #[test]
    fn register_font_assets_deduplicates_identical_bytes_with_warning() {
        let recorder = Arc::new(RecordingTextSystem::default());
        let text_system = TextSystem::new(recorder.clone());
        let first = font_from_bytes("Dup A", ttf_header(), 400, FontStyle::Normal).expect("first");
        let second =
            font_from_bytes("Dup B", ttf_header(), 500, FontStyle::Normal).expect("second");
        let report =
            register_font_assets(&text_system, [first, second]).expect("deduplicated register");
        assert_eq!(report.registered, vec!["Dup A".to_string()]);
        assert_eq!(report.total_bytes, ttf_header().len());
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].message.contains("duplicate"));
        assert_eq!(
            recorder
                .added
                .lock()
                .expect("lock recording text system")
                .len(),
            1
        );
    }

    #[test]
    fn render_options_register_fonts_uses_app_text_system_and_reports_errors() {
        let app = gpui::TestAppContext::single();
        let dir = temp_dir("options-register");
        let good = dir.join("good.ttf");
        fs::write(&good, ttf_header()).expect("write good font");
        let mut otf_bytes = b"OTTO".to_vec();
        otf_bytes.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let asset =
            font_from_bytes("Trel Test", &otf_bytes, 400, FontStyle::Normal).expect("asset");
        let options = crate::RenderOptions::default()
            .register_font_file(&good)
            .register_font_asset(asset);
        let report = app.update(|cx| options.register_fonts(cx).expect("register fonts"));
        assert_eq!(report.registered.len(), 2);
        assert!(report.warnings.is_empty());
        assert_eq!(report.total_bytes, ttf_header().len() + otf_bytes.len());

        let built = crate::RenderOptions::default()
            .font_from_bytes("Built Inline", &otf_bytes, 700, FontStyle::Italic)
            .expect("font_from_bytes builder");
        assert_eq!(built.font_assets.len(), 1);
        assert_eq!(built.font_assets[0].name, "Built Inline");
        assert_eq!(built.font_assets[0].weight, 700);
        assert_eq!(built.font_assets[0].style, FontStyle::Italic);
        assert_eq!(
            crate::RenderOptions::default()
                .font_from_bytes(" ", &otf_bytes, 400, FontStyle::Normal)
                .err(),
            Some(FontError::EmptyFontName)
        );

        let missing = dir.join("missing.ttf");
        let bad_options = crate::RenderOptions::default().register_font_file(&missing);
        let error = app.update(|cx| bad_options.register_fonts(cx).unwrap_err());
        assert_eq!(error, FontError::NotFound { path: missing });
    }

    #[test]
    fn render_options_font_dir_reports_skipped_entries() {
        let app = gpui::TestAppContext::single();
        let dir = temp_dir("options-dir");
        let good = dir.join("good.ttf");
        fs::write(&good, ttf_header()).expect("write good font");
        fs::write(dir.join("bad.ttf"), b"garbage").expect("write bad font");
        fs::write(dir.join("notes.txt"), b"ignored").expect("write notes");
        let options = crate::RenderOptions::default().font_dir(&dir);
        let report = app.update(|cx| options.register_fonts(cx).expect("register dir"));
        assert_eq!(report.registered, vec![good.display().to_string()]);
        assert_eq!(report.total_bytes, ttf_header().len());
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].path.ends_with("bad.ttf"));
        assert!(report.warnings[0].message.contains("invalid font data"));
    }
}
