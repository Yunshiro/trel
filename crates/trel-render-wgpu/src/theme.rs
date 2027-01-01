//! Backend-neutral theme/token wrapper for the wgpu renderer.
//!
//! The renderer consumes `trel_theme::CompiledStyle` directly through the
//! shared `StyleResolver`; this module only parses the handful of token values
//! needed by layout, text defaults and the window shell.

use std::env;

use trel_core::Node;
use trel_theme::{CompiledStyle, StyleResolver, Theme, ThemeScheme};

use crate::types::Color;

/// Light or dark token set selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    #[default]
    Light,
    Dark,
}

impl ColorScheme {
    pub fn from_env() -> Self {
        match env::var("TREL_COLOR_SCHEME") {
            Ok(value) if value.eq_ignore_ascii_case("dark") => ColorScheme::Dark,
            _ => ColorScheme::Light,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, ColorScheme::Dark)
    }
}

/// Font stack role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontRole {
    Display,
    Body,
    Mono,
}

/// Resolved tokens + source theme for one scheme.
#[derive(Clone, Debug)]
pub struct WgpuTheme {
    pub scheme: ColorScheme,
    pub source: Theme,
    fallback: Theme,
    pub warnings: Vec<String>,
}

impl WgpuTheme {
    pub fn new(theme: &Theme, scheme: ColorScheme) -> Self {
        Self {
            scheme,
            source: theme.clone(),
            fallback: Theme::shadcn_zinc(),
            warnings: Vec::new(),
        }
    }

    pub fn light() -> Self {
        Self::new(&Theme::shadcn_zinc(), ColorScheme::Light)
    }

    pub fn dark() -> Self {
        Self::new(&Theme::shadcn_zinc(), ColorScheme::Dark)
    }

    pub fn from_scheme(scheme: ColorScheme) -> Self {
        Self::new(&Theme::shadcn_zinc(), scheme)
    }

    pub fn style_resolver(&self) -> StyleResolver<'_> {
        StyleResolver::new(
            &self.source,
            match self.scheme {
                ColorScheme::Light => ThemeScheme::Light,
                ColorScheme::Dark => ThemeScheme::Dark,
            },
        )
    }

    pub fn resolve_style(&self, node: &Node) -> CompiledStyle {
        if node.role == trel_core::Role::Button
            && node
                .variant
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
        {
            let effective = if button_is_primary(node) {
                "primary"
            } else {
                "secondary"
            };
            return self.style_resolver().resolve(
                node.role,
                Some(effective),
                node.size.as_deref(),
                &node.state,
                node.style.as_ref(),
            );
        }
        self.style_resolver().resolve_node(node)
    }

    fn is_dark_scheme(&self) -> bool {
        self.scheme.is_dark()
    }

    /// Resolves a semantic token (`surface.canvas`) or CSS variable
    /// (`--surface-canvas`) against the active theme, falling back to the
    /// built-in shadcn Zinc token set.
    pub fn raw_token(&self, name: &str) -> Option<&str> {
        if let Some(value) = self.lookup_token(&self.source, name) {
            return Some(value);
        }
        let value = self.lookup_token(&self.fallback, name)?;
        Some(value)
    }

    fn lookup_token<'a>(&self, theme: &'a Theme, name: &str) -> Option<&'a str> {
        if let Some(value) = theme.resolve_token(name, self.is_dark_scheme()) {
            return Some(value);
        }
        if let Some(value) = theme.get(name) {
            return Some(if self.is_dark_scheme() {
                theme.get_dark(name).unwrap_or(value)
            } else {
                value
            });
        }
        None
    }

    pub fn token_color(&self, name: &str) -> Color {
        self.raw_token(name)
            .and_then(trel_theme::ResolvedColor::parse)
            .map(Color::from_resolved)
            .unwrap_or(Color::TRANSPARENT)
    }

    pub fn token_color_or(&self, name: &str, fallback: Color) -> Color {
        self.raw_token(name)
            .and_then(trel_theme::ResolvedColor::parse)
            .map(Color::from_resolved)
            .unwrap_or(fallback)
    }

    pub fn token_px(&self, name: &str) -> Option<f32> {
        self.raw_token(name).and_then(parse_px)
    }

    pub fn space(&self, key: &str, fallback: f32) -> f32 {
        self.token_px(&format!("--space-{key}")).unwrap_or(fallback)
    }

    pub fn radius(&self, key: &str, fallback: f32) -> f32 {
        self.token_px(&format!("--radius-{key}"))
            .unwrap_or(fallback)
    }

    pub fn font_size(&self, key: &str, fallback: f32) -> f32 {
        self.token_px(&format!("--font-size-{key}"))
            .unwrap_or(fallback)
    }

    pub fn font_stack(&self, role: FontRole) -> String {
        let token = match role {
            FontRole::Display => "--font-display",
            FontRole::Body => "--font-body",
            FontRole::Mono => "--font-mono",
        };
        self.raw_token(token)
            .unwrap_or("'Geist', 'Noto Sans SC', sans-serif")
            .to_string()
    }

    pub fn font_families(&self, role: FontRole) -> Vec<String> {
        parse_font_stack(&self.font_stack(role))
    }

    pub fn background(&self) -> Color {
        self.token_color_or("--bg-canvas", Color::WHITE)
    }

    pub fn foreground(&self) -> Color {
        self.token_color_or("--ink-primary", Color::BLACK)
    }

    pub fn border(&self) -> Color {
        self.token_color_or(
            "--border-default",
            self.token_color_or("--border-hairline", Color::BLACK),
        )
    }

    pub fn muted_foreground(&self) -> Color {
        self.token_color_or("--text-secondary", self.foreground())
    }

    pub fn focus_ring(&self) -> Color {
        self.token_color_or(
            "--focus-ring",
            self.token_color_or("--border-focus", Color::BLACK),
        )
    }
}

fn button_is_primary(node: &Node) -> bool {
    let label = node.label.to_ascii_lowercase();
    node.id.ends_with("/primary")
        || node.id.ends_with("/new")
        || label.starts_with("save")
        || label.starts_with("create")
        || label.starts_with("new ")
}

/// Parses a CSS px token (`12px`) or bare number.
pub fn parse_px(raw: &str) -> Option<f32> {
    let raw = raw.trim();
    let value = raw.strip_suffix("px").unwrap_or(raw).trim();
    value.parse::<f32>().ok().filter(|value| value.is_finite())
}

/// Splits a CSS font-family stack into raw family names in priority order.
pub fn parse_font_stack(stack: &str) -> Vec<String> {
    stack
        .split(',')
        .map(|part| {
            part.trim()
                .trim_matches(|c| c == '\'' || c == '"')
                .trim()
                .to_string()
        })
        .filter(|part| !part.is_empty())
        .collect()
}
