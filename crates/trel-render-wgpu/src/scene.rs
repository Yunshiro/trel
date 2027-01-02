//! Semantic tree + layout + resolved theme → backend-neutral display list.
//!
//! The scene is intentionally small: solid/gradient rounded rectangles with
//! per-corner radii, borders, multi-layer shadows, SVG icon images and
//! positioned text runs. The wgpu painter consumes these commands directly,
//! and snapshot tests can inspect the same command list without touching GPU
//! state.

use std::collections::HashMap;
use std::sync::Arc;

use trel_core::{Action, Node, Overflow, Role, SemanticTree, TextAlign, TextTransform};
use trel_theme::{
    CompiledBackground, CompiledBorder, CompiledFontSize, CompiledStyle, ResolvedColor,
    ResolvedDimension,
};

use crate::content;
use crate::layout::{icon_glyph, LayoutResult};
use crate::text::{TextEngine, TextStyleSpec};
use crate::theme::WgpuTheme;
use crate::types::{Color, PathCommand, PathOp as PathCommandOp, Point, Radii, Rect, Size};

/// Drop shadow description in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowSpec {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

/// Border description with per-side colors (top, right, bottom, left).
///
/// Disabled sides carry a fully transparent color so the painter can composite
/// all four sides in one rounded-rectangle draw without a separate shader path.
#[derive(Clone, Debug, PartialEq)]
pub struct BorderSpec {
    pub width: f32,
    pub colors: [Color; 4],
}

/// Rounded rect / border / shadow command.
#[derive(Clone, Debug, PartialEq)]
pub struct RectCommand {
    pub rect: Rect,
    pub radii: Radii,
    pub fill: Option<Color>,
    pub border: Option<BorderSpec>,
    pub shadow: Option<ShadowSpec>,
    pub opacity: f32,
    pub clip: Option<Rect>,
    pub z_index: i32,
}

/// One color stop in a linear gradient. `position` is normalized to `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStopSpec {
    pub color: Color,
    pub position: f32,
}

/// Linear gradient rounded rectangle.
///
/// All stops from the compiled style are preserved here (normalized to
/// `0.0..=1.0` and stably sorted by position). The painter is expected to
/// handle at least four stops (for example by sampling first/last/middle when
/// more are supplied).
#[derive(Clone, Debug, PartialEq)]
pub struct GradientCommand {
    pub rect: Rect,
    pub radii: Radii,
    pub stops: Vec<GradientStopSpec>,
    /// Degrees: `0` = left-to-right, `90` = top-to-bottom.
    pub angle_deg: f32,
    pub opacity: f32,
    pub clip: Option<Rect>,
    pub z_index: i32,
}

/// Rasterized image (for example an SVG icon) positioned in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageCommand {
    pub rect: Rect,
    pub image: Arc<crate::paint::RgbaImage>,
    pub clip: Option<Rect>,
    pub z_index: i32,
    pub opacity: f32,
}

/// Positioned text run. The painter rasterizes the string on demand with the
/// shared [`TextEngine`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextCommand {
    pub rect: Rect,
    pub text: String,
    pub style: TextStyleSpec,
    pub clip: Option<Rect>,
    pub z_index: i32,
    pub opacity: f32,
}

/// One paint command in the display list.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneCommand {
    Rect(RectCommand),
    Gradient(GradientCommand),
    Image(ImageCommand),
    Text(TextCommand),
    Path(PathCommand),
}

impl SceneCommand {
    pub fn z_index(&self) -> i32 {
        match self {
            SceneCommand::Rect(cmd) => cmd.z_index,
            SceneCommand::Gradient(cmd) => cmd.z_index,
            SceneCommand::Image(cmd) => cmd.z_index,
            SceneCommand::Text(cmd) => cmd.z_index,
            SceneCommand::Path(cmd) => cmd.z_index,
        }
    }
}

/// Flat display list for one frame (logical pixel coordinates).
#[derive(Clone, Debug)]
pub struct Scene {
    pub size: Size,
    pub background: Color,
    pub commands: Vec<SceneCommand>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            size: Size::ZERO,
            background: Color::TRANSPARENT,
            commands: Vec::new(),
        }
    }
}

/// Options controlling scene construction.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneOptions {
    /// Allow loading local image files referenced through relative paths.
    pub allow_local_images: bool,
    /// Optional asset root; resolved local paths are constrained to this root.
    pub asset_root: Option<std::path::PathBuf>,
    /// Continuous animation clock in seconds (spinner rotation, skeleton
    /// shimmer and indeterminate indicators). Static snapshots pass `0.0`.
    pub animation_time: f32,
    /// Renderer-supplied overlay entrance slide offsets in logical pixels
    /// (positive values shift the overlay and its descendants downward).
    pub overlay_offsets: HashMap<String, f32>,
    /// Whether focus styling/rings should be painted for non-text controls.
    /// Renderer input sets this from keyboard-vs-pointer focus modality;
    /// static snapshots default to `true`.
    pub focus_visible: bool,
    /// Roving focused day for Calendar nodes, keyed by node id.
    pub calendar_focus: HashMap<String, (i32, u32, u32)>,
}

impl Default for SceneOptions {
    fn default() -> Self {
        Self {
            allow_local_images: false,
            asset_root: None,
            animation_time: 0.0,
            overlay_offsets: HashMap::new(),
            focus_visible: true,
            calendar_focus: HashMap::new(),
        }
    }
}

/// Builds a [`Scene`] from a semantic tree, its layout, theme and text engine.
pub struct SceneBuilder;

impl SceneBuilder {
    /// Walks `layout.order` in pre-order, resolving styles through `theme`.
    ///
    /// `scale` affects icon rasterization resolution and optional intrinsic
    /// text measurement (text glyphs are rasterized later by the painter at
    /// the requested scale factor).
    pub fn build(
        tree: &SemanticTree,
        layout: &LayoutResult,
        theme: &WgpuTheme,
        text: &mut TextEngine,
        scale: f32,
    ) -> Scene {
        Self::build_with_overrides(tree, layout, theme, text, scale, None)
    }

    /// Like [`SceneBuilder::build`], but resolves per-node styles from
    /// `style_overrides` first when an entry for the node id is present.
    pub fn build_with_overrides(
        tree: &SemanticTree,
        layout: &LayoutResult,
        theme: &WgpuTheme,
        text: &mut TextEngine,
        scale: f32,
        style_overrides: Option<&std::collections::HashMap<String, trel_theme::CompiledStyle>>,
    ) -> Scene {
        Self::build_with_options(
            tree,
            layout,
            theme,
            text,
            scale,
            style_overrides,
            &SceneOptions::default(),
        )
    }

    /// Like [`SceneBuilder::build_with_overrides`] with explicit media/asset
    /// options (local image allowlist and asset root).
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_options(
        tree: &SemanticTree,
        layout: &LayoutResult,
        theme: &WgpuTheme,
        text: &mut TextEngine,
        scale: f32,
        style_overrides: Option<&std::collections::HashMap<String, trel_theme::CompiledStyle>>,
        options: &SceneOptions,
    ) -> Scene {
        let mut nodes: HashMap<&str, &Node> = HashMap::new();
        let mut parents: HashMap<&str, &str> = HashMap::new();
        for (node, _) in tree.flatten() {
            nodes.insert(node.id.as_str(), node);
            for child in &node.children {
                parents.insert(child.id.as_str(), node.id.as_str());
            }
        }
        let mut slide_by_node: HashMap<&str, f32> = HashMap::new();
        fn collect_slide<'a>(
            node: &'a Node,
            inherited: f32,
            offsets: &HashMap<String, f32>,
            out: &mut HashMap<&'a str, f32>,
        ) {
            let offset = offsets.get(&node.id).copied().unwrap_or(inherited);
            out.insert(node.id.as_str(), offset);
            for child in &node.children {
                collect_slide(child, offset, offsets, out);
            }
        }
        collect_slide(
            &tree.root,
            0.0,
            &options.overlay_offsets,
            &mut slide_by_node,
        );
        let suppressed = carousel_suppressed_ids(tree);
        let collapsed_hidden = crate::layout::collapsed_expansion_descendants(tree);
        // Resolve each node's effective style once per frame. Style resolution
        // is relatively expensive, and opacity/stacking passes reuse the same
        // styles for ancestors repeatedly.
        let mut resolved_styles: HashMap<&str, CompiledStyle> = HashMap::with_capacity(nodes.len());
        for (&id, &node) in &nodes {
            let focus_visible = node.state.focused
                && (options.focus_visible || crate::input::focus_visible_role(node.role));
            let style = if node.state.focused && !focus_visible {
                let mut unfocused = node.clone();
                unfocused.state.focused = false;
                resolve_style_for(id, &unfocused, theme, style_overrides)
            } else {
                resolve_style_for(id, node, theme, style_overrides)
            };
            resolved_styles.insert(id, style);
        }

        let mut z_by_node: HashMap<String, u16> = HashMap::new();
        collect_scene_z(&tree.root, None, &resolved_styles, &mut z_by_node);

        let mut commands: Vec<SceneCommand> = Vec::new();
        for id in &layout.order {
            if suppressed.contains(id.as_str()) || collapsed_hidden.contains(id.as_str()) {
                continue;
            }
            let Some(node) = nodes.get(id.as_str()) else {
                continue;
            };
            let node: &Node = node;
            let Some(layout_box) = layout.boxes.get(id) else {
                continue;
            };
            let focus_visible = node.state.focused
                && (options.focus_visible || crate::input::focus_visible_role(node.role));
            let mut style = resolved_styles
                .get(id.as_str())
                .cloned()
                .unwrap_or_else(|| resolve_style_for(id, node, theme, style_overrides));
            let parent_role = parents
                .get(id.as_str())
                .and_then(|parent_id| nodes.get(parent_id))
                .map(|parent| parent.role);
            let parent_node = parents
                .get(id.as_str())
                .and_then(|parent_id| nodes.get(parent_id).copied());
            if parent_role == Some(Role::CommandPalette) && node.role == Role::Button {
                let query = parent_node
                    .and_then(|parent| parent.value.as_deref())
                    .unwrap_or("")
                    .trim()
                    .to_lowercase();
                if !query.is_empty() && !node.label.to_lowercase().contains(&query) {
                    continue;
                }
            }
            let table_last_row = node.role == Role::Row
                && parent_role == Some(Role::Table)
                && parent_node
                    .and_then(|parent| {
                        parent
                            .children
                            .iter()
                            .rev()
                            .find(|child| child.role == Role::Row)
                    })
                    .is_some_and(|last| last.id == node.id);
            let menu_item_child = matches!(
                parent_role,
                Some(Role::PopupMenu | Role::ContextMenu | Role::CommandPalette)
            ) && matches!(node.role, Role::Button | Role::ListItem);
            if menu_item_child {
                let hovered = node.state.hovered && node.state.enabled;
                let background = if hovered {
                    theme.token_color_or("--surface-hover", Color::new(0.957, 0.957, 0.961, 1.0))
                } else {
                    Color::TRANSPARENT
                };
                let foreground = theme.token_color_or("--ink-primary", theme.foreground());
                let [r, g, b, a] = background.to_rgba8();
                style.background = Some(CompiledBackground::Color(ResolvedColor::new(
                    r,
                    g,
                    b,
                    f32::from(a) / 255.0,
                )));
                let [r, g, b, a] = foreground.to_rgba8();
                let fg = ResolvedColor::new(r, g, b, f32::from(a) / 255.0);
                style.foreground = Some(fg);
                style.border = None;
                style.shadow = None;
                style.radius = Some(trel_theme::CompiledRadius::uniform(6.0));
                if let Some(text) = style.text.as_mut() {
                    text.font_family = Some("body".into());
                    text.font_size = Some(CompiledFontSize::Px(13.0));
                    text.font_weight = Some(400);
                    text.line_height = Some(trel_core::LineHeight::Multiple(1.5));
                    text.letter_spacing = Some(0.0);
                    text.color = Some(fg);
                }
            }
            if node.role == Role::MultiSelect && node.state.expanded == Some(false) {
                style =
                    theme
                        .style_resolver()
                        .resolve(Role::Combobox, None, None, &node.state, None);
                if let Some(text) = style.text.as_mut() {
                    text.font_size = Some(CompiledFontSize::Px(14.0));
                    text.font_weight = Some(400);
                    text.line_height = Some(trel_core::LineHeight::Multiple(1.5));
                    text.color = Some(compiled_color(
                        theme.token_color_or("--text-primary", theme.foreground()),
                    ));
                }
            }
            if node.role == Role::Drawer
                && crate::overlay::drawer_side(node) == crate::overlay::OverlaySide::Left
            {
                if let Some(border) = style.border.as_mut() {
                    let mut sides = border.sides.unwrap_or(trel_core::BorderSides::all());
                    sides.left = false;
                    sides.right = true;
                    border.sides = Some(sides);
                }
                if let Some(shadow) = style.shadow.as_mut() {
                    shadow.css = shadow.css.replacen("-16px", "16px", 1);
                }
            }
            if node.role == Role::Button
                && matches!(
                    parent_role,
                    Some(Role::NavigationBar | Role::NavigationRail)
                )
            {
                let selected = node.state.selected;
                let background = theme
                    .token_color_or(
                        if selected {
                            "--surface-subtle"
                        } else {
                            "--surface-canvas"
                        },
                        Color::TRANSPARENT,
                    )
                    .with_alpha(if selected { 1.0 } else { 0.0 });
                let foreground = theme.token_color_or(
                    if selected {
                        "--text-primary"
                    } else {
                        "--text-secondary"
                    },
                    theme.foreground(),
                );
                let [r, g, b, a] = background.to_rgba8();
                style.background = Some(CompiledBackground::Color(ResolvedColor::new(
                    r,
                    g,
                    b,
                    f32::from(a) / 255.0,
                )));
                let [r, g, b, a] = foreground.to_rgba8();
                let fg = ResolvedColor::new(r, g, b, f32::from(a) / 255.0);
                style.foreground = Some(fg);
                style.border = None;
                if let Some(text) = style.text.as_mut() {
                    text.font_size = Some(CompiledFontSize::Px(11.5));
                    text.font_weight = Some(if selected { 500 } else { 400 });
                    text.color = Some(fg);
                }
            }
            let plain_row = node.role == Role::Row
                && !matches!(parent_role, Some(Role::Table | Role::TreeView));
            let segment_child =
                parent_role == Some(Role::SegmentedButton) && matches!(node.role, Role::Button);
            if plain_row {
                style.background = None;
                style.border = None;
                style.shadow = None;
            }
            if segment_child {
                let selected = node.state.selected;
                let hovered = node.state.hovered;
                let background = theme
                    .token_color_or(
                        if selected {
                            "--accent-default"
                        } else {
                            "--surface-canvas"
                        },
                        Color::TRANSPARENT,
                    )
                    .with_alpha(if selected { 1.0 } else { 0.0 });
                let foreground = theme.token_color_or(
                    if selected {
                        "--accent-ink"
                    } else if hovered {
                        "--text-primary"
                    } else {
                        "--text-secondary"
                    },
                    theme.foreground(),
                );
                let [r, g, b, a] = background.to_rgba8();
                style.background = Some(CompiledBackground::Color(ResolvedColor::new(
                    r,
                    g,
                    b,
                    f32::from(a) / 255.0,
                )));
                let [r, g, b, a] = foreground.to_rgba8();
                let fg = ResolvedColor::new(r, g, b, f32::from(a) / 255.0);
                style.foreground = Some(fg);
                style.border = None;
                style.shadow = None;
                style.radius = Some(trel_theme::CompiledRadius::uniform(6.0));
                if let Some(text) = style.text.as_mut() {
                    text.font_size = Some(CompiledFontSize::Px(12.5));
                    text.font_weight = Some(500);
                    text.color = Some(fg);
                }
            }
            let in_table = matches!(parent_role, Some(Role::Table | Role::Row))
                && matches!(node.role, Role::ColumnHeader | Role::Cell | Role::Row);
            if in_table {
                style.border = None;
                style.shadow = None;
                if node.role == Role::ColumnHeader {
                    style.background = None;
                    style.radius = None;
                    let color = theme.token_color_or(
                        "--text-muted",
                        theme.token_color_or("--ink-muted", self_muted(theme)),
                    );
                    style.foreground = Some(compiled_color(color));
                    set_style_text(&mut style, Some("body"), 13.0, 500, 1.5, color, false);
                } else if node.role == Role::Cell {
                    style.background = None;
                    style.radius = None;
                    let mono = cell_is_mono(node);
                    let raw = node.value.as_deref().unwrap_or("").trim();
                    let editable = node.actions.contains(&Action::SetText)
                        || node.actions.contains(&Action::SetValue);
                    let hovered_row = parent_role == Some(Role::Row)
                        && parent_node.is_some_and(|parent| parent.state.hovered);
                    if mono {
                        let color = if raw.is_empty() {
                            theme.token_color_or(
                                "--text-muted",
                                theme.token_color_or("--ink-muted", self_muted(theme)),
                            )
                        } else {
                            theme.token_color_or(
                                "--text-secondary",
                                theme.token_color_or("--ink-secondary", self_muted(theme)),
                            )
                        };
                        style.foreground = Some(compiled_color(color));
                        set_style_text(
                            &mut style,
                            Some("mono"),
                            12.5,
                            400,
                            1.5,
                            color,
                            editable && hovered_row,
                        );
                    } else {
                        let color = theme.token_color_or("--text-primary", theme.foreground());
                        style.foreground = Some(compiled_color(color));
                        set_style_text(
                            &mut style,
                            Some("body"),
                            14.0,
                            400,
                            1.5,
                            color,
                            editable && hovered_row,
                        );
                    }
                } else if node.role == Role::Row {
                    style.radius = None;
                }
            }
            if parent_role == Some(Role::Breadcrumb) {
                let last = parent_node
                    .and_then(|parent| parent.children.last())
                    .is_some_and(|child| child.id == node.id);
                let color = if last || node.state.hovered {
                    theme.token_color_or("--text-primary", theme.foreground())
                } else {
                    theme.token_color_or(
                        "--text-secondary",
                        theme.token_color_or("--ink-secondary", self_muted(theme)),
                    )
                };
                style.background = None;
                style.border = None;
                style.shadow = None;
                style.radius = None;
                style.foreground = Some(compiled_color(color));
                set_style_text(
                    &mut style,
                    Some("body"),
                    12.5,
                    if last { 500 } else { 400 },
                    1.5,
                    color,
                    !last && node.state.hovered && node.actions.contains(&Action::Click),
                );
            }
            if parent_role == Some(Role::Stepper) {
                style.background = None;
                style.border = None;
                style.shadow = None;
                style.radius = None;
                style.padding = None;
            }
            let mut opacity = effective_opacity(id, &parents, &resolved_styles, style.opacity);
            // Roles without a declared Disabled style still get a consistent
            // dimmed disabled treatment rather than looking enabled.
            if !node.state.enabled && !style.states.contains_key(&trel_core::StyleState::Disabled) {
                opacity *= 0.5;
            }
            if opacity <= 0.0 {
                continue;
            }
            let choice_role = matches!(node.role, Role::Checkbox | Role::Radio | Role::Switch);
            let slider_role = node.role == Role::Slider;
            let z_index = i32::from(z_by_node.get(id.as_str()).copied().unwrap_or_else(|| {
                crate::overlay::effective_z_with_style(node, None, style.z_index)
            }));
            let scroll = ancestor_scroll_translation(id, node.role, &nodes, &parents, layout);
            let slide_y = slide_by_node.get(id.as_str()).copied().unwrap_or(0.0);
            let rect = layout_box.rect.translate(scroll.0, scroll.1 + slide_y);
            let node_clip = effective_clip(layout_box, &style, rect);
            if let Some(clip) = node_clip {
                if clip.is_empty() {
                    continue;
                }
            }
            if rect.is_empty() {
                continue;
            }
            // Cull offscreen/overflowing boxes before emitting any commands.
            if let Some(clip) = node_clip {
                if rect.intersect(clip).is_none() {
                    continue;
                }
            }

            if crate::overlay::is_modal_role(node.role) && node.role != Role::CommandPalette {
                let viewport = Rect::new(0.0, 0.0, layout.viewport.width, layout.viewport.height);
                if !viewport.is_empty() {
                    let scrim = theme.token_color_or("--scrim", Color::new(0.0, 0.0, 0.0, 0.45));
                    if scrim.a > 0.0 {
                        commands.push(SceneCommand::Rect(RectCommand {
                            rect: viewport,
                            radii: Radii::ZERO,
                            fill: Some(scrim),
                            border: None,
                            shadow: None,
                            opacity,
                            clip: None,
                            z_index: z_index.saturating_sub(1),
                        }));
                    }
                }
            }

            let radii = resolve_radii(&style);
            let border = resolve_border(&style);
            let theme_focus_halo = theme
                .raw_token("shadow.focus_halo")
                .or_else(|| theme.raw_token("--focus-halo"));
            let suppress_focus_halo_shadow = focus_visible
                && node.state.enabled
                && style
                    .shadow
                    .as_ref()
                    .is_some_and(|shadow| Some(shadow.css.as_str()) == theme_focus_halo);
            let shadows: Vec<ShadowSpec> = if suppress_focus_halo_shadow {
                Vec::new()
            } else {
                style
                    .shadow
                    .as_ref()
                    .map(|shadow| parse_shadows(&shadow.css))
                    .unwrap_or_default()
            };
            let foreground = resolve_foreground(&style, theme);
            let has_badge_dot = matches!(node.role, Role::Badge | Role::Tag | Role::Chip)
                && node
                    .description
                    .as_deref()
                    .map(|description| description.to_ascii_lowercase().contains("dot"))
                    .unwrap_or(false);
            let has_chevron = matches!(
                node.role,
                Role::Combobox
                    | Role::MultiSelect
                    | Role::DatePicker
                    | Role::TimePicker
                    | Role::ColorPicker
            );
            let raw_content = if layout_box.content_rect.is_empty() {
                rect
            } else {
                layout_box
                    .content_rect
                    .translate(scroll.0, scroll.1 + slide_y)
            };
            let content_rect = raw_content.intersect(rect).unwrap_or(rect);
            let mut text_base_rect = if node.role == Role::ExpansionTile {
                expansion_header_rect(rect, &style)
            } else if node.role == Role::ListItem && !node.children.is_empty() {
                list_item_header_rect(rect, &style)
            } else {
                raw_content.intersect(rect)
            };
            if node.state.busy && node.role == Role::Button {
                if let Some(area) = text_base_rect.as_mut() {
                    if !area.is_empty() {
                        // Reserve room for the leading busy spinner (13px + 8px
                        // gap) and keep the spinner + label group centered.
                        let shift = 21.0_f32.min(area.width);
                        *area = Rect::new(
                            area.x + shift,
                            area.y,
                            (area.width - shift).max(0.0),
                            area.height,
                        );
                    }
                }
            }

            // Shadow layers sit underneath the node body; one shadow-only
            // command per CSS layer allows multi-layer elevation and focus
            // halos without a separate paint path.
            for shadow in shadows {
                commands.push(SceneCommand::Rect(RectCommand {
                    rect,
                    radii,
                    fill: None,
                    border: None,
                    shadow: Some(shadow),
                    opacity,
                    clip: node_clip,
                    z_index,
                }));
            }

            // Focus ring is centered outside the node box for any enabled
            // focused role (overlay surfaces rely on their own focus styling).
            if focus_visible
                && node.state.enabled
                && !choice_role
                && !slider_role
                && node.role != Role::TagInput
                && !crate::overlay::is_overlay_role(node.role)
            {
                push_two_layer_focus_ring(
                    &mut commands,
                    rect,
                    radii,
                    theme,
                    opacity,
                    node_clip,
                    z_index,
                );
            }

            if !choice_role {
                emit_background(
                    &mut commands,
                    rect,
                    radii,
                    &style,
                    border,
                    opacity,
                    node_clip,
                    z_index,
                );
            }

            // Generic hover/selected feedback for roles whose theme styles do
            // not declare explicit state overlays (cards, lists, pickers,
            // data cells, etc.). Roles with declared states already resolve
            // them above and are left untouched.
            let hover_declared = style.states.contains_key(&trel_core::StyleState::Hover);
            let selected_declared = style.states.contains_key(&trel_core::StyleState::Selected);
            let show_hover = node.state.hovered && !hover_declared;
            let show_selected =
                (node.state.selected || node.state.checked == Some(true)) && !selected_declared;
            if !choice_role
                && !plain_row
                && !slider_role
                && !segment_child
                && (show_hover || show_selected)
            {
                let base = if show_selected {
                    theme.token_color_or("--accent-soft", theme.focus_ring())
                } else {
                    theme.token_color_or("--surface-hover", theme.foreground())
                };
                let fill = base.with_alpha(if show_selected { 0.18 } else { 0.10 });
                let state_border = show_selected.then(|| BorderSpec {
                    width: 1.0,
                    colors: [theme.focus_ring().with_alpha(0.45); 4],
                });
                commands.push(SceneCommand::Rect(RectCommand {
                    rect,
                    radii,
                    fill: Some(fill),
                    border: state_border,
                    shadow: None,
                    opacity,
                    clip: node_clip,
                    z_index,
                }));
            }

            if node.role == Role::AppBar {
                let title = node.label.trim();
                if !title.is_empty() {
                    let mut title_style = TextStyleSpec::from_compiled(&style, theme);
                    title_style.families = theme.font_families(crate::theme::FontRole::Body);
                    title_style.size = 14.0;
                    title_style.weight = 600;
                    title_style.line_height = 1.4;
                    title_style.letter_spacing = -0.14;
                    title_style.color = theme.foreground();
                    let width = text
                        .measure(title, &title_style, None)
                        .width
                        .min((rect.width - 32.0).max(0.0));
                    if width > 0.0 {
                        let title_rect = center_text_rect(
                            text,
                            title,
                            &title_style,
                            Rect::new(rect.x + 16.0, rect.y, width, rect.height),
                        );
                        commands.push(SceneCommand::Text(TextCommand {
                            rect: title_rect,
                            text: title.to_string(),
                            style: title_style,
                            clip: node_clip,
                            z_index,
                            opacity,
                        }));
                    }
                }
            }
            if node.role == Role::NavigationDrawer {
                let title = node.label.trim();
                if !title.is_empty() {
                    let mut title_style = TextStyleSpec::from_compiled(&style, theme);
                    title_style.families = theme.font_families(crate::theme::FontRole::Mono);
                    title_style.size = 10.5;
                    title_style.weight = 400;
                    title_style.line_height = 1.5;
                    title_style.letter_spacing = 0.84;
                    title_style.text_transform = TextTransform::Uppercase;
                    title_style.color =
                        theme.token_color_or("--text-tertiary", theme.muted_foreground());
                    let rect_title = Rect::new(
                        rect.x + 24.0,
                        rect.y + 20.0,
                        (rect.width - 48.0).max(0.0),
                        title_style.size * title_style.line_height.max(1.0),
                    );
                    if !rect_title.is_empty() {
                        commands.push(SceneCommand::Text(TextCommand {
                            rect: rect_title,
                            text: title.to_string(),
                            style: title_style,
                            clip: node_clip,
                            z_index,
                            opacity,
                        }));
                    }
                }
            }
            if node.role == Role::Card {
                let title = node.label.trim();
                if !title.is_empty() {
                    let base_left = style
                        .padding
                        .as_ref()
                        .and_then(|padding| padding.left)
                        .map(|dim| match dim {
                            ResolvedDimension::Px(value) => value.max(0.0),
                            ResolvedDimension::Percent(_) => 0.0,
                        })
                        .unwrap_or(24.0);
                    let base_top = style
                        .padding
                        .as_ref()
                        .and_then(|padding| padding.top)
                        .map(|dim| match dim {
                            ResolvedDimension::Px(value) => value.max(0.0),
                            ResolvedDimension::Percent(_) => 0.0,
                        })
                        .unwrap_or(24.0);
                    let mut title_style = TextStyleSpec::from_compiled(&style, theme);
                    title_style.families = theme.font_families(crate::theme::FontRole::Body);
                    title_style.size = 16.0;
                    title_style.weight = 600;
                    title_style.line_height = 1.5;
                    title_style.letter_spacing = -0.16;
                    title_style.color = theme.token_color_or("--text-primary", theme.foreground());
                    let title_rect = Rect::new(
                        rect.x + base_left,
                        rect.y + base_top,
                        (rect.width - base_left * 2.0).max(0.0),
                        24.0_f32.min((rect.bottom() - base_top - rect.y).max(0.0)),
                    );
                    if !title_rect.is_empty() {
                        commands.push(SceneCommand::Text(TextCommand {
                            rect: title_rect,
                            text: title.to_string(),
                            style: title_style,
                            clip: node_clip,
                            z_index,
                            opacity,
                        }));
                    }
                }
            }
            let tab_line_parent = node.role == Role::Tab;

            let nav_child = matches!(
                parent_role,
                Some(Role::NavigationBar | Role::NavigationRail)
            );
            let visual = {
                let mut draw = RoleDraw {
                    commands: &mut commands,
                    theme,
                    text,
                    layout,
                    options,
                    scale,
                    node,
                    rect,
                    content_rect,
                    style: &style,
                    foreground,
                    radii,
                    z_index,
                    opacity,
                    clip: node_clip,
                    tab_line_parent,
                    nav_child,
                    menu_item: menu_item_child,
                    parent_role,
                    table_last_row,
                    focus_visible,
                };
                draw.draw()
            };

            let container_field = node.role == Role::FormField;
            if crate::layout::field_wrapper_role(node.role) || container_field {
                let (top_reserve, bottom_reserve) = if container_field {
                    crate::layout::form_field_metrics(node)
                } else {
                    crate::layout::field_wrapper_metrics(node)
                };
                let label = node.label.trim();
                let hint = if container_field {
                    node.description
                        .as_deref()
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string()
                } else {
                    crate::layout::field_wrapper_hint(node)
                };
                if top_reserve > 0.0 && (!label.is_empty() || !hint.is_empty()) {
                    let row = Rect::new(
                        rect.x,
                        if container_field {
                            rect.y
                        } else {
                            rect.y - top_reserve
                        },
                        rect.width,
                        21.0,
                    );
                    let mut label_style = TextStyleSpec::from_compiled(&style, theme);
                    label_style.families = theme.font_families(crate::theme::FontRole::Body);
                    label_style.size = 14.0;
                    label_style.weight = 500;
                    label_style.line_height = 1.5;
                    label_style.letter_spacing = 0.0;
                    label_style.color = theme.foreground();
                    let mut label_text = label.to_string();
                    if node.state.required {
                        label_text.push_str(" *");
                    }
                    let hint_width = if hint.is_empty() {
                        0.0
                    } else {
                        let mut hint_style = label_style.clone();
                        hint_style.size = 12.0;
                        hint_style.weight = 400;
                        hint_style.line_height = 1.4;
                        hint_style.color =
                            theme.token_color_or("--text-muted", theme.muted_foreground());
                        let label_width = if label_text.is_empty() {
                            0.0
                        } else {
                            text.measure(&label_text, &label_style, None).width
                        };
                        let width = text
                            .measure(&hint, &hint_style, None)
                            .width
                            .min((rect.width - label_width - 8.0).max(0.0));
                        if width > 0.0 {
                            let hint_rect = center_text_rect(
                                text,
                                &hint,
                                &hint_style,
                                Rect::new(row.right() - width, row.y, width, row.height),
                            );
                            commands.push(SceneCommand::Text(TextCommand {
                                rect: hint_rect,
                                text: hint,
                                style: hint_style,
                                clip: node_clip,
                                z_index,
                                opacity,
                            }));
                        }
                        width + 8.0
                    };
                    if !label_text.is_empty() && rect.width > hint_width {
                        let label_rect = center_text_rect(
                            text,
                            &label_text,
                            &label_style,
                            Rect::new(row.x, row.y, rect.width - hint_width, row.height),
                        );
                        commands.push(SceneCommand::Text(TextCommand {
                            rect: label_rect,
                            text: label_text,
                            style: label_style,
                            clip: node_clip,
                            z_index,
                            opacity,
                        }));
                    }
                }
                if bottom_reserve > 0.0 {
                    if let Some(message) = node
                        .state
                        .invalid
                        .as_deref()
                        .map(str::trim)
                        .filter(|message| !message.is_empty())
                    {
                        let error_y = if container_field {
                            rect.bottom() - bottom_reserve + 6.0
                        } else {
                            rect.bottom() + 6.0
                        };
                        if container_field {
                            commands.push(SceneCommand::Rect(RectCommand {
                                rect: Rect::new(rect.x, error_y + 6.0, 6.0, 6.0),
                                radii: Radii::uniform(1.0),
                                fill: Some(theme.token_color_or(
                                    "--status-danger-solid",
                                    Color::new(0.94, 0.27, 0.27, 1.0),
                                )),
                                border: None,
                                shadow: None,
                                opacity,
                                clip: node_clip,
                                z_index,
                            }));
                        }
                        let mut error_style = TextStyleSpec::from_compiled(&style, theme);
                        error_style.families = theme.font_families(crate::theme::FontRole::Body);
                        error_style.size = 12.0;
                        error_style.weight = 400;
                        error_style.line_height = 1.5;
                        error_style.letter_spacing = 0.0;
                        error_style.color = theme.token_color_or(
                            "--status-danger-fg",
                            Color::new(0.73, 0.11, 0.11, 1.0),
                        );
                        let metrics =
                            text.measure(message, &error_style, Some(rect.width.max(1.0)));
                        let height = metrics.height.min(18.0);
                        if height > 0.0 {
                            commands.push(SceneCommand::Text(TextCommand {
                                rect: Rect::new(
                                    rect.x + if container_field { 14.0 } else { 0.0 },
                                    error_y,
                                    (rect.width - if container_field { 14.0 } else { 0.0 })
                                        .max(0.0),
                                    height,
                                ),
                                text: message.to_string(),
                                style: error_style,
                                clip: node_clip,
                                z_index,
                                opacity,
                            }));
                        }
                    }
                }
            }
            if has_badge_dot {
                let dot_x = text_base_rect.map(|rect| rect.x).unwrap_or(rect.x + 8.0);
                let diameter = 6.0f32.min(rect.height).max(2.0);
                commands.push(SceneCommand::Rect(RectCommand {
                    rect: Rect::new(dot_x, rect.center().y - diameter / 2.0, diameter, diameter),
                    radii: Radii::uniform(diameter / 2.0),
                    fill: Some(foreground),
                    border: None,
                    shadow: None,
                    opacity,
                    clip: node_clip,
                    z_index,
                }));
            }

            let display = if node.role == Role::Icon {
                visual.icon_fallback_text
            } else if parent_role == Some(Role::Breadcrumb) {
                let label = node.label.trim();
                (!label.is_empty()).then(|| label.to_string())
            } else if parent_role == Some(Role::Stepper) {
                None
            } else if node.role == Role::Cell
                && cell_is_mono(node)
                && node
                    .value
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .is_empty()
            {
                Some("—".to_string())
            } else if node.role == Role::IconButton && visual.rendered_icon && !nav_child {
                None
            } else if nav_child && matches!(node.role, Role::IconButton | Role::Button) {
                let label = node.label.trim();
                if !label.is_empty() {
                    Some(label.to_string())
                } else {
                    display_text(node)
                }
            } else {
                display_text(node)
            };

            if let Some(display) = display {
                let Some(mut text_rect) = text_base_rect else {
                    continue;
                };
                if text_rect.is_empty() {
                    continue;
                }
                if has_chevron {
                    let width = (text_rect.width - 26.0).max(0.0);
                    if width <= 0.0 {
                        continue;
                    }
                    text_rect = Rect::new(text_rect.x, text_rect.y, width, text_rect.height);
                }
                if has_badge_dot {
                    let width = (text_rect.width - 10.0).max(0.0);
                    if width <= 0.0 {
                        continue;
                    }
                    text_rect = Rect::new(text_rect.x + 10.0, text_rect.y, width, text_rect.height);
                }
                let leading_inset = match node.role {
                    Role::DatePicker | Role::TimePicker => 24.0,
                    Role::ColorPicker => 30.0,
                    Role::Toast => 18.0,
                    _ => 0.0,
                };
                if leading_inset > 0.0 {
                    let width = (text_rect.width - leading_inset).max(0.0);
                    if width <= 0.0 {
                        continue;
                    }
                    text_rect = Rect::new(
                        text_rect.x + leading_inset,
                        text_rect.y,
                        width,
                        text_rect.height,
                    );
                }
                let trailing_inset =
                    if node.role == Role::Toast && node.actions.contains(&Action::Close) {
                        24.0
                    } else {
                        0.0
                    };
                if trailing_inset > 0.0 {
                    let width = (text_rect.width - trailing_inset).max(0.0);
                    if width <= 0.0 {
                        continue;
                    }
                    text_rect = Rect::new(text_rect.x, text_rect.y, width, text_rect.height);
                }
                if let Some(clip) = node_clip {
                    if text_rect.intersect(clip).is_none() {
                        continue;
                    }
                }
                let mut text_style = TextStyleSpec::from_compiled(&style, theme);
                apply_role_text_alignment(node, &style, &mut text_style);
                if menu_item_child {
                    text_style.text_align = TextAlign::Start;
                }
                if crate::layout::field_wrapper_role(node.role)
                    && node
                        .value
                        .as_deref()
                        .map(str::trim)
                        .unwrap_or("")
                        .is_empty()
                {
                    text_style.color =
                        theme.token_color_or("--text-muted", theme.muted_foreground());
                }
                if nav_child {
                    text_style.families = theme.font_families(crate::theme::FontRole::Body);
                    text_style.size = 11.5;
                    text_style.weight = if node.state.selected { 500 } else { 400 };
                    text_style.line_height = 1.3;
                    text_style.letter_spacing = 0.0;
                    text_style.color = foreground;
                    if node.role == Role::IconButton {
                        text_rect = Rect::new(
                            rect.x + 4.0,
                            rect.y + 26.0,
                            (rect.width - 8.0).max(0.0),
                            16.0,
                        );
                        text_style.text_align = TextAlign::Center;
                    }
                }
                if node.role == Role::ListItem {
                    if let Some(description) = node
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|description| !description.is_empty())
                    {
                        let mut desc_style = text_style.clone();
                        desc_style.size = 12.5;
                        desc_style.weight = 400;
                        desc_style.line_height = 1.4;
                        desc_style.letter_spacing = 0.0;
                        desc_style.text_transform = TextTransform::None;
                        desc_style.underline = false;
                        desc_style.color =
                            theme.token_color_or("--text-secondary", theme.muted_foreground());
                        let title_metrics =
                            text.measure(&display, &text_style, Some(text_rect.width.max(1.0)));
                        let desc_metrics =
                            text.measure(description, &desc_style, Some(text_rect.width.max(1.0)));
                        let title_h = title_metrics.height.min(text_rect.height.max(0.0));
                        let desc_h = desc_metrics
                            .height
                            .min((text_rect.height - title_h - 2.0).max(0.0));
                        if title_h > 0.0 {
                            commands.push(SceneCommand::Text(TextCommand {
                                rect: Rect::new(text_rect.x, text_rect.y, text_rect.width, title_h),
                                text: display,
                                style: text_style,
                                clip: node_clip,
                                z_index,
                                opacity,
                            }));
                        }
                        if desc_h > 0.0 {
                            commands.push(SceneCommand::Text(TextCommand {
                                rect: Rect::new(
                                    text_rect.x,
                                    text_rect.y + title_h + 2.0,
                                    text_rect.width,
                                    desc_h,
                                ),
                                text: description.to_string(),
                                style: desc_style,
                                clip: node_clip,
                                z_index,
                                opacity,
                            }));
                        }
                        continue;
                    }
                }
                if node.role == Role::ExpansionTile {
                    let expanded = node.state.expanded == Some(true);
                    let chevron_size = 16.0_f32.min(text_rect.height.max(12.0)).min(16.0);
                    let chevron_rect = Rect::new(
                        text_rect.right() - chevron_size,
                        text_rect.y + (text_rect.height - chevron_size).max(0.0) / 2.0,
                        chevron_size,
                        chevron_size,
                    );
                    if chevron_rect.x >= text_rect.x {
                        commands.push(SceneCommand::Image(ImageCommand {
                            rect: chevron_rect,
                            image: crate::icons::render_icon(
                                if expanded {
                                    "chevron-up"
                                } else {
                                    "chevron-down"
                                },
                                chevron_size,
                                theme.muted_foreground(),
                                scale,
                            )
                            .unwrap_or_else(|| {
                                std::sync::Arc::new(crate::paint::RgbaImage::new(1, 1, vec![0; 4]))
                            }),
                            clip: node_clip,
                            z_index,
                            opacity,
                        }));
                        text_rect.width = (text_rect.width - chevron_size - 6.0).max(0.0);
                    }
                    if let Some(description) = node
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|description| !description.is_empty())
                    {
                        let mut desc_style = TextStyleSpec::from_compiled(&style, theme);
                        desc_style.families = theme.font_families(crate::theme::FontRole::Mono);
                        desc_style.size = 10.5;
                        desc_style.weight = 400;
                        desc_style.line_height = 1.4;
                        desc_style.letter_spacing = 0.0;
                        desc_style.color = theme.muted_foreground();
                        desc_style.text_align = TextAlign::End;
                        let desc_metrics =
                            text.measure(description, &desc_style, Some(text_rect.width.max(1.0)));
                        let desc_width = desc_metrics.width.min(text_rect.width * 0.5);
                        if desc_width > 0.0 && text_rect.width > desc_width + 8.0 {
                            let desc_rect = Rect::new(
                                text_rect.right() - desc_width,
                                text_rect.y
                                    + (text_rect.height - desc_metrics.height).max(0.0) / 2.0,
                                desc_width,
                                desc_metrics.height,
                            );
                            commands.push(SceneCommand::Text(TextCommand {
                                rect: desc_rect,
                                text: description.to_string(),
                                style: desc_style,
                                clip: node_clip,
                                z_index,
                                opacity,
                            }));
                            text_rect.width = (text_rect.width - desc_width - 8.0).max(0.0);
                        }
                    }
                }
                if node.role == Role::RefreshIndicator {
                    let inset = 24.0_f32.min(text_rect.width);
                    text_rect.x += inset;
                    text_rect.width = (text_rect.width - inset).max(0.0);
                }
                if node.role == Role::Status {
                    let diameter = 6.0_f32.min(text_rect.width).min(text_rect.height.max(6.0));
                    let gap = 8.0_f32;
                    let bullet = Rect::new(
                        text_rect.x,
                        text_rect.y + (text_rect.height - diameter).max(0.0) / 2.0,
                        diameter,
                        diameter,
                    );
                    commands.push(SceneCommand::Rect(RectCommand {
                        rect: bullet,
                        radii: Radii::uniform(1.0),
                        fill: Some(theme.token_color_or("--border-strong", theme.border())),
                        border: None,
                        shadow: None,
                        opacity,
                        clip: node_clip,
                        z_index,
                    }));
                    let inset = diameter + gap;
                    if text_rect.width <= inset {
                        continue;
                    }
                    text_rect.x += inset;
                    text_rect.width -= inset;
                }
                if let Some(parent_id) = parents.get(id.as_str()) {
                    if let Some(parent) = nodes.get(parent_id) {
                        if parent.role == Role::Breadcrumb {
                            let is_last = parent
                                .children
                                .last()
                                .is_some_and(|child| child.id == node.id);
                            text_style.color = if is_last {
                                theme.foreground()
                            } else {
                                theme.muted_foreground()
                            };
                        }
                    }
                }
                if vertically_centered_text_role(node.role)
                    && !(nav_child && node.role == Role::IconButton)
                {
                    text_rect = center_text_rect(text, &display, &text_style, text_rect);
                }
                if text_rect.is_empty() {
                    continue;
                }
                commands.push(SceneCommand::Text(TextCommand {
                    rect: text_rect,
                    text: display,
                    style: text_style,
                    clip: node_clip,
                    z_index,
                    opacity,
                }));
            }
        }

        // Stable sort keeps parent backgrounds ahead of child content at equal z.
        commands.sort_by_key(|command| command.z_index());

        Scene {
            size: layout.viewport,
            background: theme.background(),
            commands,
        }
    }
}

fn collect_scene_z(
    node: &Node,
    ancestor_overlay_z: Option<u16>,
    styles: &HashMap<&str, CompiledStyle>,
    out: &mut HashMap<String, u16>,
) {
    let z_index = styles.get(node.id.as_str()).and_then(|style| style.z_index);
    let z = crate::overlay::effective_z_with_style(node, ancestor_overlay_z, z_index);
    out.insert(node.id.clone(), z);
    let next = if crate::overlay::is_overlay_role(node.role) {
        Some(z)
    } else {
        ancestor_overlay_z
    };
    for child in &node.children {
        collect_scene_z(child, next, styles, out);
    }
}

fn collect_subtree_ids(node: &Node, out: &mut std::collections::HashSet<String>) {
    out.insert(node.id.clone());
    for child in &node.children {
        collect_subtree_ids(child, out);
    }
}

fn carousel_active_index(node: &Node, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let raw = node.value.as_deref().unwrap_or("").trim();
    let parsed = raw.parse::<i32>().unwrap_or(0);
    parsed.clamp(0, count as i32 - 1) as usize
}

fn carousel_suppressed_ids(tree: &SemanticTree) -> std::collections::HashSet<String> {
    fn walk(node: &Node, out: &mut std::collections::HashSet<String>) {
        if node.role == Role::Carousel && node.children.len() > 1 {
            let active = carousel_active_index(node, node.children.len());
            for (index, child) in node.children.iter().enumerate() {
                if index != active {
                    collect_subtree_ids(child, out);
                }
            }
        }
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut out = std::collections::HashSet::new();
    walk(&tree.root, &mut out);
    out
}

fn resolved_px(dimension: Option<ResolvedDimension>) -> Option<f32> {
    match dimension {
        Some(ResolvedDimension::Px(value)) if value.is_finite() => Some(value.max(0.0)),
        _ => None,
    }
}

fn expansion_header_rect(rect: Rect, style: &CompiledStyle) -> Option<Rect> {
    let top = style
        .padding
        .as_ref()
        .and_then(|padding| resolved_px(padding.top))
        .unwrap_or(8.0);
    let left = style
        .padding
        .as_ref()
        .and_then(|padding| resolved_px(padding.left))
        .unwrap_or(8.0);
    let right = style
        .padding
        .as_ref()
        .and_then(|padding| resolved_px(padding.right))
        .unwrap_or(8.0);
    let header = Rect::new(
        rect.x + left,
        rect.y + top,
        (rect.width - left - right).max(0.0),
        22.0,
    );
    header.intersect(rect)
}

fn list_item_header_rect(rect: Rect, style: &CompiledStyle) -> Option<Rect> {
    let top = style
        .padding
        .as_ref()
        .and_then(|padding| resolved_px(padding.top))
        .unwrap_or(8.0);
    let left = style
        .padding
        .as_ref()
        .and_then(|padding| resolved_px(padding.left))
        .unwrap_or(12.0);
    let right = style
        .padding
        .as_ref()
        .and_then(|padding| resolved_px(padding.right))
        .unwrap_or(12.0);
    let header = Rect::new(
        rect.x + left,
        rect.y + top,
        (rect.width - left - right).max(0.0),
        22.0,
    );
    header.intersect(rect)
}

fn compiled_color(color: Color) -> ResolvedColor {
    let [r, g, b, a] = color.to_rgba8();
    ResolvedColor::new(r, g, b, f32::from(a) / 255.0)
}

fn set_style_text(
    style: &mut CompiledStyle,
    family: Option<&str>,
    size: f32,
    weight: u16,
    line_height: f32,
    color: Color,
    underline: bool,
) {
    let text = style.text.get_or_insert(trel_theme::CompiledTextStyle {
        font_family: None,
        font_size: None,
        font_weight: None,
        line_height: None,
        letter_spacing: None,
        italic: None,
        text_transform: None,
        text_align: None,
        truncate: None,
        underline: None,
        color: None,
    });
    text.font_family = family.map(str::to_string);
    text.font_size = Some(CompiledFontSize::Px(size));
    text.font_weight = Some(weight);
    text.line_height = Some(trel_core::LineHeight::Multiple(line_height));
    text.letter_spacing = Some(0.0);
    text.color = Some(compiled_color(color));
    text.underline = Some(underline);
}

fn looks_like_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn cell_is_mono(node: &Node) -> bool {
    if node.role != Role::Cell {
        return false;
    }
    let label = node.label.to_ascii_lowercase();
    let value = node.value.as_deref().unwrap_or("").trim();
    label.contains("due") || label.contains("date") || looks_like_iso_date(value)
}

fn self_muted(theme: &WgpuTheme) -> Color {
    theme.muted_foreground()
}

fn resolve_style_for(
    id: &str,
    node: &Node,
    theme: &WgpuTheme,
    style_overrides: Option<&HashMap<String, CompiledStyle>>,
) -> CompiledStyle {
    style_overrides
        .and_then(|overrides| overrides.get(id).cloned())
        .unwrap_or_else(|| theme.resolve_style(node))
}

fn resolve_foreground(style: &CompiledStyle, theme: &WgpuTheme) -> Color {
    style
        .foreground
        .map(Color::from_resolved)
        .unwrap_or_else(|| theme.foreground())
}

fn icon_name_for(node: &Node) -> Option<&str> {
    let value = node
        .value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    value.or_else(|| {
        let label = node.label.trim();
        (!label.is_empty()).then_some(label)
    })
}

fn parse_percent(value: Option<&str>) -> Option<f32> {
    let raw = value?.trim();
    let raw = raw.strip_suffix('%').unwrap_or(raw).trim();
    let parsed = raw.parse::<f32>().ok()?;
    if !parsed.is_finite() {
        return None;
    }
    Some(parsed.clamp(0.0, 100.0))
}

#[allow(clippy::too_many_arguments)]
fn emit_icon_centered(
    commands: &mut Vec<SceneCommand>,
    name: &str,
    center_rect: Rect,
    logical_size: f32,
    color: Color,
    scale: f32,
    clip: Option<Rect>,
    z_index: i32,
    opacity: f32,
) -> bool {
    if !logical_size.is_finite() || logical_size <= 0.0 {
        return false;
    }
    let Some(image) = crate::icons::render_icon(name, logical_size, color, scale) else {
        return false;
    };
    let center = center_rect.center();
    commands.push(SceneCommand::Image(ImageCommand {
        rect: Rect::new(
            center.x - logical_size / 2.0,
            center.y - logical_size / 2.0,
            logical_size,
            logical_size,
        ),
        image,
        clip,
        z_index,
        opacity,
    }));
    true
}

fn apply_role_text_alignment(node: &Node, style: &CompiledStyle, text_style: &mut TextStyleSpec) {
    use Role::*;
    let explicit_align = style.text.as_ref().and_then(|text| text.text_align);
    match node.role {
        Button | IconButton | Tab | Badge | Tag | Chip | SegmentedButton | Icon => {
            if explicit_align.is_none() {
                text_style.text_align = TextAlign::Center;
            }
        }
        Avatar => {
            text_style.text_align = TextAlign::Center;
        }
        Cell | ColumnHeader if explicit_align.is_none() => {
            let description = node
                .description
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase();
            let align = description.split_whitespace().find_map(|token| {
                let token = token
                    .strip_prefix("align=")
                    .or_else(|| token.strip_prefix("text-align="))
                    .or_else(|| token.strip_prefix("text="))
                    .unwrap_or(token)
                    .trim_matches('"')
                    .trim_matches('\'');
                match token {
                    "end" | "right" => Some(TextAlign::End),
                    "center" | "middle" => Some(TextAlign::Center),
                    "start" | "left" => Some(TextAlign::Start),
                    _ => None,
                }
            });
            if let Some(align) = align {
                text_style.text_align = align;
            }
        }
        _ => {}
    }
}

fn vertically_centered_text_role(role: Role) -> bool {
    use Role::*;
    matches!(
        role,
        Button
            | IconButton
            | Icon
            | Tab
            | Badge
            | Tag
            | Chip
            | TextInput
            | Search
            | NumberInput
            | MaskedInput
            | TagInput
            | OtpInput
            | Combobox
            | MultiSelect
            | DatePicker
            | TimePicker
            | ColorPicker
            | Avatar
            | SegmentedButton
            | Breadcrumb
            | Pagination
            | Cell
            | ColumnHeader
    )
}

fn center_text_rect(
    text: &mut TextEngine,
    content: &str,
    style: &TextStyleSpec,
    rect: Rect,
) -> Rect {
    if rect.is_empty() {
        return rect;
    }
    // Single-line labels are boxed to exactly their measured width; avoid
    // sub-pixel rounding wrapping them onto a second line (which would clamp
    // the height and shift their baseline).
    let natural = text.measure(content, style, None);
    let metrics = if natural.width <= rect.width + 0.6 {
        natural
    } else {
        text.measure(content, style, Some(rect.width.max(1.0)))
    };
    let height = if metrics.height.is_finite() && metrics.height > 0.0 {
        metrics.height.min(rect.height)
    } else {
        rect.height
    };
    let y = rect.y + (rect.height - height) / 2.0;
    Rect::new(rect.x, y, rect.width, height)
}

#[allow(clippy::too_many_arguments)]
fn emit_background(
    commands: &mut Vec<SceneCommand>,
    rect: Rect,
    radii: Radii,
    style: &CompiledStyle,
    border: Option<BorderSpec>,
    opacity: f32,
    clip: Option<Rect>,
    z_index: i32,
) {
    match style.background.as_ref() {
        Some(CompiledBackground::Color(color)) => {
            let fill = Color::from_resolved(*color);
            let fill = (fill.a > 0.0).then_some(fill);
            if fill.is_some() || border.is_some() {
                commands.push(SceneCommand::Rect(RectCommand {
                    rect,
                    radii,
                    fill,
                    border,
                    shadow: None,
                    opacity,
                    clip,
                    z_index,
                }));
            }
        }
        Some(CompiledBackground::LinearGradient { angle, stops }) => {
            let mut specs: Vec<GradientStopSpec> = stops
                .iter()
                .map(|stop| {
                    let position = if stop.position.is_finite() {
                        (stop.position / 100.0).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    GradientStopSpec {
                        color: Color::from_resolved(stop.color),
                        position,
                    }
                })
                .collect();
            specs.sort_by(|a, b| {
                a.position
                    .partial_cmp(&b.position)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            if specs.is_empty() {
                if let Some(border) = border {
                    commands.push(SceneCommand::Rect(RectCommand {
                        rect,
                        radii,
                        fill: None,
                        border: Some(border),
                        shadow: None,
                        opacity,
                        clip,
                        z_index,
                    }));
                }
            } else if specs.len() == 1 {
                let fill = specs[0].color;
                let fill = (fill.a > 0.0).then_some(fill);
                if fill.is_some() || border.is_some() {
                    commands.push(SceneCommand::Rect(RectCommand {
                        rect,
                        radii,
                        fill,
                        border,
                        shadow: None,
                        opacity,
                        clip,
                        z_index,
                    }));
                }
            } else {
                commands.push(SceneCommand::Gradient(GradientCommand {
                    rect,
                    radii,
                    stops: specs,
                    angle_deg: *angle,
                    opacity,
                    clip,
                    z_index,
                }));
                if let Some(border) = border {
                    commands.push(SceneCommand::Rect(RectCommand {
                        rect,
                        radii,
                        fill: None,
                        border: Some(border),
                        shadow: None,
                        opacity,
                        clip,
                        z_index,
                    }));
                }
            }
        }
        None => {
            if let Some(border) = border {
                commands.push(SceneCommand::Rect(RectCommand {
                    rect,
                    radii,
                    fill: None,
                    border: Some(border),
                    shadow: None,
                    opacity,
                    clip,
                    z_index,
                }));
            }
        }
    }
}

/// Multiplies a node's opacity by all ancestor opacities (group opacity).
fn effective_opacity(
    id: &str,
    parents: &HashMap<&str, &str>,
    styles: &HashMap<&str, CompiledStyle>,
    own: Option<f32>,
) -> f32 {
    let mut opacity = own.unwrap_or(1.0).clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return 0.0;
    }
    let mut current = parents.get(id).copied();
    let mut guard = 0;
    while let Some(parent_id) = current {
        if let Some(parent_style) = styles.get(parent_id) {
            let parent_opacity = parent_style.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
            opacity *= parent_opacity;
            if opacity <= 0.0 {
                return 0.0;
            }
        }
        current = parents.get(parent_id).copied();
        guard += 1;
        if guard > 256 {
            break;
        }
    }
    opacity
}

/// Sums scroll offsets of all ancestors (content moves opposite to scroll
/// offset) so children inside a scrolled viewport paint at their translated
/// position while the viewport clip stays fixed.
fn ancestor_scroll_translation(
    id: &str,
    role: Role,
    nodes: &HashMap<&str, &Node>,
    parents: &HashMap<&str, &str>,
    layout: &LayoutResult,
) -> (f32, f32) {
    if crate::overlay::is_overlay_role(role) {
        return (0.0, 0.0);
    }
    let mut dx = 0.0;
    let mut dy = 0.0;
    let mut current = parents.get(id).copied();
    let mut guard = 0;
    while let Some(parent_id) = current {
        if let Some(parent_node) = nodes.get(parent_id) {
            if crate::overlay::is_overlay_role(parent_node.role) {
                break;
            }
        }
        if let Some(parent_box) = layout.boxes.get(parent_id) {
            dx -= parent_box.scroll_offset.x;
            dy -= parent_box.scroll_offset.y;
        }
        current = parents.get(parent_id).copied();
        guard += 1;
        if guard > 256 {
            break;
        }
    }
    (dx, dy)
}

fn effective_clip(
    layout_box: &crate::layout::LayoutBox,
    style: &CompiledStyle,
    painted_rect: Rect,
) -> Option<Rect> {
    let own_clip = match style.overflow {
        Some(Overflow::Hidden | Overflow::Clip | Overflow::Scroll | Overflow::Auto) => {
            Some(painted_rect)
        }
        _ => None,
    };
    match (layout_box.clip, own_clip) {
        (Some(a), Some(b)) => Some(a.intersect(b).unwrap_or(Rect::ZERO)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

/// Pushes the Trel Zinc two-layer focus ring (`0 0 0 2px canvas,
/// 0 0 0 4px border-focus`) as two border-only rounded rectangles.
fn push_two_layer_focus_ring(
    commands: &mut Vec<SceneCommand>,
    rect: Rect,
    radii: Radii,
    theme: &WgpuTheme,
    opacity: f32,
    clip: Option<Rect>,
    z_index: i32,
) {
    let canvas = theme.token_color_or("--bg-canvas", Color::WHITE);
    let focus = theme.token_color_or(
        "--border-focus",
        theme.token_color_or("--border-strong", theme.focus_ring()),
    );
    for (expand, color) in [(4.0_f32, focus), (2.0_f32, canvas)] {
        let ring = rect.inset(-expand);
        let ring_radii = Radii {
            top_left: radii.top_left + expand,
            top_right: radii.top_right + expand,
            bottom_right: radii.bottom_right + expand,
            bottom_left: radii.bottom_left + expand,
        };
        commands.push(SceneCommand::Rect(RectCommand {
            rect: ring,
            radii: ring_radii,
            fill: None,
            border: Some(BorderSpec {
                width: 2.0,
                colors: [color; 4],
            }),
            shadow: None,
            opacity,
            clip,
            z_index,
        }));
    }
}

/// Converts compiled per-corner radii into explicit [`Radii`].
///
/// Missing or invalid corners fall back to `0`; all-missing yields zero radii.
fn resolve_radii(style: &CompiledStyle) -> Radii {
    let Some(radius) = style.radius else {
        return Radii::ZERO;
    };
    let corner = |value: Option<f32>| -> f32 {
        match value {
            Some(value) if value.is_finite() && value >= 0.0 => value,
            _ => 0.0,
        }
    };
    Radii {
        top_left: corner(radius.top_left),
        top_right: corner(radius.top_right),
        bottom_right: corner(radius.bottom_right),
        bottom_left: corner(radius.bottom_left),
    }
}

fn resolve_border(style: &CompiledStyle) -> Option<BorderSpec> {
    let border: &CompiledBorder = style.border.as_ref()?;
    let width = border.width?;
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let base = border.color.map(Color::from_resolved)?;
    if base.a <= 0.0 {
        return None;
    }
    let sides = border.sides.unwrap_or_default();
    if !(sides.top || sides.right || sides.bottom || sides.left) {
        return None;
    }
    let none = Color::TRANSPARENT;
    let colors = [
        if sides.top { base } else { none },
        if sides.right { base } else { none },
        if sides.bottom { base } else { none },
        if sides.left { base } else { none },
    ];
    Some(BorderSpec { width, colors })
}

/// Parses one CSS box-shadow layer. Returns `None` for `inset`, malformed or
/// unsupported layers.
fn parse_shadow_layer(layer: &str) -> Option<ShadowSpec> {
    let layer = layer.trim();
    if layer.is_empty() {
        return None;
    }
    let mut inset = false;
    let mut lengths: Vec<f32> = Vec::new();
    let mut color: Option<Color> = None;

    for token in split_whitespace_top_level(layer) {
        let lower = token.to_ascii_lowercase();
        if lower == "inset" {
            inset = true;
            continue;
        }
        if let Some(parsed) = ResolvedColor::parse(token) {
            color = Some(Color::from_resolved(parsed));
            continue;
        }
        if let Some(value) = parse_px_token(token) {
            lengths.push(value);
            continue;
        }
        // Unknown token: reject the layer rather than guessing offsets.
        return None;
    }

    if inset || lengths.len() < 2 {
        return None;
    }
    let color = color?;
    Some(ShadowSpec {
        offset_x: lengths[0],
        offset_y: lengths[1],
        blur: lengths.get(2).copied().unwrap_or(0.0).max(0.0),
        spread: lengths.get(3).copied().unwrap_or(0.0),
        color,
    })
}

/// Parses all comma-separated `box-shadow` layers.
///
/// `none` and empty inputs return an empty vector; `inset` or malformed layers
/// are skipped individually so one unsupported layer does not hide the others.
pub fn parse_shadows(css: &str) -> Vec<ShadowSpec> {
    let trimmed = css.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    split_top_level(trimmed, ',')
        .into_iter()
        .filter_map(parse_shadow_layer)
        .collect()
}

/// Parses the first layer of a CSS `box-shadow` value.
///
/// Supports `none`, lengths in px or bare numbers (offset-x, offset-y, blur,
/// spread) and RGB/RGBA/hex colors. Other syntax (`inset`, modern color
/// functions) returns `None` and is skipped.
pub fn parse_shadow(css: &str) -> Option<ShadowSpec> {
    let trimmed = css.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let first_layer = split_top_level(trimmed, ',').into_iter().next()?.trim();
    parse_shadow_layer(first_layer)
}

fn parse_px_token(token: &str) -> Option<f32> {
    let trimmed = token.trim();
    let number = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("PX"))
        .unwrap_or(trimmed)
        .trim();
    number.parse::<f32>().ok().filter(|value| value.is_finite())
}

fn split_top_level(input: &str, separator: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (index, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if ch == separator && depth <= 0 {
            parts.push(&input[start..index]);
            start = index + ch.len_utf8();
        }
    }
    parts.push(&input[start..]);
    parts
}

fn split_whitespace_top_level(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start: Option<usize> = None;
    for (index, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if ch.is_whitespace() && depth <= 0 {
            if let Some(begin) = start.take() {
                parts.push(&input[begin..index]);
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(begin) = start {
        parts.push(&input[begin..]);
    }
    parts
}

fn join_label_value(node: &Node) -> String {
    match node.value.as_deref().filter(|value| !value.is_empty()) {
        Some(value) if !node.label.is_empty() => format!("{} {}", node.label, value),
        Some(value) => value.to_string(),
        None => node.label.clone(),
    }
}

fn initials(label: &str) -> String {
    let mut letters = Vec::new();
    for word in label.split_whitespace() {
        if let Some(ch) = word.chars().next() {
            letters.extend(ch.to_uppercase());
            if letters.len() >= 2 {
                break;
            }
        }
    }
    if letters.is_empty() {
        "?".to_string()
    } else {
        letters.into_iter().take(2).collect()
    }
}

/// Picks the string a node contributes to the scene.
///
/// This mirrors `layout::display_text` so the string measured by layout and
/// the string rasterized by the painter are always identical. Editable roles
/// prefer their live `value`, badges prefer `value` over `label`, selection
/// controls suppress inline labels (drawn as icons instead), and layout
/// containers never draw their accessible label as inline content.
fn display_text(node: &Node) -> Option<String> {
    use Role::*;
    let label = node.label.trim();
    let value = node.value.as_deref().unwrap_or("").trim();
    let props = node.compile_props();
    let free_text = props.free_text().trim();
    let text = match node.role {
        Window | Screen | Scaffold | Toolbar | AppBar | NavigationBar | NavigationDrawer
        | NavigationRail | Stack | Row | Padding | Grid | Wrap | Scroll | List | TabList
        | TabPanel | Table | Spacer | Separator | Icon | Image | Skeleton | Spinner | Scrollbar
        | Map | WebView | Video | Canvas | Slider | Checkbox | Radio | Switch | Progress
        | Calendar | DatePicker | Rating | TagInput | MaskedInput | SegmentedButton | Heatmap
        | Chart | CodeViewer | RichText | Form | FormField | Tooltip | Breadcrumb | Pagination
        | Stepper | TreeView | Timeline | Carousel | Statistic | LoadingOverlay | Upload
        | CommandPalette | MultiSelect | Dialog | Drawer | BottomSheet | ConfirmDialog
        | Popover | HoverCard | PopupMenu | ContextMenu | Toast | Card => return None,
        RefreshIndicator => {
            if !label.is_empty() {
                label.to_string()
            } else {
                free_text.to_string()
            }
        }
        IconButton => icon_glyph(value).map(str::to_string).unwrap_or_else(|| {
            if !value.is_empty() {
                value.to_string()
            } else {
                label.to_string()
            }
        }),
        Button | Tab => {
            if !label.is_empty() {
                label.to_string()
            } else {
                value.to_string()
            }
        }
        ColumnHeader => label.to_string(),
        Cell => {
            if !value.is_empty() {
                value.to_string()
            } else {
                label.to_string()
            }
        }
        Badge | Tag | Chip => {
            if !value.is_empty() {
                value.to_string()
            } else {
                label.to_string()
            }
        }
        OtpInput => {
            if !value.is_empty() {
                value.to_string()
            } else {
                free_text.to_string()
            }
        }
        Combobox => {
            if !value.is_empty() {
                value.to_string()
            } else {
                String::new()
            }
        }
        TextInput | Search | NumberInput | Textarea | TimePicker | ColorPicker => {
            if !value.is_empty() {
                value.to_string()
            } else if crate::layout::field_wrapper_role(node.role) {
                free_text.to_string()
            } else if !label.is_empty() {
                label.to_string()
            } else {
                free_text.to_string()
            }
        }
        Avatar => {
            if !label.is_empty() {
                initials(label)
            } else {
                initials(value)
            }
        }
        ListItem => {
            let joined = join_label_value(node);
            if !joined.trim().is_empty() {
                joined
            } else {
                free_text.to_string()
            }
        }
        Banner | Empty | ExpansionTile | Status | Text | Heading => {
            let joined = join_label_value(node);
            if !joined.trim().is_empty() {
                joined
            } else {
                free_text.to_string()
            }
        }
        _ => {
            if !value.is_empty() || !label.is_empty() {
                join_label_value(node)
            } else {
                free_text.to_string()
            }
        }
    };
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[derive(Default)]
struct RoleVisual {
    rendered_icon: bool,
    icon_fallback_text: Option<String>,
}

struct RoleDraw<'a> {
    commands: &'a mut Vec<SceneCommand>,
    theme: &'a WgpuTheme,
    text: &'a mut TextEngine,
    layout: &'a LayoutResult,
    options: &'a SceneOptions,
    scale: f32,
    node: &'a Node,
    rect: Rect,
    content_rect: Rect,
    style: &'a CompiledStyle,
    foreground: Color,
    radii: Radii,
    z_index: i32,
    opacity: f32,
    clip: Option<Rect>,
    tab_line_parent: bool,
    nav_child: bool,
    menu_item: bool,
    parent_role: Option<Role>,
    table_last_row: bool,
    focus_visible: bool,
}

impl<'a> RoleDraw<'a> {
    fn push_rect_z(
        &mut self,
        rect: Rect,
        radii: Radii,
        fill: Option<Color>,
        border: Option<BorderSpec>,
        shadow: Option<ShadowSpec>,
        z_offset: i32,
    ) {
        if rect.is_empty() {
            return;
        }
        self.commands.push(SceneCommand::Rect(RectCommand {
            rect,
            radii,
            fill,
            border,
            shadow,
            opacity: self.opacity,
            clip: self.clip,
            z_index: self.z_index + z_offset,
        }));
    }

    fn push_rect(
        &mut self,
        rect: Rect,
        radii: Radii,
        fill: Option<Color>,
        border: Option<BorderSpec>,
        shadow: Option<ShadowSpec>,
    ) {
        self.push_rect_z(rect, radii, fill, border, shadow, 0);
    }

    fn fill(&mut self, rect: Rect, radii: Radii, color: Color) {
        if color.a > 0.0 {
            self.push_rect(rect, radii, Some(color), None, None);
        }
    }

    fn push_text_clipped(
        &mut self,
        rect: Rect,
        content: &str,
        style: TextStyleSpec,
        clip: Option<Rect>,
        z_offset: i32,
    ) {
        if content.is_empty() || rect.is_empty() {
            return;
        }
        self.commands.push(SceneCommand::Text(TextCommand {
            rect,
            text: content.to_string(),
            style,
            clip,
            z_index: self.z_index + z_offset,
            opacity: self.opacity,
        }));
    }

    fn push_text(&mut self, rect: Rect, content: &str, style: TextStyleSpec, z_offset: i32) {
        let clip = self.clip;
        self.push_text_clipped(rect, content, style, clip, z_offset);
    }

    fn text_centered(
        &mut self,
        area: Rect,
        content: &str,
        mut style: TextStyleSpec,
        z_offset: i32,
    ) {
        if content.is_empty() || area.is_empty() {
            return;
        }
        style.text_align = TextAlign::Center;
        let rect = center_text_rect(self.text, content, &style, area);
        self.push_text(rect, content, style, z_offset);
    }

    fn base_style(&self) -> TextStyleSpec {
        TextStyleSpec::from_compiled(self.style, self.theme)
    }

    fn styled(&self, size: f32, weight: u16, color: Color) -> TextStyleSpec {
        let mut style = self.base_style();
        style.size = size;
        style.weight = weight;
        style.color = color;
        style
    }

    fn mono_style(&self, size: f32, color: Color) -> TextStyleSpec {
        let mut style = self.styled(size, 400, color);
        style.families = self.theme.font_families(crate::theme::FontRole::Mono);
        style.letter_spacing = 0.0;
        style
    }

    fn accent(&self) -> Color {
        self.theme
            .token_color_or("--accent-default", self.foreground)
    }

    fn muted(&self) -> Color {
        self.theme.muted_foreground()
    }

    fn border_color(&self) -> Color {
        self.theme.border()
    }

    fn success(&self) -> Color {
        self.theme
            .token_color_or("--status-success-solid", Color::new(0.13, 0.64, 0.30, 1.0))
    }

    fn danger(&self) -> Color {
        self.theme
            .token_color_or("--status-danger-solid", Color::new(0.86, 0.15, 0.15, 1.0))
    }

    fn warning(&self) -> Color {
        self.theme
            .token_color_or("--status-warning-solid", Color::new(0.85, 0.55, 0.10, 1.0))
    }

    fn surface_subtle(&self) -> Color {
        let fallback = self.theme.background().lerp(self.theme.foreground(), 0.05);
        self.theme.token_color_or("--surface-subtle", fallback)
    }

    fn surface_raised(&self) -> Color {
        self.theme
            .token_color_or("--surface-raised", self.theme.background())
    }

    fn description_lower(&self) -> String {
        self.node
            .description
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
    }

    fn description_has_word(&self, word: &str) -> bool {
        let lower = self.description_lower();
        lower.split_whitespace().any(|token| {
            token == word
                || token.starts_with(&format!("{word}="))
                || token.starts_with(&format!("{word}:"))
        })
    }

    fn desc_value(&self, key: &str) -> Option<String> {
        let description = self.node.description.as_deref().unwrap_or("");
        for token in description.split_whitespace() {
            if let Some(rest) = token
                .strip_prefix(&format!("{key}="))
                .or_else(|| token.strip_prefix(&format!("{key}:")))
            {
                let trimmed = rest.trim_matches('"').trim_matches('\'').trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        None
    }

    fn placement_side(&self, default: &'static str) -> &'static str {
        let description = self.node.description.as_deref().unwrap_or("");
        for token in description.split_whitespace() {
            let lower = token.to_ascii_lowercase();
            let value = lower
                .strip_prefix("side=")
                .or_else(|| lower.strip_prefix("placement="))
                .or_else(|| lower.strip_prefix("tooltip_side="))
                .unwrap_or(lower.as_str());
            match value {
                "top" => return "top",
                "bottom" => return "bottom",
                "left" => return "left",
                "right" => return "right",
                _ => {}
            }
        }
        default
    }

    fn icon(&mut self, name: &str, center_rect: Rect, size: f32, color: Color) -> bool {
        emit_icon_centered(
            &mut *self.commands,
            name,
            center_rect,
            size,
            color,
            self.scale,
            self.clip,
            self.z_index,
            self.opacity,
        )
    }

    fn direct_children(&self) -> Vec<(&'a Node, Rect)> {
        self.node
            .children
            .iter()
            .filter_map(|child| {
                self.layout
                    .boxes
                    .get(&child.id)
                    .map(|layout_box| (child, layout_box.rect))
            })
            .collect()
    }

    fn draw(&mut self) -> RoleVisual {
        use Role::*;
        let mut visual = RoleVisual::default();
        let rect = self.rect;
        match self.node.role {
            ColumnHeader => self.draw_column_header(),
            Row if self.parent_role == Some(Role::Table) => self.draw_table_row(),
            Checkbox | Radio | Switch => self.draw_choice(),
            Progress => self.draw_progress(),
            Spinner => {
                let size = rect.width.min(rect.height).max(1.0);
                self.draw_spinner_ring(rect, size, self.foreground);
            }
            RefreshIndicator => {
                let size = rect.height.clamp(1.0, 14.0);
                let ring_rect = Rect::new(
                    rect.x,
                    rect.y + (rect.height - size).max(0.0) / 2.0,
                    size,
                    size,
                );
                self.draw_spinner_ring(ring_rect, size, self.foreground);
            }
            Slider => self.draw_slider(),
            Avatar => {
                if let Some(description) = self.node.description.as_deref() {
                    let lower = description.to_ascii_lowercase();
                    let dot_color = if lower.contains("online") {
                        self.theme.token_color_or(
                            "--status-success-solid",
                            Color::new(0.13, 0.64, 0.30, 1.0),
                        )
                    } else if lower.contains("away") {
                        self.theme.token_color_or(
                            "--status-warning-solid",
                            Color::new(0.85, 0.55, 0.10, 1.0),
                        )
                    } else if lower.contains("offline") {
                        self.theme
                            .token_color_or("--status-muted-solid", self.muted())
                    } else {
                        Color::TRANSPARENT
                    };
                    if dot_color.a > 0.0 {
                        let diameter = 8.0f32.min(rect.width * 0.3).min(rect.height * 0.3).max(3.0);
                        let bg = self.theme.background();
                        self.push_rect(
                            Rect::new(
                                rect.right() - diameter - 1.0,
                                rect.bottom() - diameter - 1.0,
                                diameter,
                                diameter,
                            ),
                            Radii::uniform(diameter / 2.0),
                            Some(dot_color),
                            Some(BorderSpec {
                                width: 1.0,
                                colors: [bg; 4],
                            }),
                            None,
                        );
                    }
                }
            }
            Search => {
                let isz = 16.0_f32.min(rect.height.max(1.0));
                let ix = rect.x + 12.0;
                let iy = rect.y + (rect.height - isz) / 2.0;
                let muted = self.theme.token_color_or("--text-tertiary", self.muted());
                self.icon("search", Rect::new(ix, iy, isz, isz), isz, muted);
            }
            Combobox | TimePicker => {
                let (size, color) = if self.node.role == Combobox {
                    (20.0_f32, self.ink_muted())
                } else {
                    (16.0_f32, self.foreground)
                };
                let size = size.min(rect.height.max(1.0)).min(rect.width.max(1.0));
                let inset = if self.node.role == Combobox {
                    12.0
                } else {
                    10.0
                };
                let x = rect.right() - inset - size;
                let y = rect.y + (rect.height - size) / 2.0;
                if x >= rect.x {
                    self.icon("chevron-down", Rect::new(x, y, size, size), size, color);
                }
                if self.node.role == TimePicker {
                    let icon_name = "clock";
                    let isz = 16.0f32.min(rect.height.max(1.0)).min(rect.width.max(1.0));
                    let ix = rect.x + 10.0;
                    let iy = rect.y + (rect.height - isz) / 2.0;
                    if ix + isz <= rect.right() {
                        let muted = self.muted();
                        self.icon(icon_name, Rect::new(ix, iy, isz, isz), isz, muted);
                    }
                }
            }
            MultiSelect => self.draw_multi_select(),
            ColorPicker => {
                self.draw_color_picker();
            }
            IconButton if self.node.state.busy => {
                let spinner = 14.0_f32.min(rect.width).min(rect.height).max(1.0);
                let spinner_rect = Rect::new(
                    rect.center().x - spinner / 2.0,
                    rect.center().y - spinner / 2.0,
                    spinner,
                    spinner,
                );
                self.draw_spinner_ring(spinner_rect, spinner, self.foreground);
                visual.rendered_icon = true;
            }
            Button if self.node.state.busy => {
                let label = {
                    let label = self.node.label.trim();
                    if !label.is_empty() {
                        label
                    } else {
                        self.node.value.as_deref().unwrap_or("").trim()
                    }
                };
                let spinner = 13.0_f32;
                let gap = 8.0_f32;
                let mut style = TextStyleSpec::from_compiled(self.style, self.theme);
                let label_width = if label.is_empty() {
                    0.0
                } else {
                    self.text
                        .measure(label, &style, Some(self.content_rect.width.max(1.0)))
                        .width
                        .min(self.content_rect.width)
                };
                style.color = self.foreground;
                let total = spinner
                    + if label.is_empty() {
                        0.0
                    } else {
                        gap + label_width
                    };
                let x = self.content_rect.center().x - total / 2.0;
                if self.content_rect.width >= total {
                    let spinner_rect = Rect::new(
                        x,
                        self.content_rect.center().y - spinner / 2.0,
                        spinner,
                        spinner,
                    );
                    self.draw_spinner_ring(spinner_rect, spinner, self.foreground);
                }
            }
            IconButton | Icon => {
                if let Some(icon_name) = icon_name_for(self.node).map(str::to_string) {
                    if self.nav_child && self.node.role == Role::IconButton {
                        let size = 18.0_f32.min(rect.width.max(1.0)).min(18.0);
                        let icon_rect =
                            Rect::new(rect.center().x - size / 2.0, rect.y + 6.0, size, size);
                        let rendered = self.icon(&icon_name, icon_rect, size, self.foreground);
                        visual.rendered_icon = rendered;
                    } else {
                        let min_dim = rect.width.min(rect.height).max(1.0);
                        let logical_size = match self.node.role {
                            Icon => min_dim.min(32.0),
                            _ => match min_dim {
                                width if width <= 30.0 => 15.0,
                                width if width >= 40.0 => 18.0,
                                _ => 16.0,
                            },
                        }
                        .min(min_dim);
                        let rendered = self.icon(&icon_name, rect, logical_size, self.foreground);
                        visual.rendered_icon = rendered;
                        if !rendered && self.node.role == Icon {
                            visual.icon_fallback_text = icon_glyph(&icon_name).map(str::to_string);
                        }
                    }
                }
            }
            Tab => {
                let bottom_border = self
                    .style
                    .border
                    .as_ref()
                    .map(|border| {
                        border.width.unwrap_or(0.0) > 0.0
                            && border.sides.map(|sides| sides.bottom).unwrap_or(false)
                    })
                    .unwrap_or(false);
                if self.node.state.selected && (self.tab_line_parent || bottom_border) {
                    let height = 2.0f32.min(rect.height);
                    let color = self.theme.token_color_or("--ink-primary", self.foreground);
                    self.fill(
                        Rect::new(rect.x, rect.bottom() - height, rect.width, height),
                        Radii::uniform(1.0),
                        color,
                    );
                }
            }
            Tooltip => self.draw_tooltip(),
            Dialog | ConfirmDialog | Drawer | BottomSheet => {
                self.draw_overlay_chrome();
            }
            Toast => self.draw_toast(),
            Popover | HoverCard => {
                self.draw_popover_header();
            }
            PopupMenu | ContextMenu => {
                // Box/shadow come from the style; menu item backgrounds come from
                // children resolved with hover/selected/checked state overlays.
            }
            CommandPalette => self.draw_command_palette(),
            LoadingOverlay => self.draw_loading_overlay(),
            Form => {}
            MaskedInput => self.draw_masked_input(),
            TagInput => self.draw_tag_input(),
            Rating => self.draw_rating(),
            DatePicker | Calendar => self.draw_calendar(),
            Upload => self.draw_upload(),
            Statistic => self.draw_statistic(),
            Timeline => self.draw_timeline(),
            Carousel => self.draw_carousel(),
            Breadcrumb => self.draw_breadcrumb(),
            Pagination => self.draw_pagination(),
            Stepper => self.draw_stepper(),
            TreeView => self.draw_tree_view(),
            Heatmap => self.draw_heatmap(),
            Chart => self.draw_chart(),
            CodeViewer => self.draw_code_viewer(),
            RichText => self.draw_rich_text(),
            Image => self.draw_image(),
            Scrollbar => self.draw_scrollbar(),
            Map => self.draw_map(),
            WebView => self.draw_webview(),
            Video => self.draw_video(),
            Canvas => self.draw_canvas(),
            Skeleton => {
                if self.style.background.is_none() {
                    let bg = self.surface_subtle();
                    let radii = self.radii;
                    self.push_rect(rect, radii, Some(bg), None, None);
                }
                self.draw_skeleton_shimmer(rect);
            }
            Separator if self.style.background.is_none() => {
                let color = self.border_color().with_alpha(0.55);
                let line = if rect.width >= rect.height {
                    Rect::new(rect.x, rect.y + rect.height / 2.0 - 0.5, rect.width, 1.0)
                } else {
                    Rect::new(rect.x + rect.width / 2.0 - 0.5, rect.y, 1.0, rect.height)
                };
                self.fill(line, Radii::ZERO, color);
            }
            _ => {}
        }
        if self.menu_item {
            let props = self.node.compile_props();
            let meta = props.free_text().trim();
            if !meta.is_empty() && meta != self.node.label.trim() {
                let mut style = self.mono_style(10.5, self.ink_muted());
                style.weight = 400;
                style.line_height = 1.5;
                style.letter_spacing = 0.42;
                style.text_align = TextAlign::End;
                let rect = self.rect;
                let area = Rect::new(
                    rect.x + 8.0,
                    rect.y,
                    (rect.width - 16.0).max(0.0),
                    rect.height,
                );
                let meta_w = self
                    .text
                    .measure(meta, &style, Some(area.width.max(1.0)))
                    .width
                    .min(area.width);
                if meta_w > 0.0 {
                    let r = center_text_rect(
                        self.text,
                        meta,
                        &style,
                        Rect::new(area.right() - meta_w, area.y, meta_w, area.height),
                    );
                    self.push_text(r, meta, style, 0);
                }
            }
        }
        visual
    }

    fn ink_primary(&self) -> Color {
        self.theme.token_color_or(
            "--ink-primary",
            self.theme.token_color_or("--text-primary", self.foreground),
        )
    }

    fn ink_muted(&self) -> Color {
        self.theme.token_color_or(
            "--text-muted",
            self.theme.token_color_or(
                "--ink-muted",
                self.theme.token_color_or("--text-tertiary", self.muted()),
            ),
        )
    }

    fn push_focus_ring(&mut self, rect: Rect, radii: Radii) {
        let canvas = self.theme.token_color_or("--bg-canvas", Color::WHITE);
        let focus = self.theme.token_color_or(
            "--border-focus",
            self.theme
                .token_color_or("--border-strong", self.theme.focus_ring()),
        );
        for (expand, color) in [(4.0_f32, focus), (2.0_f32, canvas)] {
            self.push_rect(
                rect.inset(-expand),
                Radii {
                    top_left: radii.top_left + expand,
                    top_right: radii.top_right + expand,
                    bottom_right: radii.bottom_right + expand,
                    bottom_left: radii.bottom_left + expand,
                },
                None,
                Some(BorderSpec {
                    width: 2.0,
                    colors: [color; 4],
                }),
                None,
            );
        }
    }

    fn focus_token(&self) -> Color {
        self.theme
            .token_color_or("--focus-ring", self.theme.focus_ring())
    }

    fn ink_secondary(&self) -> Color {
        self.theme.token_color_or(
            "--text-secondary",
            self.theme
                .token_color_or("--ink-secondary", self.ink_muted()),
        )
    }

    fn draw_side_arrow(&mut self, side: &'static str, fill: Color) {
        let rect = self.rect;
        let size = 8.0f32.min(rect.width * 0.15).min(rect.height * 0.15);
        if size < 4.0 {
            return;
        }
        let (ax, ay, w, h) = match side {
            "top" => (rect.center().x - size / 2.0, rect.y, size, size / 2.0),
            "bottom" => (
                rect.center().x - size / 2.0,
                rect.bottom() - size / 2.0,
                size,
                size / 2.0,
            ),
            "left" => (rect.x, rect.center().y - size / 2.0, size / 2.0, size),
            "right" => (
                rect.right() - size / 2.0,
                rect.center().y - size / 2.0,
                size / 2.0,
                size,
            ),
            _ => (rect.center().x - size / 2.0, rect.y, size, size / 2.0),
        };
        self.push_rect(
            Rect::new(ax, ay, w, h),
            Radii::uniform(1.0),
            Some(fill),
            None,
            None,
        );
    }

    fn draw_eyebrow(&mut self, id: &str, prefix: &str, x: f32, y: f32, width: f32) {
        let mark = 6.0_f32.min(width).min(18.0);
        if mark < 2.0 {
            return;
        }
        let px = self.ink_primary();
        let mark_rect = Rect::new(x, y + (18.0 - mark) / 2.0, mark, mark);
        self.push_rect(mark_rect, Radii::uniform(1.0), Some(px), None, None);
        let raw = id
            .strip_prefix(prefix)
            .unwrap_or_else(|| prefix.trim_end_matches('.'));
        let eyebrow = raw.to_ascii_uppercase();
        let mut style = self.styled(12.0, 500, self.ink_muted());
        style.families = self.theme.font_families(crate::theme::FontRole::Body);
        style.line_height = 1.5;
        style.letter_spacing = 0.0;
        let text_x = x + mark + 8.0;
        let text_w = (x + width - text_x).max(0.0);
        if text_w > 0.0 {
            self.push_text(Rect::new(text_x, y, text_w, 18.0), &eyebrow, style, 0);
        }
    }

    fn draw_tooltip(&mut self) {
        let label = self.node.label.trim().to_string();
        let value = self.node.value.as_deref().unwrap_or("").trim().to_string();
        let side = self.placement_side("top");
        let fill = match self.style.background.as_ref() {
            Some(CompiledBackground::Color(color)) => Color::from_resolved(*color),
            _ => self
                .theme
                .token_color_or("--surface-overlay", self.surface_raised()),
        };
        self.draw_side_arrow(side, fill);
        let inner = self.content_rect.inset(0.0);
        if inner.is_empty() {
            return;
        }
        let mut y = inner.y;
        if !label.is_empty() {
            let mut style = self.styled(12.0, 500, self.foreground);
            style.line_height = 1.35;
            style.letter_spacing = -0.06;
            let h = self
                .text
                .measure(&label, &style, Some(inner.width.max(1.0)))
                .height
                .max(16.0)
                .min(inner.height);
            if h > 0.0 {
                self.push_text(Rect::new(inner.x, y, inner.width, h), &label, style, 0);
                y += h + 4.0;
            }
        }
        if !value.is_empty() && y < inner.bottom() - 2.0 {
            let mut style = self.styled(12.0, 400, self.foreground.with_alpha(0.78));
            style.line_height = 1.35;
            let h = (inner.bottom() - y).max(10.0);
            self.push_text(Rect::new(inner.x, y, inner.width, h), &value, style, 0);
        }
    }

    fn draw_popover_header(&mut self) {
        let rect = self.rect;
        let x = rect.x + 4.0;
        let width = (rect.width - 8.0).max(0.0);
        if width <= 0.0 {
            return;
        }
        let mut y = rect.y + 4.0;
        let label = self.node.label.trim();
        let mut drew = false;
        if !label.is_empty() {
            let mut style = self.styled(13.0, 600, self.ink_primary());
            style.line_height = 1.5;
            style.letter_spacing = -0.13;
            let h = 19.5_f32.min((rect.bottom() - 4.0 - y).max(0.0));
            if h > 0.0 {
                self.push_text(Rect::new(x, y, width, h), label, style, 0);
                y += 19.5;
                drew = true;
            }
        }
        if let Some(description) = self
            .node
            .description
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if drew {
                y += 8.0;
            }
            let mut style = self.styled(12.5, 400, self.ink_secondary());
            style.line_height = 1.55;
            let h = 19.375_f32.min((rect.bottom() - 4.0 - y).max(0.0));
            if h > 0.0 {
                self.push_text(Rect::new(x, y, width, h), description, style, 0);
            }
        }
    }

    fn draw_overlay_chrome(&mut self) {
        let rect = self.rect;
        match self.node.role {
            Role::Dialog => {
                let x = rect.x + 24.0;
                let width = (rect.width - 48.0).max(0.0);
                self.draw_eyebrow(&self.node.id, "dialog.", x, rect.y + 24.0, width);
                let label = self.node.label.trim();
                if !label.is_empty() {
                    let mut style = self.styled(18.0, 600, self.ink_primary());
                    style.line_height = 1.4;
                    style.letter_spacing = -0.18;
                    let y = rect.y + 24.0 + 18.0 + 8.0;
                    let h = 25.2_f32.min((rect.bottom() - y).max(0.0));
                    if h > 0.0 {
                        self.push_text(Rect::new(x, y, width, h), label, style, 0);
                    }
                }
            }
            Role::ConfirmDialog => {
                let x = rect.x + 24.0;
                let width = (rect.width - 48.0).max(0.0);
                let title = {
                    let raw = self.node.label.trim();
                    if raw.is_empty() {
                        "Confirm".to_string()
                    } else {
                        raw.to_string()
                    }
                };
                let mut title_style = self.styled(17.0, 600, self.ink_primary());
                title_style.line_height = 1.5;
                title_style.letter_spacing = -0.17;
                let title_h = 25.5_f32.min((rect.bottom() - 24.0 - rect.y).max(0.0));
                if title_h > 0.0 {
                    self.push_text(
                        Rect::new(x, rect.y + 24.0, width, title_h),
                        &title,
                        title_style,
                        0,
                    );
                }
                if let Some(description) = self
                    .node
                    .description
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    let mut style = self.styled(13.5, 400, self.ink_secondary());
                    style.line_height = 1.6;
                    let y = rect.y + 24.0 + 25.5 + 12.0;
                    let h = 21.6_f32.min((rect.bottom() - y).max(0.0));
                    if h > 0.0 {
                        self.push_text(Rect::new(x, y, width, h), description, style, 0);
                    }
                }
            }
            Role::Drawer => {
                let x = rect.x + 24.0;
                let width = (rect.width - 48.0).max(0.0);
                self.draw_eyebrow(&self.node.id, "drawer.", x, rect.y + 24.0, width);
                let label = self.node.label.trim();
                let mut content_bottom = rect.y + 24.0 + 18.0 + 12.0;
                if !label.is_empty() {
                    let mut style = self.styled(24.0, 600, self.ink_primary());
                    style.line_height = 1.12;
                    style.letter_spacing = -0.24;
                    let h = 26.88_f32.min((rect.bottom() - content_bottom - 24.0).max(0.0));
                    if h > 0.0 {
                        self.push_text(Rect::new(x, content_bottom, width, h), label, style, 0);
                    }
                    content_bottom += 26.88;
                }
                let line_y = content_bottom + 24.0;
                if line_y <= rect.bottom() {
                    let color = self.border_color();
                    self.fill(
                        Rect::new(rect.x + 1.0, line_y, (rect.width - 2.0).max(0.0), 1.0),
                        Radii::ZERO,
                        color,
                    );
                }
            }
            Role::BottomSheet => {
                let x = rect.x + 24.0;
                let width = (rect.width - 48.0).max(0.0);
                let title = {
                    let raw = self.node.label.trim();
                    if raw.is_empty() {
                        "Sheet".to_string()
                    } else {
                        raw.to_string()
                    }
                };
                let mut title_style = self.styled(19.0, 600, self.ink_primary());
                title_style.line_height = 1.5;
                title_style.letter_spacing = -0.19;
                let mut y = rect.y + 24.0;
                let title_h = 28.5_f32.min((rect.bottom() - y).max(0.0));
                if title_h > 0.0 {
                    self.push_text(Rect::new(x, y, width, title_h), &title, title_style, 0);
                    y += 28.5;
                }
                let mut subtitle_h = 0.0;
                if let Some(description) = self
                    .node
                    .description
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    y += 8.0;
                    let mut style = self.styled(13.0, 400, self.ink_secondary());
                    style.line_height = 1.5;
                    let h = 19.5_f32.min((rect.bottom() - y).max(0.0));
                    if h > 0.0 {
                        self.push_text(Rect::new(x, y, width, h), description, style, 0);
                    }
                    subtitle_h = 8.0 + 19.5;
                }
                let line_y = rect.y + 24.0 + 28.5 + subtitle_h + 16.0;
                if line_y <= rect.bottom() {
                    let color = self.border_color();
                    self.fill(
                        Rect::new(rect.x + 1.0, line_y, (rect.width - 2.0).max(0.0), 1.0),
                        Radii::ZERO,
                        color,
                    );
                }
            }
            _ => {}
        }
    }

    fn draw_toast(&mut self) {
        let rect = self.rect;
        let dot_color = self
            .theme
            .token_color_or("--accent-dot", self.ink_primary());
        let halo = self
            .theme
            .token_color_or("--accent-halo", Color::new(0.094, 0.094, 0.106, 0.12));
        let dot_y = rect.center().y;
        let halo_d = 12.0_f32.min(rect.height * 0.6).max(6.0);
        self.fill(
            Rect::new(rect.x + 16.0 - 3.0, dot_y - halo_d / 2.0, halo_d, halo_d),
            Radii::uniform(halo_d / 2.0),
            halo,
        );
        self.fill(
            Rect::new(rect.x + 16.0, dot_y - 3.0, 6.0, 6.0),
            Radii::uniform(3.0),
            dot_color,
        );
        let hint = "click to dismiss";
        let mut hint_style = self.mono_style(10.0, self.ink_muted());
        hint_style.weight = 400;
        hint_style.line_height = 1.35;
        hint_style.letter_spacing = 0.7;
        hint_style.text_transform = TextTransform::Uppercase;
        let hint_w = self.text.measure(hint, &hint_style, None).width.max(0.0);
        let hint_x = rect.right() - 16.0 - hint_w;
        let hint_h = 13.5_f32.min(rect.height);
        if hint_x > rect.x + 16.0 {
            self.push_text(
                Rect::new(hint_x, rect.center().y - hint_h / 2.0, hint_w, hint_h),
                hint,
                hint_style,
                0,
            );
            let divider_x = hint_x - 12.0 - 1.0;
            if divider_x > rect.x {
                let color = self.border_color();
                self.fill(
                    Rect::new(
                        divider_x,
                        rect.center().y - 7.0,
                        1.0,
                        14.0_f32.min(rect.height),
                    ),
                    Radii::ZERO,
                    color,
                );
            }
        }
        let label = {
            let raw = self.node.label.trim();
            if raw.is_empty() {
                self.node.value.as_deref().unwrap_or("").trim().to_string()
            } else {
                raw.to_string()
            }
        };
        if !label.is_empty() {
            let mut style = self.styled(13.0, 400, self.ink_primary());
            style.line_height = 1.5;
            let text_x = rect.x + 16.0 + 6.0 + 12.0;
            let text_right = if hint_x > rect.x + 16.0 {
                hint_x - 12.0 - 16.0
            } else {
                rect.right() - 16.0
            };
            let w = (text_right - text_x).max(0.0);
            let h = 19.5_f32.min(rect.height);
            if w > 0.0 && h > 0.0 {
                let r = center_text_rect(
                    self.text,
                    &label,
                    &style,
                    Rect::new(text_x, rect.center().y - h / 2.0, w, h),
                );
                self.push_text(r, &label, style, 0);
            }
        }
    }

    fn draw_command_palette(&mut self) {
        let rect = self.rect;
        let input = Rect::new(
            rect.x + 12.0,
            rect.y + 12.0,
            (rect.width - 24.0).max(0.0),
            36.0_f32.min((rect.height - 24.0).max(0.0)),
        );
        if input.is_empty() || input.height < 8.0 {
            return;
        }
        let canvas = self
            .theme
            .token_color_or("--surface-canvas", self.theme.background());
        let border = if self.focus_visible {
            self.theme.token_color_or(
                "--border-focus",
                self.theme
                    .token_color_or("--border-strong", self.border_color()),
            )
        } else {
            self.border_color()
        };
        let shadow = ShadowSpec {
            offset_x: 0.0,
            offset_y: 1.0,
            blur: 2.0,
            spread: 0.0,
            color: Color::new(0.0, 0.0, 0.0, 0.05),
        };
        if self.focus_visible {
            self.push_focus_ring(input, Radii::uniform(8.0));
        }
        self.push_rect(
            input,
            Radii::uniform(8.0),
            Some(canvas),
            Some(BorderSpec {
                width: 1.0,
                colors: [border; 4],
            }),
            Some(shadow),
        );
        let props = self.node.compile_props();
        let free = props.free_text().trim();
        let fallback = if free.is_empty() {
            "Type a command…"
        } else {
            free
        };
        let query = self.node.value.as_deref().unwrap_or("");
        let (text, color) = if query.is_empty() {
            (fallback.to_string(), self.ink_muted())
        } else {
            (query.to_string(), self.ink_primary())
        };
        let mut style = self.styled(14.0, 400, color);
        style.line_height = 1.5;
        style.letter_spacing = 0.0;
        let h = 21.0_f32.min(input.height);
        let text_rect = Rect::new(
            input.x + 12.0,
            input.center().y - h / 2.0,
            (input.width - 24.0).max(0.0),
            h,
        );
        if !text_rect.is_empty() {
            let r = center_text_rect(self.text, &text, &style, text_rect);
            self.push_text(r, &text, style.clone(), 0);
            if self.focus_visible && r.x <= input.right() - 12.0 {
                let width = if query.is_empty() {
                    0.0
                } else {
                    self.text
                        .measure(query, &style, None)
                        .width
                        .min((input.right() - 12.0 - r.x).max(0.0))
                };
                let caret_x = r.x + width;
                self.fill(
                    Rect::new(caret_x, r.y + 2.0, 1.2, (r.height - 4.0).max(8.0)),
                    Radii::ZERO,
                    self.ink_primary(),
                );
            }
        }
        let icon_size = 16.0_f32.min(input.height - 8.0).max(8.0);
        let icon_rect = Rect::new(
            input.x + 12.0,
            input.center().y - icon_size / 2.0,
            icon_size,
            icon_size,
        );
        self.icon("search", icon_rect, icon_size, self.ink_muted());
    }

    fn draw_loading_overlay(&mut self) {
        let rect = self.rect;
        let title = {
            let raw = self.node.label.trim();
            if raw.is_empty() {
                "Loading".to_string()
            } else {
                raw.to_string()
            }
        };
        let description = self
            .node
            .description
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let ink = self.ink_primary();
        let secondary = self.ink_secondary();
        let mut title_style = self.styled(13.5, 500, ink);
        title_style.line_height = 1.5;
        let mut desc_style = self.styled(12.5, 400, secondary);
        desc_style.line_height = 1.5;
        let max_w = (rect.width - 48.0).max(0.0);
        let title_w = self
            .text
            .measure(&title, &title_style, Some(max_w.max(1.0)))
            .width
            .min(max_w);
        let desc_w = description
            .as_deref()
            .map(|text| {
                self.text
                    .measure(text, &desc_style, Some(max_w.max(1.0)))
                    .width
                    .min(max_w)
            })
            .unwrap_or(0.0);
        let col_w = title_w.max(desc_w);
        let spinner = 18.0_f32;
        let gap = 12.0_f32;
        let total_w = spinner + gap + col_w;
        let inner = rect.inset(24.0);
        let start_x = (rect.center().x - total_w / 2.0).max(inner.x);
        let title_h = 20.25_f32;
        let desc_h = 18.75_f32;
        let col_h = title_h
            + if description.is_some() {
                2.0 + desc_h
            } else {
                0.0
            };
        let top = rect.center().y - col_h / 2.0;
        let spinner_rect = Rect::new(start_x, rect.center().y - spinner / 2.0, spinner, spinner);
        self.draw_spinner_ring(spinner_rect, spinner, ink);
        let text_x = start_x + spinner + gap;
        let w = (rect.right() - 24.0 - text_x).max(col_w.min(max_w));
        if w > 0.0 {
            self.push_text(
                Rect::new(text_x, top, w.min(col_w.max(1.0)), title_h),
                &title,
                title_style,
                0,
            );
            if let Some(description) = description.as_deref() {
                self.push_text(
                    Rect::new(text_x, top + title_h + 2.0, w.min(col_w.max(1.0)), desc_h),
                    description,
                    desc_style,
                    0,
                );
            }
        }
    }

    fn draw_multi_select(&mut self) {
        let expanded = self.node.state.expanded == Some(false);
        if !expanded {
            if self.node.children.is_empty() {
                let content = self.content_rect;
                let mut style = self.styled(12.5, 400, self.ink_muted());
                style.line_height = 1.5;
                let area = Rect::new(
                    content.x,
                    content.y,
                    content.width.max(1.0),
                    18.75_f32.min(content.height.max(0.0)),
                );
                if !area.is_empty() {
                    self.push_text(area, "No options", style, 0);
                }
            }
            return;
        }
        let selected: Vec<String> = self
            .node
            .children
            .iter()
            .filter(|child| child.state.checked == Some(true))
            .map(|child| child.label.trim().to_string())
            .filter(|label| !label.is_empty())
            .collect();
        let summary = if selected.is_empty() {
            "Select…".to_string()
        } else {
            selected.join(", ")
        };
        let content = self.content_rect;
        if content.is_empty() {
            return;
        }
        let icon_size = 16.0_f32.min(content.height.max(1.0));
        let chevron_x = content.right() - icon_size;
        self.icon(
            "chevron-down",
            Rect::new(
                chevron_x,
                content.y + (content.height - icon_size) / 2.0,
                icon_size,
                icon_size,
            ),
            icon_size,
            self.ink_primary(),
        );
        let text_x = content.x;
        let text_w = (chevron_x - 12.0 - text_x).max(0.0);
        let mut style = self.styled(14.0, 400, self.ink_primary());
        style.line_height = 1.5;
        if text_w > 0.0 {
            let r = center_text_rect(
                self.text,
                &summary,
                &style,
                Rect::new(text_x, content.y, text_w, content.height),
            );
            self.push_text(r, &summary, style, 0);
        }
    }

    fn draw_color_picker(&mut self) {
        let rect = self.rect;
        let swatch = 20.0f32
            .min((rect.height - 8.0).max(0.0))
            .min((rect.width - 32.0).max(0.0))
            .max(4.0);
        let sx = rect.x + 10.0;
        let sy = rect.y + (rect.height - swatch) / 2.0;
        let raw = self.node.value.as_deref().unwrap_or("");
        let color = content::color_or_token(self.theme, raw, self.accent());
        let border = self.border_color();
        self.push_rect(
            Rect::new(sx, sy, swatch, swatch),
            Radii::uniform(swatch / 2.0),
            Some(color),
            Some(BorderSpec {
                width: 1.0,
                colors: [border; 4],
            }),
            None,
        );
        let size = 16.0f32.min(rect.height.max(1.0)).min(rect.width.max(1.0));
        let x = rect.right() - 10.0 - size;
        let y = rect.y + (rect.height - size) / 2.0;
        if x >= rect.x {
            self.icon(
                "chevron-down",
                Rect::new(x, y, size, size),
                size,
                self.foreground,
            );
        }
    }

    fn draw_calendar(&mut self) {
        let rect = self.rect;
        let layout = crate::geometry::calendar_layout(self.node, rect);
        let ink = self.ink_primary();
        let secondary = self.ink_secondary();
        let muted = self.ink_muted();
        let title = format!("{} {}", content::month_name(layout.month), layout.year);
        let mut title_style = self.styled(13.5, 600, ink);
        title_style.line_height = 1.5;
        title_style.letter_spacing = -0.135;
        let title_rect = center_text_rect(self.text, &title, &title_style, layout.title);
        self.push_text(title_rect, &title, title_style, 0);
        self.icon("chevron-left", layout.prev, 15.0, secondary);
        self.icon("chevron-right", layout.next, 15.0, secondary);
        let weekdays = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
        for (col, name) in weekdays.iter().enumerate() {
            let mut style = self.mono_style(10.0, muted);
            style.weight = 400;
            style.line_height = 1.5;
            style.letter_spacing = 0.4;
            style.text_align = TextAlign::Center;
            let area = crate::geometry::calendar_layout(self.node, rect).weekdays[col];
            let r = center_text_rect(self.text, name, &style, area);
            self.push_text(r, name, style, 0);
        }
        let accent_bg = self.theme.token_color_or(
            "--btn-bg",
            self.theme.token_color_or("--accent-default", self.accent()),
        );
        let accent_ink = self.theme.token_color_or(
            "--btn-ink",
            self.theme.token_color_or("--accent-ink", Color::WHITE),
        );
        let focused_day = self
            .options
            .calendar_focus
            .get(&self.node.id)
            .copied()
            .filter(|(year, month, _)| *year == layout.year && *month == layout.month)
            .map(|(_, _, day)| day);
        for day in &layout.days {
            if day.selected {
                self.push_rect(day.rect, Radii::uniform(6.0), Some(accent_bg), None, None);
            }
            if self.focus_visible && focused_day == Some(day.day) {
                self.push_focus_ring(day.rect, Radii::uniform(6.0));
            }
            let mut style = self.mono_style(11.5, if day.selected { accent_ink } else { ink });
            style.weight = if day.selected { 600 } else { 400 };
            style.line_height = 1.5;
            style.letter_spacing = 0.0;
            style.text_align = TextAlign::Center;
            let text = day.day.to_string();
            let r = center_text_rect(self.text, &text, &style, day.rect);
            self.push_text(r, &text, style, 0);
        }
        if let (Some(footer), Some((year, month, day))) =
            (layout.footer, crate::geometry::calendar_selected(self.node))
        {
            let text = format!("Selected · {year:04}-{month:02}-{day:02}");
            let mut style = self.mono_style(10.5, muted);
            style.weight = 400;
            style.line_height = 1.5;
            style.letter_spacing = 0.42;
            style.text_transform = TextTransform::Uppercase;
            let r = center_text_rect(self.text, &text, &style, footer);
            self.push_text(r, &text, style, 0);
        }
    }

    fn draw_rating(&mut self) {
        let value = crate::geometry::rating_value(self.node);
        let stars = crate::geometry::rating_layout(self.node, self.rect);
        let active_color = self.ink_primary();
        let border_strong = self
            .theme
            .token_color_or("--border-strong", Color::new(0.831, 0.831, 0.847, 1.0));
        let inactive_color = if self.node.state.hovered && self.node.state.enabled {
            self.ink_secondary()
        } else {
            border_strong
        };
        let focused_star = if self.focus_visible {
            let active = (value.floor() as usize).clamp(1, stars.len());
            Some(active.saturating_sub(1))
        } else {
            None
        };
        for (index, star) in stars.into_iter().enumerate() {
            if focused_star == Some(index) {
                self.push_focus_ring(star, Radii::uniform(6.0));
            }
            if crate::geometry::rating_active(value, index + 1) {
                self.icon("star-filled", star, 18.0, active_color);
            } else {
                self.icon("star", star, 18.0, inactive_color);
            }
        }
    }

    fn draw_tag_input(&mut self) {
        let rect = self.rect;
        if rect.is_empty() {
            return;
        }
        let focused = self.focus_visible;
        let has_remove = self.node.actions.contains(&Action::SetText);
        let raw = self.node.value.as_deref().unwrap_or("");
        let layout = crate::geometry::tag_input_geometry(raw, focused, has_remove, rect);
        let chip_bg = self.theme.token_color_or(
            "--surface-subtle",
            self.theme
                .token_color_or("--bg-subtle", self.surface_subtle()),
        );
        let border = self.border_color();
        let secondary = self.ink_secondary();
        let muted = self.ink_muted();
        let mut label_style = self.styled(11.5, 400, secondary);
        label_style.line_height = 1.5;
        for chip in &layout.chips {
            self.push_rect(
                chip.rect,
                Radii::uniform(999.0),
                Some(chip_bg),
                Some(BorderSpec {
                    width: 1.0,
                    colors: [border; 4],
                }),
                None,
            );
            let label_area = Rect::new(
                chip.label.x,
                chip.label.y,
                chip.label.width.max(0.0),
                chip.label.height,
            );
            if !label_area.is_empty() {
                let r = center_text_rect(self.text, &chip.tag, &label_style, label_area);
                self.push_text(r, &chip.tag, label_style.clone(), 0);
            }
            if let Some(remove) = chip.remove {
                self.icon("x", remove, 11.0, muted);
            }
        }
        let field = layout.field;
        if field.is_empty() {
            return;
        }
        let canvas = self
            .theme
            .token_color_or("--surface-canvas", self.theme.background());
        let field_border = if focused {
            self.theme.token_color_or(
                "--border-focus",
                self.theme.token_color_or("--border-strong", border),
            )
        } else {
            border
        };
        let shadow = ShadowSpec {
            offset_x: 0.0,
            offset_y: 1.0,
            blur: 2.0,
            spread: 0.0,
            color: Color::new(0.0, 0.0, 0.0, 0.05),
        };
        if focused {
            let focus_color = self
                .theme
                .token_color_or("--border-focus", self.focus_token());
            // Two-layer Trel Zinc ring: 2px canvas + 2px border-focus.
            let white = self.theme.token_color_or("--bg-canvas", canvas);
            self.push_rect(
                field.inset(-4.0),
                Radii::uniform(12.0),
                None,
                Some(BorderSpec {
                    width: 2.0,
                    colors: [focus_color; 4],
                }),
                None,
            );
            self.push_rect(
                field.inset(-2.0),
                Radii::uniform(10.0),
                None,
                Some(BorderSpec {
                    width: 2.0,
                    colors: [white; 4],
                }),
                None,
            );
        }
        self.push_rect(
            field,
            Radii::uniform(8.0),
            Some(canvas),
            Some(BorderSpec {
                width: 1.0,
                colors: [field_border; 4],
            }),
            Some(shadow),
        );
        let text_area = Rect::new(
            field.x + 12.0,
            field.y,
            (field.width - 24.0).max(0.0),
            field.height,
        );
        if !text_area.is_empty() {
            let (text, color) = if !layout.pending.is_empty() {
                (layout.pending.clone(), self.ink_primary())
            } else {
                let placeholder = self
                    .node
                    .description
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string();
                (placeholder, muted)
            };
            if !text.is_empty() {
                let mut style = self.styled(14.0, 400, color);
                style.line_height = 1.5;
                let r = center_text_rect(self.text, &text, &style, text_area);
                self.push_text(r, &text, style, 0);
            }
            if focused {
                let mut caret_style = self.styled(14.0, 400, self.ink_primary());
                caret_style.line_height = 1.5;
                let prefix = layout.pending.as_str();
                let caret_w = if prefix.is_empty() {
                    0.0
                } else {
                    self.text
                        .measure(prefix, &caret_style, Some(text_area.width.max(1.0)))
                        .width
                        .min(text_area.width)
                };
                let caret_x = text_area.x + caret_w;
                self.fill(
                    Rect::new(
                        caret_x,
                        field.center().y - 9.0,
                        1.2,
                        18.0_f32.min(field.height),
                    ),
                    Radii::ZERO,
                    self.ink_primary(),
                );
            }
        }
    }

    fn draw_masked_input(&mut self) {
        let raw = self.node.value.as_deref().unwrap_or("").trim().to_string();
        let description = self.node.description.as_deref().unwrap_or("");
        let placeholder = raw.is_empty();
        let display = if placeholder {
            content::mask_pattern(description)
        } else {
            content::format_masked_input(&raw, description)
        };
        if display.is_empty() {
            return;
        }
        let color = if placeholder {
            self.ink_muted()
        } else {
            self.ink_primary()
        };
        let mut style = self.mono_style(13.0, color);
        style.weight = 400;
        style.line_height = 1.5;
        style.letter_spacing = 0.0;
        let content = self.content_rect;
        if content.is_empty() {
            return;
        }
        let r = center_text_rect(self.text, &display, &style, content);
        self.push_text(r, &display, style, 0);
    }

    fn draw_upload(&mut self) {
        let rect = self.rect;
        let drop_hot = self.node.state.drop_target || self.node.state.dragging;
        let dash_color = if drop_hot {
            self.theme.token_color_or(
                "--accent-dot",
                self.theme.token_color_or("--accent-default", self.accent()),
            )
        } else if self.focus_visible {
            self.ink_primary()
        } else {
            self.border_color()
        };
        emit_dashed_rect(
            &mut *self.commands,
            rect.inset(0.5),
            dash_color,
            self.z_index,
            self.opacity,
            self.clip,
        );
        let label = self.node.label.trim().to_string();
        let selected = self.node.value.as_deref().unwrap_or("").trim().to_string();
        let title = label;
        let detail = self
            .node
            .description
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let icon_size = 22.0f32;
        let x = rect.x + 24.0;
        let width = (rect.width - 48.0).max(0.0);
        if width <= 0.0 || rect.height < 24.0 + 22.0 {
            return;
        }
        let mut y = rect.y + 24.0;
        let icon_rect = Rect::new(rect.center().x - icon_size / 2.0, y, icon_size, icon_size);
        let icon_color = self.ink_secondary();
        self.icon("upload", icon_rect, icon_size, icon_color);
        y += icon_size;
        if !title.is_empty() {
            y += 8.0;
            let mut style = self.styled(13.5, 500, self.ink_primary());
            style.line_height = 1.5;
            let area = Rect::new(x, y, width, 20.25_f32.min((rect.bottom() - y).max(0.0)));
            if !area.is_empty() {
                let r = center_text_rect(self.text, &title, &style, area);
                self.push_text(r, &title, style, 0);
            }
            y += 20.25;
        }
        if let Some(detail) = detail {
            y += 8.0;
            let mut style = self.styled(12.0, 400, self.ink_secondary());
            style.line_height = 1.5;
            let area = Rect::new(x, y, width, 18.0_f32.min((rect.bottom() - y).max(0.0)));
            if !area.is_empty() {
                let r = center_text_rect(self.text, &detail, &style, area);
                self.push_text(r, &detail, style, 0);
            }
        }
        if !selected.is_empty() {
            let mut style = self.mono_style(11.0, self.ink_secondary());
            style.weight = 400;
            style.line_height = 1.5;
            let area = Rect::new(x, rect.bottom() - 24.0 - 16.5, width, 16.5);
            if !area.is_empty() {
                let r = center_text_rect(self.text, &selected, &style, area);
                self.push_text(r, &selected, style, 0);
            }
        }
    }

    fn draw_slider(&mut self) {
        let rect = self.rect;
        if rect.is_empty() {
            return;
        }
        let show_head = rect.height >= 40.0;
        let label = self.node.label.trim();
        let raw_value = self.node.value.as_deref().unwrap_or("").trim();
        let percent = parse_percent(self.node.value.as_deref()).unwrap_or(50.0);
        let description = self.node.description.as_deref().unwrap_or("");
        let suffix = description
            .split_whitespace()
            .find_map(|token| token.strip_prefix("suffix="))
            .unwrap_or("");
        let control_h = 20.0_f32.min(rect.height);
        let control_y = rect.bottom() - control_h;
        if show_head {
            let head_h = 21.0_f32.min((control_y - rect.y - 6.0).max(0.0));
            if head_h > 0.0 {
                if !label.is_empty() {
                    let mut label_style = self.styled(14.0, 500, self.foreground);
                    label_style.line_height = 1.5;
                    let label_rect = center_text_rect(
                        self.text,
                        label,
                        &label_style,
                        Rect::new(rect.x, rect.y, rect.width * 0.7, head_h),
                    );
                    self.push_text(label_rect, label, label_style, 0);
                }
                if !raw_value.is_empty() {
                    let output = if !suffix.is_empty() && !raw_value.ends_with(suffix) {
                        format!("{raw_value}{suffix}")
                    } else {
                        raw_value.to_string()
                    };
                    let mut out_style = self.mono_style(
                        11.5,
                        self.theme.token_color_or("--text-secondary", self.muted()),
                    );
                    out_style.line_height = 1.5;
                    out_style.text_align = TextAlign::End;
                    let width = self
                        .text
                        .measure(&output, &out_style, None)
                        .width
                        .min(rect.width * 0.35);
                    let out_rect = center_text_rect(
                        self.text,
                        &output,
                        &out_style,
                        Rect::new(rect.right() - width, rect.y, width, head_h),
                    );
                    self.push_text(out_rect, &output, out_style, 0);
                }
            }
        }
        let track_h = 4.0_f32.min(control_h);
        let track_y = control_y + (control_h - track_h) / 2.0;
        let thumb_d = 16.0_f32.min(control_h).min(rect.width.max(1.0));
        let inset = thumb_d / 2.0;
        let usable = (rect.width - thumb_d).max(0.0);
        let thumb_x = rect.x + inset + usable * (percent / 100.0).clamp(0.0, 1.0);
        let thumb_y = control_y + control_h / 2.0;
        let track_color = self
            .theme
            .token_color_or("--surface-active", self.border_color());
        self.push_rect(
            Rect::new(rect.x + inset, track_y, usable.max(1.0), track_h),
            Radii::uniform(track_h / 2.0),
            Some(track_color),
            None,
            None,
        );
        let filled = (thumb_x - (rect.x + inset)).max(0.0);
        if filled > 0.0 {
            self.push_rect(
                Rect::new(rect.x + inset, track_y, filled, track_h),
                Radii::uniform(track_h / 2.0),
                Some(self.theme.token_color_or("--ink-primary", self.foreground)),
                None,
                None,
            );
        }
        self.push_rect(
            Rect::new(
                thumb_x - thumb_d / 2.0,
                thumb_y - thumb_d / 2.0,
                thumb_d,
                thumb_d,
            ),
            Radii::uniform(thumb_d / 2.0),
            Some(self.theme.token_color_or("--surface-raised", Color::WHITE)),
            Some(BorderSpec {
                width: 1.0,
                colors: [self.theme.token_color_or("--ink-primary", self.foreground); 4],
            }),
            Some(ShadowSpec {
                offset_x: 0.0,
                offset_y: 1.0,
                blur: 2.0,
                spread: 0.0,
                color: Color::new(0.0, 0.0, 0.0, 0.16),
            }),
        );
    }

    fn draw_choice(&mut self) {
        use Role::*;
        let node = self.node;
        let rect = self.rect;
        if rect.is_empty() {
            return;
        }
        let style_bg = match self.style.background.as_ref() {
            Some(CompiledBackground::Color(color)) => Color::from_resolved(*color),
            _ => Color::TRANSPARENT,
        };
        let style_border = resolve_border(self.style);
        let border_color = style_border
            .map(|border| border.colors[0])
            .unwrap_or_else(|| self.border_color());

        if node.role == Switch {
            let track_w = 40.0_f32.min(rect.width.max(1.0));
            let track_h = 24.0_f32.min(rect.height.max(1.0)).min(24.0);
            let track = Rect::new(
                rect.right() - track_w,
                rect.y + (rect.height - track_h).max(0.0) / 2.0,
                track_w,
                track_h,
            );
            self.push_rect(
                track,
                Radii::uniform(track_h / 2.0),
                Some(if style_bg.a > 0.0 {
                    style_bg
                } else {
                    self.surface_subtle()
                }),
                Some(BorderSpec {
                    width: 1.0,
                    colors: [border_color; 4],
                }),
                None,
            );
            let toggled = node.state.checked == Some(true) || node.state.selected;
            let knob = 18.0_f32.min(track_h);
            let knob_x = if toggled {
                track.x + track_w - knob - 2.0
            } else {
                track.x + 2.0
            };
            let knob_rect = Rect::new(knob_x, track.y + (track_h - knob) / 2.0, knob, knob);
            self.push_rect(
                knob_rect,
                Radii::uniform(knob / 2.0),
                Some(self.theme.token_color_or("--surface-raised", Color::WHITE)),
                Some(BorderSpec {
                    width: 1.0,
                    colors: [self.border_color(); 4],
                }),
                Some(ShadowSpec {
                    offset_x: 0.0,
                    offset_y: 1.0,
                    blur: 2.0,
                    spread: 0.0,
                    color: Color::new(0.0, 0.0, 0.0, 0.05),
                }),
            );
            if self.focus_visible && node.state.enabled {
                self.push_focus_ring(track, Radii::uniform(track_h / 2.0));
            }
        } else {
            let control = 20.0_f32.min(rect.width.max(1.0)).min(rect.height.max(1.0));
            let control_rect = Rect::new(rect.x, rect.y, control, control);
            let radius = if node.role == Radio {
                Radii::uniform(control / 2.0)
            } else {
                Radii::uniform(6.0_f32.min(control / 2.0))
            };
            self.push_rect(
                control_rect,
                radius,
                Some(if style_bg.a > 0.0 {
                    style_bg
                } else {
                    self.theme.token_color_or("--surface-canvas", Color::WHITE)
                }),
                Some(BorderSpec {
                    width: 1.0,
                    colors: [border_color; 4],
                }),
                None,
            );
            let checked = node.state.checked == Some(true);
            if checked {
                if node.role == Checkbox {
                    self.icon("check", control_rect, 12.0, self.foreground);
                } else {
                    let diameter = 8.0_f32.min(control - 4.0).max(2.0);
                    let center = control_rect.center();
                    let color = self
                        .theme
                        .token_color_or("--accent-default", self.foreground);
                    self.push_rect(
                        Rect::new(
                            center.x - diameter / 2.0,
                            center.y - diameter / 2.0,
                            diameter,
                            diameter,
                        ),
                        Radii::uniform(diameter / 2.0),
                        Some(color),
                        None,
                        None,
                    );
                }
            }
            if self.focus_visible && node.state.enabled {
                self.push_focus_ring(control_rect, radius);
            }
        }

        let mut title_style = self.base_style();
        title_style.families = self.theme.font_families(crate::theme::FontRole::Body);
        title_style.size = 14.0;
        title_style.weight = 500;
        title_style.line_height = 1.5;
        title_style.letter_spacing = -0.07;
        title_style.color = self.theme.foreground();
        title_style.text_align = TextAlign::Start;
        let mut desc_style = title_style.clone();
        desc_style.size = 12.5;
        desc_style.weight = 400;
        desc_style.line_height = 1.55;
        desc_style.letter_spacing = 0.0;
        desc_style.color = self.theme.token_color_or("--text-secondary", self.muted());

        let title = node.label.trim();
        let description = node
            .description
            .as_deref()
            .map(str::trim)
            .filter(|description| !description.is_empty())
            .unwrap_or("");
        let leading = if node.role == Switch { 56.0 } else { 32.0 };
        let content_x = if node.role == Switch {
            rect.x
        } else {
            rect.x + leading
        };
        let content_w = (rect.width - leading).max(0.0);
        if content_w > 0.0 {
            let title_h = if title.is_empty() {
                0.0
            } else {
                self.text
                    .measure(title, &title_style, Some(content_w))
                    .height
            };
            let desc_h = if description.is_empty() {
                0.0
            } else {
                self.text
                    .measure(description, &desc_style, Some(content_w))
                    .height
            };
            let gap = if title_h > 0.0 && desc_h > 0.0 {
                2.0
            } else {
                0.0
            };
            let total = title_h + gap + desc_h;
            let y = if node.role == Switch {
                rect.y + (rect.height - total).max(0.0) / 2.0
            } else {
                rect.y
            };
            if title_h > 0.0 {
                self.push_text(
                    Rect::new(content_x, y, content_w, title_h),
                    title,
                    title_style,
                    0,
                );
            }
            if desc_h > 0.0 {
                self.push_text(
                    Rect::new(content_x, y + title_h + gap, content_w, desc_h),
                    description,
                    desc_style,
                    0,
                );
            }
        }
    }

    fn draw_spinner_ring(&mut self, rect: Rect, size: f32, color: Color) {
        if rect.is_empty() || !size.is_finite() || size <= 0.0 {
            return;
        }
        let center = rect.center();
        let stroke = (size * 0.09).clamp(1.2, 2.0);
        let ring_radius = (size * 0.5 - stroke * 0.5).max(0.0);
        let dot_radius = stroke * 0.5;
        let track = self
            .theme
            .token_color_or("--spinner-track", self.border_color().with_alpha(0.55));
        let segment_count = 28usize;
        let step = std::f32::consts::TAU / segment_count as f32;
        for index in 0..segment_count {
            let angle = -std::f32::consts::FRAC_PI_2 + index as f32 * step;
            let center_x = center.x + ring_radius * angle.cos();
            let center_y = center.y + ring_radius * angle.sin();
            self.push_rect(
                Rect::new(
                    center_x - dot_radius,
                    center_y - dot_radius,
                    dot_radius * 2.0,
                    dot_radius * 2.0,
                ),
                Radii::uniform(dot_radius),
                Some(track),
                None,
                None,
            );
        }
        let speed = if self.options.animation_time.is_finite() {
            self.options.animation_time.max(0.0)
        } else {
            0.0
        };
        let phase = (speed / 0.8).rem_euclid(1.0) * std::f32::consts::TAU;
        let active_segments = 7usize;
        for index in 0..active_segments {
            let offset = index as f32 - (active_segments - 1) as f32 / 2.0;
            let angle = -std::f32::consts::FRAC_PI_2 + phase + offset * step;
            let center_x = center.x + ring_radius * angle.cos();
            let center_y = center.y + ring_radius * angle.sin();
            self.push_rect(
                Rect::new(
                    center_x - dot_radius,
                    center_y - dot_radius,
                    dot_radius * 2.0,
                    dot_radius * 2.0,
                ),
                Radii::uniform(dot_radius),
                Some(color),
                None,
                None,
            );
        }
    }

    fn draw_skeleton_shimmer(&mut self, rect: Rect) {
        if rect.is_empty() {
            return;
        }
        let time = if self.options.animation_time.is_finite() {
            self.options.animation_time.max(0.0)
        } else {
            0.0
        };
        let phase = (time / 1.4).rem_euclid(1.0);
        let position = (phase * 1.4 - 0.2).clamp(0.02, 0.98);
        let highlight = Color::WHITE.with_alpha(if self.theme.scheme.is_dark() {
            0.09
        } else {
            0.55
        });
        let transparent = highlight.with_alpha(0.0);
        let stops = vec![
            GradientStopSpec {
                color: transparent,
                position: 0.0,
            },
            GradientStopSpec {
                color: highlight,
                position,
            },
            GradientStopSpec {
                color: transparent,
                position: 1.0,
            },
        ];
        self.commands.push(SceneCommand::Gradient(GradientCommand {
            rect,
            radii: self.radii,
            stops,
            angle_deg: 0.0,
            opacity: self.opacity,
            clip: self.clip,
            z_index: self.z_index,
        }));
    }

    fn draw_progress(&mut self) {
        if self.description_has_word("circular") {
            self.draw_circular_progress();
            return;
        }
        let inner = self.rect;
        if inner.is_empty() {
            return;
        }
        let parsed = parse_percent(self.node.value.as_deref());
        let track_height = 6.0_f32.min(inner.height);
        let bar_y = inner.bottom() - track_height;
        let label_row_height = (bar_y - inner.y - 8.0).clamp(0.0, 21.0);

        if label_row_height > 0.0 {
            let label = self.node.label.trim();
            let value = match parsed {
                Some(percent) => format!("{percent:.0}%"),
                None => "working".to_string(),
            };
            let mut label_style = self.styled(14.0, 500, self.foreground);
            label_style.line_height = 1.5;
            let mut value_style = self.mono_style(
                11.0,
                self.theme.token_color_or("--text-tertiary", self.muted()),
            );
            value_style.letter_spacing = 0.66;
            value_style.text_transform = TextTransform::Uppercase;
            value_style.line_height = 1.5;
            value_style.text_align = TextAlign::End;
            let value_width = self
                .text
                .measure(&value, &value_style, Some(inner.width.max(1.0)))
                .width
                .min(inner.width * 0.4);
            let gap = if label.is_empty() { 0.0 } else { 8.0 };
            let label_width = (inner.width - value_width - gap).max(0.0);
            if !label.is_empty() && label_width > 0.0 {
                let label_rect = center_text_rect(
                    self.text,
                    label,
                    &label_style,
                    Rect::new(inner.x, inner.y, label_width, label_row_height),
                );
                self.push_text(label_rect, label, label_style, 0);
            }
            let value_rect = Rect::new(
                inner.right() - value_width,
                inner.y,
                value_width,
                label_row_height,
            );
            let value_rect = center_text_rect(self.text, &value, &value_style, value_rect);
            self.push_text(value_rect, &value, value_style, 0);
        }

        let radius = Radii::uniform((track_height / 2.0).min(999.0));
        let track_color = self.theme.token_color_or(
            "--surface-subtle",
            self.theme
                .token_color_or("--surface-active", self.surface_subtle()),
        );
        let track = Rect::new(inner.x, bar_y, inner.width, track_height);
        self.push_rect(track, radius, Some(track_color), None, None);
        match parsed {
            Some(percent) if percent > 0.0 => {
                let width = inner.width * (percent / 100.0).clamp(0.0, 1.0);
                if width > 0.0 {
                    self.push_rect(
                        Rect::new(inner.x, bar_y, width, track_height),
                        radius,
                        Some(self.foreground),
                        None,
                        None,
                    );
                }
            }
            None => {
                // Indeterminate: 35% bar translating from -110% to 320% over
                // 1.3s ease, clipped to the track.
                let time = if self.options.animation_time.is_finite() {
                    self.options.animation_time.max(0.0)
                } else {
                    0.0
                };
                let phase = (time / 1.3).rem_euclid(1.0);
                let bar_width = inner.width * 0.35;
                let offset = (-1.1 + phase * 4.3) * bar_width;
                let left = (inner.x + offset).max(inner.x);
                let right = (inner.x + offset + bar_width).min(inner.right());
                if right > left {
                    self.push_rect(
                        Rect::new(left, bar_y, right - left, track_height),
                        radius,
                        Some(self.foreground),
                        None,
                        None,
                    );
                }
            }
            _ => {}
        }
    }

    fn draw_circular_progress(&mut self) {
        let rect = self.rect;
        if rect.is_empty() {
            return;
        }
        let parsed = parse_percent(self.node.value.as_deref());
        let percent = parsed.unwrap_or(0.0);
        let ring_size = 48.0_f32.min(rect.width).min(rect.height);
        if ring_size <= 0.0 {
            return;
        }
        let ring = Rect::new(
            rect.center().x - ring_size / 2.0,
            rect.y + ((rect.height - ring_size) / 2.0).max(0.0),
            ring_size,
            ring_size,
        );
        let center = ring.center();
        let radius = (ring_size * 18.0 / 48.0).max(1.0);
        let stroke = 4.0_f32.min(ring_size / 8.0);
        let dot = stroke * 0.5;
        let track = self
            .theme
            .token_color_or("--border-hairline", self.border_color().with_alpha(0.55));
        let segments = 48usize;
        let step = std::f32::consts::TAU / segments as f32;
        for index in 0..segments {
            let angle = -std::f32::consts::FRAC_PI_2 + index as f32 * step;
            let cx = center.x + radius * angle.cos();
            let cy = center.y + radius * angle.sin();
            self.push_rect(
                Rect::new(cx - dot, cy - dot, dot * 2.0, dot * 2.0),
                Radii::uniform(dot),
                Some(track),
                None,
                None,
            );
        }
        let active = ((percent.clamp(0.0, 100.0) / 100.0) * segments as f32).round() as usize;
        for index in 0..active.min(segments) {
            let angle = -std::f32::consts::FRAC_PI_2 + index as f32 * step;
            let cx = center.x + radius * angle.cos();
            let cy = center.y + radius * angle.sin();
            self.push_rect(
                Rect::new(cx - dot, cy - dot, dot * 2.0, dot * 2.0),
                Radii::uniform(dot),
                Some(self.foreground),
                None,
                None,
            );
        }
        let text = match parsed {
            Some(value) => format!("{value:.0}%"),
            None => "…".to_string(),
        };
        let mut style = self.mono_style(
            10.0,
            self.theme
                .token_color_or("--text-secondary", self.ink_secondary()),
        );
        style.line_height = 1.4;
        let text_rect = center_text_rect(self.text, &text, &style, ring);
        self.push_text(text_rect, &text, style, 0);
        let label = self.node.label.trim();
        if !label.is_empty() && ring.bottom() + 8.0 < rect.bottom() {
            let mut label_style = self.styled(14.0, 500, self.ink_primary());
            label_style.line_height = 1.5;
            let y = ring.bottom() + 8.0;
            let label_h = (rect.bottom() - y).clamp(0.0, 21.0);
            if label_h > 0.0 {
                let area = Rect::new(rect.x, y, rect.width, label_h);
                let text_rect = center_text_rect(self.text, label, &label_style, area);
                self.push_text(text_rect, label, label_style, 0);
            }
        }
    }

    fn draw_statistic(&mut self) {
        let inner = self.content_rect;
        if inner.is_empty() {
            return;
        }
        let title = self.node.label.trim().to_string();
        let value = {
            let raw = self.node.value.as_deref().unwrap_or("").trim();
            if raw.is_empty() {
                "-".to_string()
            } else {
                raw.to_string()
            }
        };
        let description = self
            .node
            .description
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        let mut y = inner.y;
        if !title.is_empty() {
            let mut style = self.mono_style(10.5, self.muted());
            style.weight = 500;
            style.letter_spacing = 0.63;
            style.text_transform = TextTransform::Uppercase;
            style.line_height = 1.3;
            let h = self
                .text
                .measure(&title, &style, Some(inner.width.max(1.0)))
                .height
                .max(13.0)
                .min((inner.bottom() - y).max(0.0));
            if h > 0.0 {
                self.push_text(Rect::new(inner.x, y, inner.width, h), &title, style, 0);
                y += h + 2.0;
            }
        }
        if y < inner.bottom() {
            let mut style = self.styled(24.0, 600, self.foreground);
            style.letter_spacing = -0.96;
            style.line_height = 1.15;
            let remaining = (inner.bottom() - y).max(0.0);
            let value_budget = if description.is_empty() {
                remaining
            } else {
                (remaining - 15.0).max(0.0)
            };
            let measured = self
                .text
                .measure(&value, &style, Some(inner.width.max(1.0)))
                .height;
            let h = measured.min(value_budget);
            if h > 0.0 {
                self.push_text(Rect::new(inner.x, y, inner.width, h), &value, style, 0);
                y += h + 2.0;
            }
        }
        if !description.is_empty() && y < inner.bottom() {
            let lower = description.to_ascii_lowercase();
            let color =
                if description.starts_with('+') || lower.contains("up") || lower.contains("rise") {
                    self.success()
                } else if description.starts_with('-')
                    || lower.contains("down")
                    || lower.contains("drop")
                {
                    self.danger()
                } else {
                    self.muted()
                };
            let mut style = self.mono_style(10.5, color);
            style.line_height = 1.3;
            let h = self
                .text
                .measure(&description, &style, Some(inner.width.max(1.0)))
                .height
                .max(12.0)
                .min((inner.bottom() - y).max(0.0));
            if h > 0.0 {
                self.push_text(
                    Rect::new(inner.x, y, inner.width, h),
                    &description,
                    style,
                    0,
                );
            }
        }
    }

    fn draw_timeline(&mut self) {
        let rect = self.rect;
        let line_color = self.border_color().with_alpha(0.7);
        let line_x = rect.x + 10.0;
        let line = Rect::new(
            line_x - 1.0,
            rect.y + 4.0,
            2.0,
            (rect.height - 8.0).max(0.0),
        );
        self.push_rect_z(line, Radii::uniform(1.0), Some(line_color), None, None, 1);
        let children = self.direct_children();
        let accent = self.accent();
        let muted = self.muted();
        let bg = self.theme.background();
        for (child, child_rect) in children {
            let y = child_rect.y + 8.0f32.min(child_rect.height / 2.0);
            if y < rect.y || y > rect.bottom() {
                continue;
            }
            let active = child.state.selected || child.state.checked == Some(true);
            let color = if active {
                accent
            } else {
                muted.with_alpha(0.7)
            };
            let dot = Rect::new(line_x - 4.0, y - 4.0, 8.0, 8.0);
            self.push_rect_z(
                dot,
                Radii::uniform(4.0),
                Some(color),
                Some(BorderSpec {
                    width: 2.0,
                    colors: [bg; 4],
                }),
                None,
                2,
            );
        }
    }

    fn draw_carousel(&mut self) {
        let rect = self.rect;
        let controls = crate::geometry::carousel_layout(self.node, rect);
        let count = self.node.children.len();
        if count <= 1 {
            return;
        }
        let bg = self
            .theme
            .token_color_or("--surface-overlay", self.surface_raised());
        let border = self.border_color();
        for (area, name) in [
            (controls.prev, "chevron-left"),
            (controls.next, "chevron-right"),
        ] {
            if let Some(area) = area {
                self.push_rect(
                    area,
                    Radii::uniform(area.width / 2.0),
                    Some(bg.with_alpha(0.85)),
                    Some(BorderSpec {
                        width: 1.0,
                        colors: [border.with_alpha(0.6); 4],
                    }),
                    None,
                );
                let fg = self.foreground;
                self.icon(name, area, 16.0f32.min(area.width * 0.6), fg);
            }
        }
        let accent = self.accent();
        let muted = self.muted();
        for (index, dot) in controls.dots.iter().enumerate() {
            let color = if index == controls.active {
                accent
            } else {
                muted.with_alpha(0.4)
            };
            self.fill(*dot, Radii::uniform(dot.width / 2.0), color);
        }
    }

    fn draw_column_header(&mut self) {
        let rect = self.rect;
        let border = self.border_color();
        if rect.height >= 1.0 {
            self.fill(
                Rect::new(rect.x, rect.bottom() - 1.0, rect.width, 1.0),
                Radii::ZERO,
                border,
            );
        }
        if !self.node.actions.contains(&Action::Click) {
            return;
        }
        let label = self.node.label.trim();
        let mut label_style = self.styled(13.0, 500, self.ink_muted());
        label_style.line_height = 1.5;
        let content = self.content_rect;
        let label_w = self
            .text
            .measure(label, &label_style, Some(content.width.max(1.0)))
            .width;
        let x = content.x + label_w + 8.0;
        if x + 9.0 > rect.right() {
            return;
        }
        let y = content.y + ((content.height - 12.0) / 2.0).max(0.0);
        let icon_rect = Rect::new(x, y, 9.0, 12.0);
        let direction = self.node.value.as_deref().unwrap_or("").trim();
        let asc = direction.eq_ignore_ascii_case("asc");
        let desc = direction.eq_ignore_ascii_case("desc");
        let primary = self.ink_primary();
        let inactive = if self.node.state.hovered {
            self.ink_muted()
        } else {
            self.theme
                .token_color_or("--border-strong", Color::new(0.831, 0.831, 0.847, 1.0))
        };
        let up_color = if asc { primary } else { inactive };
        let down_color = if desc { primary } else { inactive };
        let up = vec![
            PathCommandOp::MoveTo(Point::new(x + 4.5, y + 1.0)),
            PathCommandOp::LineTo(Point::new(x + 8.0, y + 5.0)),
            PathCommandOp::LineTo(Point::new(x + 1.0, y + 5.0)),
            PathCommandOp::Close,
        ];
        let down = vec![
            PathCommandOp::MoveTo(Point::new(x + 4.5, y + 11.0)),
            PathCommandOp::LineTo(Point::new(x + 8.0, y + 7.0)),
            PathCommandOp::LineTo(Point::new(x + 1.0, y + 7.0)),
            PathCommandOp::Close,
        ];
        self.commands.push(content::path_command(
            icon_rect,
            up,
            Some(up_color),
            None,
            self.clip,
            self.z_index,
            self.opacity,
        ));
        self.commands.push(content::path_command(
            icon_rect,
            down,
            Some(down_color),
            None,
            self.clip,
            self.z_index,
            self.opacity,
        ));
    }

    fn draw_table_row(&mut self) {
        let rect = self.rect;
        if !self.table_last_row && rect.height >= 1.0 {
            let color = self.border_color();
            self.fill(
                Rect::new(rect.x, rect.bottom() - 1.0, rect.width, 1.0),
                Radii::ZERO,
                color,
            );
        }
        if self.node.state.selected && rect.width >= 2.0 {
            let color = self.ink_primary();
            self.fill(
                Rect::new(rect.x, rect.y, 2.0, rect.height),
                Radii::ZERO,
                color,
            );
        }
    }

    fn draw_breadcrumb(&mut self) {
        let children: Vec<Rect> = self
            .direct_children()
            .into_iter()
            .map(|(_, rect)| rect)
            .collect();
        let mut sep_style = self.styled(12.5, 400, self.ink_muted());
        sep_style.line_height = 1.5;
        sep_style.text_align = TextAlign::Center;
        for pair in children.windows(2) {
            let a = pair[0];
            let b = pair[1];
            if (a.y - b.y).abs() > 4.0 {
                continue;
            }
            let mid = (a.right() + b.x) / 2.0;
            if mid <= a.right() || mid >= b.x {
                continue;
            }
            let area = Rect::new(mid - 4.0, a.y, 8.0, a.height);
            let r = center_text_rect(self.text, "/", &sep_style, area);
            self.push_text(r, "/", sep_style.clone(), 0);
        }
    }

    fn draw_pagination(&mut self) {
        let (pages, current) = crate::geometry::pagination_model(self.node);
        let buttons = crate::geometry::pagination_layout(self.node, self.rect);
        let canvas = self
            .theme
            .token_color_or("--surface-canvas", self.theme.background());
        let border = self.border_color();
        let secondary = self.ink_secondary();
        let primary = self.ink_primary();
        let accent_bg = self.theme.token_color_or(
            "--btn-bg",
            self.theme.token_color_or("--accent-default", self.accent()),
        );
        let accent_ink = self.theme.token_color_or(
            "--btn-ink",
            self.theme.token_color_or("--accent-ink", Color::WHITE),
        );
        for (button, hit) in buttons {
            let is_current =
                matches!(hit, crate::geometry::PaginationHit::Page(page) if page == current);
            let (fill, outline) = if is_current {
                (accent_bg, accent_bg)
            } else {
                (canvas, border)
            };
            self.push_rect(
                button,
                Radii::uniform(8.0),
                Some(fill),
                Some(BorderSpec {
                    width: 1.0,
                    colors: [outline; 4],
                }),
                None,
            );
            match hit {
                crate::geometry::PaginationHit::Prev(_) => {
                    let color = if is_current { accent_ink } else { secondary };
                    self.icon("chevron-left", button, 14.0, color);
                }
                crate::geometry::PaginationHit::Next(_) => {
                    let color = if is_current { accent_ink } else { secondary };
                    self.icon("chevron-right", button, 14.0, color);
                }
                crate::geometry::PaginationHit::Page(page) => {
                    let mut style =
                        self.mono_style(11.5, if is_current { accent_ink } else { secondary });
                    style.weight = 400;
                    style.line_height = 1.5;
                    style.letter_spacing = 0.0;
                    style.text_align = TextAlign::Center;
                    let text = page.to_string();
                    let r = center_text_rect(self.text, &text, &style, button);
                    self.push_text(r, &text, style, 0);
                }
            }
        }
        let _ = (pages, primary);
    }

    fn draw_stepper(&mut self) {
        let current = self
            .node
            .children
            .iter()
            .position(|child| child.state.selected)
            .unwrap_or(0);
        let children: Vec<(Rect, String, String)> = self
            .node
            .children
            .iter()
            .filter_map(|child| {
                let rect = self.layout.boxes.get(&child.id)?.rect;
                let props = child.compile_props();
                let free = props.free_text().trim();
                let desc = if !free.is_empty() {
                    free.to_string()
                } else {
                    child
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .unwrap_or("")
                        .to_string()
                };
                Some((rect, child.label.trim().to_string(), desc))
            })
            .collect();
        let ink = self.ink_primary();
        let secondary = self.ink_secondary();
        let canvas = self
            .theme
            .token_color_or("--surface-canvas", self.theme.background());
        let border_strong = self
            .theme
            .token_color_or("--border-strong", Color::new(0.831, 0.831, 0.847, 1.0));
        let accent_bg = self.theme.token_color_or(
            "--btn-bg",
            self.theme.token_color_or("--accent-default", self.accent()),
        );
        let accent_ink = self.theme.token_color_or(
            "--btn-ink",
            self.theme.token_color_or("--accent-ink", Color::WHITE),
        );
        for (index, (rect, title, desc)) in children.iter().enumerate() {
            let marker = Rect::new(rect.x, rect.y, 24.0, 24.0);
            let done = index < current;
            let is_current = index == current;
            if done {
                self.push_rect(marker, Radii::uniform(12.0), Some(accent_bg), None, None);
                self.icon("check", marker, 13.0, accent_ink);
            } else {
                let outline = if is_current { ink } else { border_strong };
                self.push_rect(
                    marker,
                    Radii::uniform(12.0),
                    Some(canvas),
                    Some(BorderSpec {
                        width: 1.0,
                        colors: [outline; 4],
                    }),
                    None,
                );
                let mut style = self.mono_style(11.0, if is_current { ink } else { secondary });
                style.weight = if is_current { 600 } else { 400 };
                style.line_height = 1.5;
                style.letter_spacing = 0.0;
                style.text_align = TextAlign::Center;
                let text = (index + 1).to_string();
                let r = center_text_rect(self.text, &text, &style, marker);
                self.push_text(r, &text, style, 0);
            }
            let text_x = rect.x + 36.0;
            let width = (rect.right() - text_x).max(0.0);
            if width <= 0.0 {
                continue;
            }
            let mut title_style = self.styled(13.0, 500, ink);
            title_style.line_height = 1.5;
            self.push_text(
                Rect::new(text_x, rect.y + 4.0, width, 19.5_f32.min(rect.height)),
                title,
                title_style,
                0,
            );
            if !desc.is_empty() && rect.height >= 43.0 {
                let mut desc_style = self.styled(12.0, 400, secondary);
                desc_style.line_height = 1.5;
                self.push_text(
                    Rect::new(text_x, rect.y + 25.5, width, 18.0),
                    desc,
                    desc_style,
                    0,
                );
            }
        }
    }

    fn collect_tree_entries(
        node: &Node,
        depth: usize,
        layout: &LayoutResult,
        entries: &mut Vec<(Rect, usize, bool, bool)>,
    ) {
        for child in &node.children {
            if let Some(layout_box) = layout.boxes.get(&child.id) {
                if matches!(child.role, Role::ListItem | Role::Row | Role::TreeView) {
                    entries.push((
                        layout_box.rect,
                        depth,
                        !child.children.is_empty(),
                        child.state.expanded == Some(true),
                    ));
                }
                Self::collect_tree_entries(child, depth + 1, layout, entries);
            } else {
                Self::collect_tree_entries(child, depth + 1, layout, entries);
            }
        }
    }

    fn draw_tree_view(&mut self) {
        let root_rect = self.rect;
        let mut entries = Vec::new();
        Self::collect_tree_entries(self.node, 0, self.layout, &mut entries);
        let muted = self.muted();
        for (row_rect, depth, has_children, expanded) in entries {
            if !has_children {
                continue;
            }
            let x = root_rect.x + 4.0 + depth as f32 * 12.0;
            let y = row_rect.center().y;
            let icon_rect = Rect::new(x, y - 6.0, 12.0, 12.0);
            if icon_rect.x >= root_rect.x && icon_rect.x <= root_rect.right() {
                self.icon(
                    if expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    icon_rect,
                    12.0,
                    muted,
                );
            }
        }
    }

    fn draw_heatmap(&mut self) {
        let spec = content::parse_heatmap_data(
            self.node.value.as_deref(),
            self.node.description.as_deref().unwrap_or(""),
        );
        let inner = self.rect.inset(2.0);
        if inner.is_empty() {
            return;
        }
        let base = self.theme.token_color_or("--chart-1", self.accent());
        let empty_bg = self.surface_subtle();
        if spec.values.is_empty() {
            let cols = 7usize;
            let rows = ((inner.height / 12.0).ceil() as usize).clamp(2, 6);
            let gap = 2.0f32;
            let cw = ((inner.width - gap * (cols as f32 - 1.0)) / cols as f32).max(1.0);
            let ch = ((inner.height - gap * (rows as f32 - 1.0)) / rows as f32).max(1.0);
            for row in 0..rows {
                for col in 0..cols {
                    let cell = Rect::new(
                        inner.x + col as f32 * (cw + gap),
                        inner.y + row as f32 * (ch + gap),
                        cw,
                        ch,
                    );
                    self.push_rect(cell, Radii::uniform(2.0), Some(empty_bg), None, None);
                }
            }
            return;
        }
        let cols = spec.cols.max(1);
        let rows = spec.values.len().div_ceil(cols).max(1);
        let gap = 2.0f32;
        let cw = ((inner.width - gap * (cols as f32 - 1.0)) / cols as f32).max(1.0);
        let ch = ((inner.height - gap * (rows as f32 - 1.0)) / rows as f32).max(1.0);
        let min = spec.values.iter().copied().fold(f32::INFINITY, f32::min);
        let max = spec
            .values
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        for (index, value) in spec.values.iter().enumerate() {
            let row = index / cols;
            let col = index % cols;
            if row >= rows {
                break;
            }
            let t = if max > min {
                ((value - min) / (max - min)).clamp(0.0, 1.0)
            } else {
                0.5
            };
            let color = empty_bg.lerp(base, 0.2 + 0.8 * t);
            let cell = Rect::new(
                inner.x + col as f32 * (cw + gap),
                inner.y + row as f32 * (ch + gap),
                cw,
                ch,
            );
            self.push_rect(cell, Radii::uniform(2.0), Some(color), None, None);
        }
    }

    fn draw_chart(&mut self) {
        let spec = content::parse_chart_data(
            self.node.value.as_deref(),
            self.node.description.as_deref().unwrap_or(""),
        );
        let rect = self.rect;
        let title = self.node.label.trim().to_string();
        let mut plot = rect.inset(10.0);
        if plot.is_empty() {
            return;
        }
        if !title.is_empty() {
            let style = self.styled(12.5, 500, self.foreground);
            let h = 18.0f32.min(plot.height);
            if h > 0.0 {
                self.push_text(Rect::new(plot.x, plot.y, plot.width, h), &title, style, 0);
                plot = Rect::new(
                    plot.x,
                    plot.y + h + 4.0,
                    plot.width,
                    (plot.height - h - 4.0).max(0.0),
                );
            }
        }
        let legend_h = if spec.labels.is_empty() {
            0.0
        } else {
            16.0f32.min(plot.height * 0.2)
        };
        let plot = Rect::new(
            plot.x + 4.0,
            plot.y + 4.0,
            (plot.width - 8.0).max(0.0),
            (plot.height - 8.0 - legend_h).max(0.0),
        );
        if plot.width < 4.0 || plot.height < 4.0 {
            return;
        }
        let palette = [
            self.theme.token_color_or("--chart-1", self.accent()),
            self.theme.token_color_or("--chart-2", self.success()),
            self.theme.token_color_or("--chart-3", self.warning()),
            self.theme.token_color_or("--chart-4", self.danger()),
            self.theme.token_color_or("--chart-5", self.accent()),
        ];
        let grid_color = self.border_color().with_alpha(0.35);
        for index in 1..=3 {
            let y = plot.y + plot.height * index as f32 / 4.0;
            self.fill(
                Rect::new(plot.x, y, plot.width, 1.0),
                Radii::ZERO,
                grid_color,
            );
        }
        match spec.kind {
            content::ChartKind::Bar => {
                let max = spec
                    .values
                    .iter()
                    .copied()
                    .fold(0.0f32, f32::max)
                    .max(f32::EPSILON);
                let count = spec.values.len().max(1) as f32;
                let slot = plot.width / count;
                let bar_w = (slot * 0.62).max(1.0);
                for (index, value) in spec.values.iter().enumerate() {
                    let h = ((value / max).clamp(0.0, 1.0) * plot.height).max(if *value > 0.0 {
                        2.0
                    } else {
                        0.0
                    });
                    if h <= 0.0 {
                        continue;
                    }
                    let x = plot.x + slot * index as f32 + (slot - bar_w) / 2.0;
                    let area = Rect::new(x, plot.bottom() - h, bar_w, h);
                    self.push_rect(
                        area,
                        Radii::uniform(2.0),
                        Some(palette[index % palette.len()]),
                        None,
                        None,
                    );
                }
            }
            content::ChartKind::Line | content::ChartKind::Area => {
                let max = spec
                    .values
                    .iter()
                    .copied()
                    .fold(0.0f32, f32::max)
                    .max(f32::EPSILON);
                let count = spec.values.len();
                let points: Vec<Point> = spec
                    .values
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        let t = if count <= 1 {
                            0.5
                        } else {
                            index as f32 / (count - 1) as f32
                        };
                        Point::new(
                            plot.x + t * plot.width,
                            plot.bottom() - (value / max).clamp(0.0, 1.0) * plot.height,
                        )
                    })
                    .collect();
                let line_color = palette[0];
                if spec.kind == content::ChartKind::Area && !points.is_empty() {
                    let mut polygon = points.clone();
                    polygon.push(Point::new(plot.right(), plot.bottom()));
                    polygon.push(Point::new(plot.x, plot.bottom()));
                    let ops = content::path_from_points(&polygon, true);
                    let command = content::path_command(
                        plot,
                        ops,
                        Some(line_color.with_alpha(0.20)),
                        None,
                        self.clip,
                        self.z_index,
                        self.opacity,
                    );
                    self.commands.push(command);
                }
                if points.len() >= 2 {
                    let ops = content::path_from_points(&points, false);
                    let command = content::path_command(
                        plot,
                        ops,
                        None,
                        Some((2.0, line_color)),
                        self.clip,
                        self.z_index,
                        self.opacity,
                    );
                    self.commands.push(command);
                }
                let point_border = self.theme.background();
                for point in &points {
                    self.push_rect(
                        Rect::new(point.x - 3.0, point.y - 3.0, 6.0, 6.0),
                        Radii::uniform(3.0),
                        Some(line_color),
                        Some(BorderSpec {
                            width: 1.0,
                            colors: [point_border; 4],
                        }),
                        None,
                    );
                }
            }
            content::ChartKind::Pie | content::ChartKind::Donut => {
                let total = spec
                    .values
                    .iter()
                    .map(|value| value.abs())
                    .sum::<f32>()
                    .max(f32::EPSILON);
                let center = plot.center();
                let radius = (plot.width.min(plot.height) / 2.0 * 0.9).max(1.0);
                let mut start = -90.0f32;
                for (index, value) in spec.values.iter().enumerate() {
                    let sweep = 360.0 * (value.abs() / total);
                    if sweep <= 0.0 {
                        continue;
                    }
                    let ops = content::pie_wedge(center, radius, start, start + sweep);
                    let command = content::path_command(
                        plot,
                        ops,
                        Some(palette[index % palette.len()]),
                        None,
                        self.clip,
                        self.z_index,
                        self.opacity,
                    );
                    self.commands.push(command);
                    start += sweep;
                }
                if spec.kind == content::ChartKind::Donut {
                    let hole_r = radius * 0.55;
                    let hole = Rect::new(
                        center.x - hole_r,
                        center.y - hole_r,
                        hole_r * 2.0,
                        hole_r * 2.0,
                    );
                    let hole_color = self
                        .theme
                        .token_color_or("--surface-raised", self.theme.background());
                    self.push_rect(hole, Radii::uniform(hole_r), Some(hole_color), None, None);
                }
            }
        }
        if spec.values.is_empty() && !plot.is_empty() {
            let points = [
                Point::new(plot.x, plot.center().y),
                Point::new(plot.right(), plot.center().y),
            ];
            let ops = content::path_from_points(&points, false);
            self.commands.push(content::path_command(
                plot,
                ops,
                None,
                Some((1.0, grid_color)),
                self.clip,
                self.z_index,
                self.opacity,
            ));
        }
        if !spec.labels.is_empty() {
            let y = rect.bottom() - 12.0 - legend_h;
            let mut x = rect.x + 10.0;
            let style = self.styled(10.0, 400, self.muted());
            for (index, label) in spec.labels.iter().enumerate() {
                let width = self.text.measure(label, &style, None).width;
                if x + 8.0 + width > rect.right() - 8.0 {
                    break;
                }
                let color = palette[index % palette.len()];
                self.push_rect(
                    Rect::new(x, y + 4.0, 6.0, 6.0),
                    Radii::uniform(2.0),
                    Some(color),
                    None,
                    None,
                );
                self.push_text(
                    Rect::new(x + 9.0, y, width.max(1.0) + 2.0, legend_h.max(10.0)),
                    label,
                    style.clone(),
                    0,
                );
                x += 9.0 + width + 10.0;
            }
        }
    }

    fn draw_code_viewer(&mut self) {
        let raw = self
            .node
            .value
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.node.label.clone());
        if raw.trim().is_empty() {
            return;
        }
        let description = self.node.description.as_deref().unwrap_or("").to_string();
        let diff_mode = description
            .split_whitespace()
            .any(|token| token.eq_ignore_ascii_case("diff"));
        let language =
            content::language_from_description(&description).unwrap_or_else(|| "text".to_string());
        let lines = content::parse_code_lines(&raw, &language, diff_mode);
        if lines.is_empty() {
            return;
        }
        let rect = self.rect;
        let local_clip = match self.clip {
            Some(clip) => clip.intersect(rect).unwrap_or(Rect::ZERO),
            None => rect,
        };
        if local_clip.is_empty() {
            return;
        }
        let padding = crate::layout::CODE_VIEWER_PADDING;
        let gutter_w = 34.0f32;
        let line_h = crate::layout::CODE_VIEWER_LINE_HEIGHT;
        let scroll_y = self
            .layout
            .boxes
            .get(&self.node.id)
            .map(|layout_box| layout_box.scroll_offset.y)
            .filter(|offset| offset.is_finite())
            .unwrap_or(0.0)
            .max(0.0);
        let fg = self.foreground;
        let muted = self.muted();
        let accent = self.accent();
        let success = self.success();
        let danger = self.danger();
        let keyword_color = self.theme.token_color_or("--chart-4", accent);
        let number_color = self.theme.token_color_or("--chart-2", success);
        let success_bg = self
            .theme
            .token_color_or("--status-success-bg", success.with_alpha(0.15))
            .with_alpha(0.55);
        let danger_bg = self
            .theme
            .token_color_or("--status-danger-bg", danger.with_alpha(0.15))
            .with_alpha(0.55);
        let accent_bg = self
            .theme
            .token_color_or("--accent-soft", accent.with_alpha(0.10))
            .with_alpha(0.7);
        let code_x = rect.x + padding + gutter_w + 6.0;
        let first_line = ((scroll_y - padding).max(0.0) / line_h).floor() as usize;
        let first_y = rect.y + padding - scroll_y + first_line as f32 * line_h;
        for (index, line) in lines.iter().enumerate().skip(first_line) {
            let y = first_y + (index - first_line) as f32 * line_h;
            if y > rect.bottom() + 0.5 {
                break;
            }
            if y + line_h < rect.y - 0.5 {
                continue;
            }
            let background = match line.kind {
                content::CodeLineKind::Add => Some(success_bg),
                content::CodeLineKind::Del => Some(danger_bg),
                content::CodeLineKind::Hunk => Some(accent_bg),
                _ => None,
            };
            if let Some(color) = background {
                self.commands.push(SceneCommand::Rect(RectCommand {
                    rect: Rect::new(rect.x + 4.0, y - 1.0, (rect.width - 8.0).max(0.0), line_h),
                    radii: Radii::uniform(2.0),
                    fill: Some(color),
                    border: None,
                    shadow: None,
                    opacity: self.opacity,
                    clip: Some(local_clip),
                    z_index: self.z_index,
                }));
            }
            let gutter_rect = Rect::new(rect.x + padding, y, gutter_w - 4.0, line_h);
            if let Some(number) = line.line_number {
                let mut style = self.mono_style(11.0, muted.with_alpha(0.65));
                style.text_align = TextAlign::End;
                let text = number.to_string();
                let r = center_text_rect(self.text, &text, &style, gutter_rect);
                self.push_text_clipped(r, &text, style, Some(local_clip), 0);
            } else if diff_mode {
                let (sign, color) = match line.kind {
                    content::CodeLineKind::Add => ("+", success),
                    content::CodeLineKind::Del => ("-", danger),
                    content::CodeLineKind::Hunk => ("@", accent),
                    _ => ("", muted),
                };
                if !sign.is_empty() {
                    let mut style = self.mono_style(11.5, color);
                    style.text_align = TextAlign::End;
                    let r = center_text_rect(self.text, sign, &style, gutter_rect);
                    self.push_text_clipped(r, sign, style, Some(local_clip), 0);
                }
            }
            let mut x = code_x;
            for span in &line.spans {
                let color = match span.kind {
                    content::CodeTokenKind::Keyword => keyword_color,
                    content::CodeTokenKind::String => success,
                    content::CodeTokenKind::Comment => muted.with_alpha(0.75),
                    content::CodeTokenKind::Number => number_color,
                    content::CodeTokenKind::Plain => fg,
                };
                let style = self.mono_style(12.5, color);
                let width = self.text.measure(&span.text, &style, None).width.max(1.0);
                if x + width > rect.right() - 4.0 {
                    break;
                }
                let r = Rect::new(x, y, width + 1.0, line_h);
                self.push_text_clipped(r, &span.text, style, Some(local_clip), 0);
                x += width;
            }
        }
    }

    fn draw_rich_text(&mut self) {
        let source = self
            .node
            .value
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.node.label.clone());
        if source.trim().is_empty() {
            return;
        }
        let blocks = content::parse_markdown_blocks(&source);
        if blocks.is_empty() {
            return;
        }
        let area = self.content_rect;
        if area.is_empty() {
            return;
        }
        let local_clip = match self.clip {
            Some(clip) => clip.intersect(area).unwrap_or(Rect::ZERO),
            None => area,
        };
        if local_clip.is_empty() {
            return;
        }
        let saved_clip = self.clip;
        self.clip = Some(local_clip);
        let fg = self.foreground;
        let muted = self.muted();
        let accent = self.accent();
        let base = self.styled(12.5, 400, fg);
        let scroll_y = self
            .layout
            .boxes
            .get(&self.node.id)
            .map(|layout_box| layout_box.scroll_offset.y)
            .filter(|offset| offset.is_finite())
            .unwrap_or(0.0)
            .max(0.0);
        let mut y = area.y - scroll_y;
        let bottom = area.bottom();
        for block in blocks {
            if y >= bottom - 2.0 {
                break;
            }
            match block {
                content::MarkdownBlock::Heading { level, text } => {
                    let size = match level {
                        1 => 21.0,
                        2 => 18.0,
                        3 => 16.0,
                        _ => 14.0,
                    };
                    let mut style = self.styled(size, 700, fg);
                    style.line_height = 1.25;
                    let h = self
                        .text
                        .measure(&text, &style, Some(area.width.max(1.0)))
                        .height
                        .max(size * 1.2)
                        .min((bottom - y).max(0.0));
                    if h > 0.0 {
                        self.push_text(Rect::new(area.x, y, area.width, h), &text, style, 0);
                        y += h + 6.0;
                    }
                }
                content::MarkdownBlock::Paragraph(text) => {
                    y = self
                        .draw_rich_inline(&text, area.x, y, area.width, bottom, &base, local_clip);
                    y += 6.0;
                }
                content::MarkdownBlock::Bullet(text) => {
                    let mut marker_style = self.styled(base.size, 500, muted);
                    marker_style.text_align = TextAlign::Start;
                    let marker = "•";
                    let marker_w = self.text.measure(marker, &marker_style, None).width;
                    if y + 16.0 <= bottom {
                        self.push_text(
                            Rect::new(area.x + 2.0, y, marker_w.max(8.0) + 2.0, 16.0),
                            marker,
                            marker_style,
                            0,
                        );
                    }
                    y = self.draw_rich_inline(
                        &text,
                        area.x + 16.0,
                        y,
                        (area.width - 16.0).max(4.0),
                        bottom,
                        &base,
                        local_clip,
                    );
                    y += 4.0;
                }
                content::MarkdownBlock::Numbered { index, text } => {
                    let marker = format!("{index}.");
                    let mut marker_style = self.styled(base.size, 500, muted);
                    marker_style.text_align = TextAlign::End;
                    if y + 16.0 <= bottom {
                        let r = Rect::new(area.x + 2.0, y, 22.0, 16.0);
                        let rr = center_text_rect(self.text, &marker, &marker_style, r);
                        self.push_text(rr, &marker, marker_style, 0);
                    }
                    y = self.draw_rich_inline(
                        &text,
                        area.x + 26.0,
                        y,
                        (area.width - 26.0).max(4.0),
                        bottom,
                        &base,
                        local_clip,
                    );
                    y += 4.0;
                }
                content::MarkdownBlock::CodeBlock { lang, text } => {
                    let mut style = self.mono_style(11.5, fg);
                    style.line_height = 1.35;
                    let lines: Vec<&str> = text.split('\n').collect();
                    let line_h = 16.0f32;
                    let pad = 8.0f32;
                    let total_h = pad * 2.0 + lines.len().max(1) as f32 * line_h;
                    let visible_h = total_h.min((bottom - y).max(0.0));
                    if visible_h <= 0.0 {
                        y += total_h + 8.0;
                        continue;
                    }
                    let bg = self.surface_subtle();
                    self.push_rect(
                        Rect::new(area.x, y, area.width, total_h),
                        Radii::uniform(6.0),
                        Some(bg),
                        None,
                        None,
                    );
                    let mut line_y = y + pad;
                    for line in lines {
                        if line_y + line_h > y + visible_h + 0.5 {
                            break;
                        }
                        self.push_text(
                            Rect::new(
                                area.x + pad,
                                line_y,
                                (area.width - pad * 2.0).max(0.0),
                                line_h,
                            ),
                            line,
                            style.clone(),
                            0,
                        );
                        line_y += line_h;
                    }
                    if !lang.is_empty() && visible_h >= 16.0 {
                        let mut lang_style = self.styled(9.5, 500, muted);
                        lang_style.text_align = TextAlign::End;
                        let r = Rect::new(area.right() - 54.0, y + 3.0, 46.0, 12.0);
                        let rr = center_text_rect(self.text, &lang, &lang_style, r);
                        self.push_text(rr, &lang, lang_style, 0);
                    }
                    y += total_h + 8.0;
                }
                content::MarkdownBlock::Quote(text) => {
                    let start_y = y;
                    let text_style = self.styled(base.size, 400, muted);
                    y = self.draw_rich_inline(
                        &text,
                        area.x + 14.0,
                        y,
                        (area.width - 14.0).max(4.0),
                        bottom,
                        &text_style,
                        local_clip,
                    );
                    let h = (y - start_y).max(14.0);
                    let bar_color = accent.with_alpha(0.6);
                    self.fill(
                        Rect::new(area.x, start_y, 3.0, h),
                        Radii::uniform(1.5),
                        bar_color,
                    );
                    y += 6.0;
                }
                content::MarkdownBlock::Rule => {
                    let line_color = self.border_color().with_alpha(0.7);
                    if y + 8.0 <= bottom {
                        self.fill(
                            Rect::new(area.x, y + 4.0, area.width, 1.0),
                            Radii::ZERO,
                            line_color,
                        );
                    }
                    y += 12.0;
                }
                content::MarkdownBlock::Table { headers, rows } => {
                    if headers.is_empty() {
                        continue;
                    }
                    let cols = headers.len();
                    let col_w = (area.width / cols as f32).max(20.0);
                    let row_h = 18.0f32;
                    let header_style = self.styled(11.5, 600, fg);
                    let cell_style = self.styled(11.5, 400, fg);
                    if y + row_h > bottom {
                        break;
                    }
                    for (col, header) in headers.iter().enumerate() {
                        let cell = Rect::new(
                            area.x + col as f32 * col_w,
                            y,
                            (col_w - 4.0).max(0.0),
                            row_h,
                        );
                        self.push_text(cell, header, header_style.clone(), 0);
                    }
                    y += row_h;
                    let line_color = self.border_color().with_alpha(0.5);
                    if y <= bottom {
                        self.fill(
                            Rect::new(area.x, y, area.width, 1.0),
                            Radii::ZERO,
                            line_color,
                        );
                    }
                    y += 3.0;
                    for row in rows {
                        if y + row_h > bottom {
                            break;
                        }
                        for (col, cell_text) in row.iter().take(cols).enumerate() {
                            let rect = Rect::new(
                                area.x + col as f32 * col_w,
                                y,
                                (col_w - 4.0).max(0.0),
                                row_h,
                            );
                            self.push_text(rect, cell_text, cell_style.clone(), 0);
                        }
                        y += row_h;
                    }
                    y += 6.0;
                }
            }
        }
        self.clip = saved_clip;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rich_inline(
        &mut self,
        text: &str,
        x: f32,
        mut y: f32,
        width: f32,
        bottom: f32,
        base: &TextStyleSpec,
        clip: Rect,
    ) -> f32 {
        let spans = parse_inline_spans(text);
        let line_h = (base.size * base.line_height.max(1.2)).max(15.0);
        let mut cursor_x = x;
        for span in spans {
            let mut style = base.clone();
            if span.bold {
                style.weight = 700;
            }
            if span.italic {
                style.italic = true;
            }
            if span.link {
                style.color = self.accent();
                style.underline = true;
            }
            if span.code {
                style.families = self.theme.font_families(crate::theme::FontRole::Mono);
                style.size = (base.size - 1.0).max(10.0);
                style.color = self.foreground;
            }
            let mut chunk = String::new();
            for ch in span.text.chars() {
                if ch.is_whitespace() {
                    if !chunk.is_empty() {
                        cursor_x = self.rich_word(
                            &chunk, cursor_x, &mut y, x, width, bottom, &style, line_h, clip,
                        );
                        chunk.clear();
                    }
                    cursor_x = self.rich_word(
                        " ", cursor_x, &mut y, x, width, bottom, &style, line_h, clip,
                    );
                } else {
                    chunk.push(ch);
                }
            }
            if !chunk.is_empty() {
                cursor_x = self.rich_word(
                    &chunk, cursor_x, &mut y, x, width, bottom, &style, line_h, clip,
                );
            }
        }
        y + line_h
    }

    #[allow(clippy::too_many_arguments)]
    fn rich_word(
        &mut self,
        word: &str,
        cursor_x: f32,
        y: &mut f32,
        x: f32,
        width: f32,
        bottom: f32,
        style: &TextStyleSpec,
        line_h: f32,
        clip: Rect,
    ) -> f32 {
        let word_width = self.text.measure(word, style, None).width;
        let mut cursor = cursor_x;
        if word.trim().is_empty() {
            if cursor <= x {
                return x;
            }
            if cursor + word_width > x + width {
                *y += line_h;
                return x;
            }
            return cursor + word_width;
        }
        if cursor + word_width > x + width && cursor > x {
            *y += line_h;
            cursor = x;
        }
        if *y + line_h > bottom + 0.5 {
            return cursor;
        }
        self.push_text_clipped(
            Rect::new(cursor, *y, word_width + 1.0, line_h),
            word,
            style.clone(),
            Some(clip),
            0,
        );
        cursor + word_width
    }

    fn draw_image(&mut self) {
        let raw = self.node.value.as_deref().unwrap_or("").trim().to_string();
        let label = self.node.label.trim().to_string();
        let contain = self.description_has_word("contain");
        let rect = self.rect;
        if let Some(image) = content::load_image_rgba(
            &raw,
            self.options.allow_local_images,
            self.options.asset_root.as_deref(),
        ) {
            let iw = image.width as f32;
            let ih = image.height as f32;
            if iw > 0.0 && ih > 0.0 {
                let (draw_rect, local_clip) = if contain {
                    let scale = (rect.width / iw).min(rect.height / ih);
                    let width = iw * scale;
                    let height = ih * scale;
                    (
                        Rect::new(
                            rect.x + (rect.width - width) / 2.0,
                            rect.y + (rect.height - height) / 2.0,
                            width,
                            height,
                        ),
                        self.clip,
                    )
                } else {
                    let scale = (rect.width / iw).max(rect.height / ih);
                    let width = iw * scale;
                    let height = ih * scale;
                    let x = rect.x + (rect.width - width) / 2.0;
                    let y = rect.y + (rect.height - height) / 2.0;
                    let clip = match self.clip {
                        Some(clip) => clip.intersect(rect).unwrap_or(Rect::ZERO),
                        None => rect,
                    };
                    (Rect::new(x, y, width, height), Some(clip))
                };
                if !local_clip.is_some_and(|clip| clip.is_empty()) {
                    self.commands.push(SceneCommand::Image(ImageCommand {
                        rect: draw_rect,
                        image,
                        clip: local_clip,
                        z_index: self.z_index,
                        opacity: self.opacity,
                    }));
                }
                return;
            }
        }
        let placeholder_bg = self.surface_subtle();
        let border = self.border_color();
        let radii = self.radii;
        self.push_rect(
            rect.inset(0.5),
            radii,
            Some(placeholder_bg),
            Some(BorderSpec {
                width: 1.0,
                colors: [border; 4],
            }),
            None,
        );
        let icon_size = 24.0f32
            .min(rect.height * 0.4)
            .max(12.0)
            .min((rect.width * 0.3).max(8.0));
        let label_h = if label.is_empty() { 0.0 } else { 16.0 };
        let block_h = icon_size + if label_h > 0.0 { label_h + 4.0 } else { 0.0 };
        let mut y = rect.y + ((rect.height - block_h) / 2.0).max(0.0);
        let icon_rect = Rect::new(rect.center().x - icon_size / 2.0, y, icon_size, icon_size);
        let muted = self.muted();
        self.icon("image", icon_rect, icon_size, muted);
        y += icon_size + 4.0;
        if !label.is_empty() && y + label_h <= rect.bottom() + 1.0 {
            let style = self.styled(11.5, 400, muted);
            let area = Rect::new(rect.x + 6.0, y, (rect.width - 12.0).max(0.0), label_h);
            self.text_centered(area, &label, style, 0);
        }
    }

    fn draw_scrollbar(&mut self) {
        let rect = self.rect;
        let horizontal = self.description_has_word("horizontal") || rect.width > rect.height;
        let raw = self.node.value.as_deref().unwrap_or("").trim();
        let ratio = raw
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| {
                if value > 1.0 {
                    (value / 100.0).clamp(0.0, 1.0)
                } else {
                    value.clamp(0.0, 1.0)
                }
            })
            .unwrap_or(0.4);
        let offset = self
            .desc_value("offset")
            .and_then(|value| {
                value
                    .trim_end_matches('%')
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|parsed| parsed.is_finite())
            })
            .unwrap_or(0.0)
            .clamp(0.0, 100.0);
        if self.style.background.is_none() {
            let track = self.surface_subtle();
            let radius = (rect.width.min(rect.height) / 2.0).clamp(1.0, 6.0);
            self.push_rect(rect, Radii::uniform(radius), Some(track), None, None);
        }
        let length = if horizontal { rect.width } else { rect.height };
        let thickness = if horizontal { rect.height } else { rect.width };
        let thumb_len = (length * ratio).max(24.0).min(length.max(1.0));
        let travel = (length - thumb_len).max(0.0);
        let position = travel * (offset / 100.0);
        let color =
            if self.node.state.hovered || self.node.state.pressed || self.node.state.dragging {
                self.foreground.with_alpha(0.75)
            } else {
                self.muted().with_alpha(0.55)
            };
        let thumb = if horizontal {
            Rect::new(rect.x + position, rect.y, thumb_len, rect.height)
        } else {
            Rect::new(rect.x, rect.y + position, rect.width, thumb_len)
        };
        let radius = (thickness / 2.0).clamp(1.0, 6.0);
        self.push_rect(thumb, Radii::uniform(radius), Some(color), None, None);
    }

    fn draw_map(&mut self) {
        let rect = self.rect;
        if self.style.background.is_none() {
            let bg = self.surface_subtle();
            let radii = self.radii;
            self.push_rect(rect, radii, Some(bg), None, None);
        }
        let inner = rect.inset(6.0);
        if inner.is_empty() {
            return;
        }
        let grid = self.border_color().with_alpha(0.28);
        for index in 1..4 {
            let x = inner.x + inner.width * index as f32 / 4.0;
            self.fill(Rect::new(x, inner.y, 1.0, inner.height), Radii::ZERO, grid);
        }
        for index in 1..3 {
            let y = inner.y + inner.height * index as f32 / 3.0;
            self.fill(Rect::new(inner.x, y, inner.width, 1.0), Radii::ZERO, grid);
        }
        let road = self.border_color().with_alpha(0.35);
        let ops = content::path_from_points(
            &[
                Point::new(inner.x, inner.bottom() - inner.height * 0.2),
                Point::new(inner.x + inner.width * 0.35, inner.y + inner.height * 0.55),
                Point::new(inner.x + inner.width * 0.6, inner.y + inner.height * 0.45),
                Point::new(inner.right(), inner.y + inner.height * 0.1),
            ],
            false,
        );
        let command = content::path_command(
            inner,
            ops,
            None,
            Some((2.0, road)),
            self.clip,
            self.z_index,
            self.opacity,
        );
        self.commands.push(command);
        let icon_size = 22.0f32.min(inner.height * 0.35).max(12.0);
        let center_rect = Rect::new(
            rect.center().x - icon_size / 2.0,
            rect.y + rect.height * 0.3,
            icon_size,
            icon_size,
        );
        let accent = self.accent();
        self.icon("map-pin", center_rect, icon_size, accent);
        let label = self.node.label.trim().to_string();
        let coordinates = {
            let value = self.node.value.as_deref().unwrap_or("").trim();
            if !value.is_empty() {
                value.to_string()
            } else {
                self.node
                    .description
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .to_string()
            }
        };
        let title = if label.is_empty() {
            "Map".to_string()
        } else {
            label
        };
        let mut y = center_rect.bottom() + 4.0;
        if y < rect.bottom() {
            let style = self.styled(12.0, 500, self.foreground);
            let area = Rect::new(rect.x + 8.0, y, (rect.width - 16.0).max(0.0), 16.0);
            let r = center_text_rect(self.text, &title, &style, area);
            self.push_text(r, &title, style, 0);
            y += 16.0;
        }
        if !coordinates.is_empty() && y + 12.0 <= rect.bottom() {
            let style = self.styled(10.5, 400, self.muted());
            let area = Rect::new(rect.x + 8.0, y, (rect.width - 16.0).max(0.0), 14.0);
            let r = center_text_rect(self.text, &coordinates, &style, area);
            self.push_text(r, &coordinates, style, 0);
        }
    }

    fn draw_webview(&mut self) {
        let rect = self.rect;
        if self.style.background.is_none() {
            let bg = self.surface_subtle();
            let border = self.border_color();
            let radii = self.radii;
            self.push_rect(
                rect,
                radii,
                Some(bg),
                Some(BorderSpec {
                    width: 1.0,
                    colors: [border; 4],
                }),
                None,
            );
        }
        let inner = rect.inset(8.0);
        if inner.is_empty() {
            return;
        }
        let label = self.node.label.trim().to_string();
        let icon_size = 26.0f32.min(inner.height * 0.35).max(12.0);
        let center_rect = Rect::new(
            inner.center().x - icon_size / 2.0,
            inner.y + ((inner.height - (icon_size + 34.0)) / 2.0).max(0.0),
            icon_size,
            icon_size,
        );
        let muted = self.muted();
        self.icon("globe", center_rect, icon_size, muted);
        let mut y = center_rect.bottom() + 6.0;
        let title = "WebView placeholder";
        let style = self.styled(12.0, 500, self.foreground);
        if y + 16.0 <= inner.bottom() + 0.5 {
            let area = Rect::new(inner.x, y, inner.width, 16.0);
            let r = center_text_rect(self.text, title, &style, area);
            self.push_text(r, title, style, 0);
            y += 16.0;
        }
        if !label.is_empty() {
            let style = self.styled(10.5, 400, muted);
            if y + 14.0 <= inner.bottom() + 0.5 {
                let area = Rect::new(inner.x, y, inner.width, 14.0);
                let r = center_text_rect(self.text, &label, &style, area);
                self.push_text(r, &label, style, 0);
            }
        }
    }

    fn draw_video(&mut self) {
        let rect = self.rect;
        let dark = self.theme.token_color_or(
            "--video",
            self.theme
                .token_color_or("--video-canvas", Color::new(0.04, 0.04, 0.04, 1.0)),
        );
        let radii = if self.radii.is_zero() {
            Radii::uniform(8.0)
        } else {
            self.radii
        };
        self.push_rect(rect, radii, Some(dark), None, None);
        let diameter = 44.0f32
            .min((rect.width * 0.3).max(0.0))
            .min((rect.height * 0.4).max(0.0))
            .clamp(16.0, 44.0);
        let center = rect.center();
        let circle_rect = Rect::new(
            center.x - diameter / 2.0,
            center.y - diameter / 2.0,
            diameter,
            diameter,
        );
        let play_bg = Color::new(1.0, 1.0, 1.0, 0.16);
        let play_border = Color::new(1.0, 1.0, 1.0, 0.35);
        self.push_rect(
            circle_rect,
            Radii::uniform(diameter / 2.0),
            Some(play_bg),
            Some(BorderSpec {
                width: 1.0,
                colors: [play_border; 4],
            }),
            None,
        );
        self.icon(
            "play",
            circle_rect,
            (diameter * 0.5).max(10.0),
            Color::WHITE,
        );
        let label = self.node.label.trim().to_string();
        let duration = self
            .desc_value("duration")
            .or_else(|| {
                let value = self.node.value.as_deref().unwrap_or("").trim();
                if !value.is_empty() && !value.contains("://") && value.len() <= 16 {
                    Some(value.to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        if !label.is_empty() {
            let style = self.styled(11.5, 500, Color::new(1.0, 1.0, 1.0, 0.9));
            let trailing = if duration.is_empty() { 20.0 } else { 74.0 };
            let area = Rect::new(
                rect.x + 10.0,
                rect.bottom() - 22.0,
                (rect.width - trailing).max(0.0),
                16.0,
            );
            if !area.is_empty() {
                let r = center_text_rect(self.text, &label, &style, area);
                self.push_text(r, &label, style, 0);
            }
        }
        if !duration.is_empty() {
            let mut style = self.styled(11.0, 400, Color::new(1.0, 1.0, 1.0, 0.75));
            style.text_align = TextAlign::End;
            let area = Rect::new(rect.right() - 64.0, rect.bottom() - 22.0, 54.0, 16.0);
            if area.x >= rect.x {
                let r = center_text_rect(self.text, &duration, &style, area);
                self.push_text(r, &duration, style, 0);
            }
        }
    }

    fn draw_canvas(&mut self) {
        let rect = self.rect;
        if self.style.background.is_none() {
            let bg = self.surface_subtle();
            let radii = self.radii;
            self.push_rect(rect, radii, Some(bg), None, None);
        }
        let inner = rect.inset(8.0);
        if inner.is_empty() {
            return;
        }
        let grid = self.border_color().with_alpha(0.2);
        let step = 24.0f32;
        let mut x = inner.x + step;
        while x < inner.right() {
            self.fill(Rect::new(x, inner.y, 1.0, inner.height), Radii::ZERO, grid);
            x += step;
        }
        let mut y = inner.y + step;
        while y < inner.bottom() {
            self.fill(Rect::new(inner.x, y, inner.width, 1.0), Radii::ZERO, grid);
            y += step;
        }
        let accent = self.accent();
        let mut points = Vec::new();
        let samples = 12usize;
        for index in 0..=samples {
            let t = index as f32 / samples as f32;
            let px = inner.x + t * inner.width;
            let py = inner.center().y - (t * std::f32::consts::TAU).sin() * inner.height * 0.22;
            points.push(Point::new(px, py));
        }
        let ops = content::path_from_points(&points, false);
        let command = content::path_command(
            inner,
            ops,
            None,
            Some((2.0, accent)),
            self.clip,
            self.z_index,
            self.opacity,
        );
        self.commands.push(command);
        let circle_r = 7.0f32
            .min(inner.width * 0.1)
            .min(inner.height * 0.1)
            .max(3.0);
        let circle = Rect::new(
            inner.x + inner.width * 0.72 - circle_r,
            inner.y + inner.height * 0.3 - circle_r,
            circle_r * 2.0,
            circle_r * 2.0,
        );
        self.fill(circle, Radii::uniform(circle_r), accent.with_alpha(0.35));
    }
}

fn emit_dashed_rect(
    commands: &mut Vec<SceneCommand>,
    rect: Rect,
    color: Color,
    z_index: i32,
    opacity: f32,
    clip: Option<Rect>,
) {
    if rect.is_empty() || color.a <= 0.0 {
        return;
    }
    let dash = 4.0f32;
    let gap = 3.0f32;
    let thickness = 1.0f32;
    let mut push = |x: f32, y: f32, w: f32, h: f32| {
        if w > 0.0 && h > 0.0 {
            commands.push(SceneCommand::Rect(RectCommand {
                rect: Rect::new(x, y, w, h),
                radii: Radii::ZERO,
                fill: Some(color),
                border: None,
                shadow: None,
                opacity,
                clip,
                z_index,
            }));
        }
    };
    let mut x = rect.x;
    while x < rect.right() {
        let w = (rect.right() - x).min(dash);
        push(x, rect.y, w, thickness);
        push(x, rect.bottom() - thickness, w, thickness);
        x += dash + gap;
    }
    let mut y = rect.y + dash + gap;
    let bottom_limit = rect.bottom() - dash - gap;
    while y < bottom_limit {
        let h = (bottom_limit - y).min(dash);
        push(rect.x, y, thickness, h);
        push(rect.right() - thickness, y, thickness, h);
        y += dash + gap;
    }
}

struct InlineSpan {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    link: bool,
}

fn parse_inline_spans(input: &str) -> Vec<InlineSpan> {
    let mut spans = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut index = 0usize;
    let mut plain = String::new();
    let flush_plain = |plain: &mut String, spans: &mut Vec<InlineSpan>| {
        if !plain.is_empty() {
            spans.push(InlineSpan {
                text: std::mem::take(plain),
                bold: false,
                italic: false,
                code: false,
                link: false,
            });
        }
    };
    while index < chars.len() {
        match chars[index] {
            '`' => {
                if let Some(end) = (index + 1..chars.len()).find(|&i| chars[i] == '`') {
                    flush_plain(&mut plain, &mut spans);
                    let text: String = chars[index + 1..end].iter().collect();
                    spans.push(InlineSpan {
                        text,
                        bold: false,
                        italic: false,
                        code: true,
                        link: false,
                    });
                    index = end + 1;
                } else {
                    plain.push('`');
                    index += 1;
                }
            }
            '*' => {
                let bold = index + 1 < chars.len() && chars[index + 1] == '*';
                let marker_len = if bold { 2 } else { 1 };
                if bold {
                    if let Some(pos) = (index + marker_len..chars.len().saturating_sub(1))
                        .find(|&i| chars[i] == '*' && chars[i + 1] == '*')
                    {
                        flush_plain(&mut plain, &mut spans);
                        let text: String = chars[index + marker_len..pos].iter().collect();
                        spans.push(InlineSpan {
                            text,
                            bold: true,
                            italic: false,
                            code: false,
                            link: false,
                        });
                        index = pos + 2;
                        continue;
                    }
                } else if let Some(pos) = (index + 1..chars.len()).find(|&i| chars[i] == '*') {
                    flush_plain(&mut plain, &mut spans);
                    let text: String = chars[index + 1..pos].iter().collect();
                    spans.push(InlineSpan {
                        text,
                        bold: false,
                        italic: true,
                        code: false,
                        link: false,
                    });
                    index = pos + 1;
                    continue;
                }
                plain.push('*');
                index += 1;
            }
            '[' => {
                if let Some(close) = (index + 1..chars.len()).find(|&i| chars[i] == ']') {
                    if close + 1 < chars.len() && chars[close + 1] == '(' {
                        if let Some(paren) = (close + 2..chars.len()).find(|&i| chars[i] == ')') {
                            flush_plain(&mut plain, &mut spans);
                            let text: String = chars[index + 1..close].iter().collect();
                            spans.push(InlineSpan {
                                text,
                                bold: false,
                                italic: false,
                                code: false,
                                link: true,
                            });
                            index = paren + 1;
                            continue;
                        }
                    }
                }
                plain.push('[');
                index += 1;
            }
            '!' if index + 1 < chars.len() && chars[index + 1] == '[' => {
                plain.push('!');
                index += 1;
            }
            ch => {
                plain.push(ch);
                index += 1;
            }
        }
    }
    flush_plain(&mut plain, &mut spans);
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use trel_core::{
        Background, ColorRef, Dimension, GradientStop, NodeState, NodeStyle, Radius, ShadowRef,
        TextAlign as CoreTextAlign,
    };

    fn build_scene(tree: &SemanticTree) -> (crate::layout::LayoutResult, Scene) {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = crate::layout::LayoutEngine::new();
        let layout = engine.layout(tree, &theme, &mut text, Size::new(300.0, 200.0));
        let scene = SceneBuilder::build(tree, &layout, &theme, &mut text, 1.0);
        (layout, scene)
    }

    fn fixed_size_style(width: f32, height: f32) -> NodeStyle {
        NodeStyle::new()
            .with_width(Dimension::px(width))
            .with_height(Dimension::px(height))
    }

    #[test]
    fn parses_simple_shadow() {
        let shadow = parse_shadow("0 1px 2px rgba(0, 0, 0, 0.25)").expect("shadow");
        assert_eq!(shadow.offset_x, 0.0);
        assert_eq!(shadow.offset_y, 1.0);
        assert_eq!(shadow.blur, 2.0);
        assert_eq!(shadow.spread, 0.0);
        assert!((shadow.color.a - 0.25).abs() < 1e-4);
    }

    #[test]
    fn parses_multi_layer_shadow_first_only() {
        let shadow = parse_shadow("0 1px 2px rgba(0, 0, 0, 0.3), 0 16px 40px rgba(0, 0, 0, 0.45)")
            .expect("shadow");
        assert_eq!(shadow.offset_y, 1.0);
        assert_eq!(shadow.blur, 2.0);
        let layers = parse_shadows("0 1px 2px rgba(0, 0, 0, 0.3), 0 16px 40px rgba(0, 0, 0, 0.45)");
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].offset_y, 1.0);
        assert_eq!(layers[1].offset_y, 16.0);
        assert_eq!(layers[1].blur, 40.0);
    }

    #[test]
    fn parses_focus_halo_spread_and_alpha() {
        let layers = parse_shadows("0 0 0 3px rgba(161, 161, 170, 0.5)");
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].spread, 3.0);
        assert_eq!(layers[0].blur, 0.0);
        assert!((layers[0].color.a - 0.5).abs() < 1e-4);
    }

    #[test]
    fn rejects_unsupported_shadow() {
        assert!(parse_shadow("none").is_none());
        assert!(parse_shadow("").is_none());
        assert!(parse_shadow("inset 0 1px 2px rgba(0, 0, 0, 0.3)").is_none());
        assert!(parse_shadow("garbage").is_none());
        assert!(parse_shadows("none").is_empty());
        assert!(parse_shadows("inset 0 1px 2px rgba(0, 0, 0, 0.3)").is_empty());
        // Mixed layers skip unsupported entries and retain valid ones.
        let mixed = parse_shadows("inset 0 1px 2px rgba(0, 0, 0, 0.3), 0 4px 8px #00000040");
        assert_eq!(mixed.len(), 1);
        assert_eq!(mixed[0].offset_y, 4.0);
    }

    #[test]
    fn hex_color_shadow() {
        let shadow = parse_shadow("4px 8px 12px 2px #11223380").expect("shadow");
        assert_eq!(shadow.offset_x, 4.0);
        assert_eq!(shadow.offset_y, 8.0);
        assert_eq!(shadow.blur, 12.0);
        assert_eq!(shadow.spread, 2.0);
        assert!((shadow.color.a - 128.0 / 255.0).abs() < 1e-4);
    }

    #[test]
    fn opacity_inherits_from_ancestors() {
        let child = Node::new("child", Role::Text, "Hello").style(
            NodeStyle::new()
                .background(ColorRef::hex("#ff0000"))
                .with_height(trel_core::Dimension::px(30.0))
                .with_width(trel_core::Dimension::px(80.0)),
        );
        let parent = Node::new("parent", Role::Stack, "Parent")
            .style(NodeStyle::new().opacity(0.5))
            .child(child.clone());
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(parent));
        let (layout, scene) = build_scene(&tree);
        let child_rect = layout.boxes["child"].rect;
        let rect_cmd = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect) if rect.rect == child_rect && rect.fill.is_some() => {
                    Some(rect)
                }
                _ => None,
            })
            .expect("child rect command");
        assert!(
            (rect_cmd.opacity - 0.5).abs() < 1e-6,
            "effective opacity {}",
            rect_cmd.opacity
        );
        let text_cmd = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "Hello" => Some(text),
                _ => None,
            })
            .expect("child text command");
        assert!((text_cmd.opacity - 0.5).abs() < 1e-6);

        let hidden_parent = Node::new("parent", Role::Stack, "Parent")
            .style(NodeStyle::new().opacity(0.0))
            .child(child);
        let hidden_tree =
            SemanticTree::new(Node::new("root", Role::Window, "App").child(hidden_parent));
        let (_, hidden_scene) = build_scene(&hidden_tree);
        assert!(
            !hidden_scene.commands.iter().any(|cmd| matches!(
                cmd,
                SceneCommand::Rect(rect) if rect.rect == child_rect && rect.fill.is_some()
            ) || matches!(cmd, SceneCommand::Text(text) if text.text == "Hello")),
            "opacity 0 ancestor should hide the subtree"
        );
    }

    #[test]
    fn list_children_outside_viewport_are_culled() {
        use trel_core::{ColorRef, Dimension, NodeStyle};
        let make_child = |id: &str, label: &str| {
            Node::new(id, Role::Text, label).style(
                NodeStyle::new()
                    .background(ColorRef::hex("#00ff00"))
                    .with_width(Dimension::px(80.0))
                    .with_height(Dimension::px(60.0)),
            )
        };
        let list = Node::new("list", Role::List, "List")
            .description("max-h=100")
            .style(NodeStyle::new().flex_1(true))
            .children(vec![
                make_child("one", "one"),
                make_child("two", "two"),
                make_child("three", "three"),
            ]);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(list));
        let (layout, scene) = build_scene(&tree);
        let list_rect = layout.boxes["list"].rect;
        assert!(
            (list_rect.height - 100.0).abs() <= 0.75,
            "list height {}",
            list_rect.height
        );
        let third_rect = layout.boxes["three"].rect;
        assert!(
            third_rect.y >= list_rect.bottom(),
            "third child is below viewport"
        );
        let texts: Vec<&str> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                SceneCommand::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"one"));
        assert!(texts.contains(&"two"));
        assert!(!texts.contains(&"three"), "culled texts: {texts:?}");
        assert!(!scene.commands.iter().any(|cmd| matches!(
            cmd,
            SceneCommand::Rect(rect) if rect.rect == third_rect && rect.fill.is_some()
        )));
    }

    #[test]
    fn icon_button_renders_svg_icon_without_inline_text() {
        let button = Node::new("btn", Role::IconButton, "Attach files")
            .value("upload")
            .style(
                NodeStyle::new()
                    .background(trel_core::ColorRef::hex("#eeeeee"))
                    .with_width(trel_core::Dimension::px(32.0))
                    .with_height(trel_core::Dimension::px(32.0)),
            )
            .child(Node::new(
                "btn/tooltip",
                Role::Tooltip,
                "Attach files from your computer",
            ));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(button));
        let (layout, scene) = build_scene(&tree);
        let button_rect = layout.boxes["btn"].rect;
        assert!((button_rect.width - 32.0).abs() <= 0.75);
        assert!((button_rect.height - 32.0).abs() <= 0.75);
        assert!(layout.boxes.contains_key("btn/tooltip"));
        let texts: Vec<&str> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                SceneCommand::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            texts.contains(&"Attach files from your computer"),
            "tooltip bubble label should be painted as an overlay: {texts:?}"
        );
        assert!(
            scene.commands.iter().any(|cmd| matches!(
                cmd,
                SceneCommand::Image(image)
                    if image.rect.center().x > button_rect.x
                        && image.rect.center().x < button_rect.right()
                        && image.rect.center().y > button_rect.y
                        && image.rect.center().y < button_rect.bottom()
            )),
            "icon button should paint an SVG icon image"
        );
    }

    #[test]
    fn per_corner_radii_are_preserved() {
        let node = Node::new("card", Role::Card, "").style(
            fixed_size_style(80.0, 40.0)
                .background(ColorRef::hex("#ff0000"))
                .radius(Radius::Corners {
                    top_left: Some(4.0),
                    top_right: Some(8.0),
                    bottom_right: Some(12.0),
                    bottom_left: None,
                }),
        );
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let card_rect = layout.boxes["card"].rect;
        let cmd = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect) if rect.rect == card_rect && rect.fill.is_some() => {
                    Some(rect)
                }
                _ => None,
            })
            .expect("card fill");
        assert_eq!(
            cmd.radii,
            Radii {
                top_left: 4.0,
                top_right: 8.0,
                bottom_right: 12.0,
                bottom_left: 0.0,
            }
        );
    }

    #[test]
    fn multi_stop_gradient_preserves_sorted_stops() {
        let mut style = fixed_size_style(100.0, 50.0);
        style.background = Some(Background::LinearGradient {
            angle: 45.0,
            stops: vec![
                GradientStop {
                    color: ColorRef::hex("#ff0000"),
                    position: 80.0,
                },
                GradientStop {
                    color: ColorRef::hex("#0000ff"),
                    position: 0.0,
                },
                GradientStop {
                    color: ColorRef::hex("#00ff00"),
                    position: 40.0,
                },
            ],
        });
        let node = Node::new("hero", Role::Stack, "").style(style);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (_, scene) = build_scene(&tree);
        let gradient = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Gradient(gradient) => Some(gradient),
                _ => None,
            })
            .expect("gradient command");
        assert_eq!(gradient.stops.len(), 3);
        assert_eq!(gradient.stops[0].position, 0.0);
        assert_eq!(gradient.stops[1].position, 0.4);
        assert_eq!(gradient.stops[2].position, 0.8);
        let red = Color::from_resolved(trel_theme::ResolvedColor::parse("#ff0000").expect("red"));
        let green =
            Color::from_resolved(trel_theme::ResolvedColor::parse("#00ff00").expect("green"));
        assert_eq!(gradient.stops[0].color.to_rgba8(), blue_rgba());
        assert_eq!(gradient.stops[1].color.to_rgba8(), green.to_rgba8());
        assert_eq!(gradient.stops[2].color.to_rgba8(), red.to_rgba8());
    }

    fn blue_rgba() -> [u8; 4] {
        [0, 0, 255, 255]
    }

    #[test]
    fn single_stop_gradient_becomes_solid_fill() {
        let mut style = fixed_size_style(80.0, 30.0);
        style.background = Some(Background::LinearGradient {
            angle: 0.0,
            stops: vec![GradientStop {
                color: ColorRef::hex("#123456"),
                position: 50.0,
            }],
        });
        let node = Node::new("solid", Role::Stack, "").style(style);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (_, scene) = build_scene(&tree);
        assert!(!scene
            .commands
            .iter()
            .any(|cmd| matches!(cmd, SceneCommand::Gradient(_))));
        assert!(scene.commands.iter().any(|cmd| matches!(
            cmd,
            SceneCommand::Rect(rect)
                if rect.fill.is_some_and(|fill| fill.to_rgba8() == [0x12, 0x34, 0x56, 0xff])
        )));
    }

    #[test]
    fn multi_layer_shadow_emits_one_shadow_command_per_layer() {
        let node = Node::new("panel", Role::Stack, "").style(
            fixed_size_style(120.0, 80.0)
                .background(ColorRef::hex("#ffffff"))
                .shadow(ShadowRef::Elevation(2)),
        );
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let panel_rect = layout.boxes["panel"].rect;
        let shadow_cmds: Vec<&RectCommand> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                SceneCommand::Rect(rect)
                    if rect.rect == panel_rect
                        && rect.shadow.is_some()
                        && rect.fill.is_none()
                        && rect.border.is_none() =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(shadow_cmds.len(), 2, "elevation 2 has two shadow layers");
        assert!(scene.commands.iter().any(|cmd| matches!(
            cmd,
            SceneCommand::Rect(rect)
                if rect.rect == panel_rect && rect.fill.is_some() && rect.shadow.is_none()
        )));
    }

    #[test]
    fn focus_ring_is_emitted_for_focused_button() {
        let node = Node::new("go", Role::Button, "Go").with_state(NodeState {
            focused: true,
            ..NodeState::default()
        });
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let button_rect = layout.boxes["go"].rect;
        let rings: Vec<&RectCommand> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                SceneCommand::Rect(rect)
                    if rect
                        .border
                        .as_ref()
                        .is_some_and(|border| border.width == 2.0)
                        && rect.fill.is_none() =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .collect();
        assert!(
            rings
                .iter()
                .any(|ring| ring.rect == button_rect.inset(-4.0)),
            "outer focus ring at 4px"
        );
        assert!(
            rings
                .iter()
                .any(|ring| ring.rect == button_rect.inset(-2.0)),
            "inner canvas ring at 2px"
        );
        assert!(
            !scene.commands.iter().any(|cmd| matches!(
                cmd,
                SceneCommand::Rect(rect)
                    if rect.rect == button_rect && rect.shadow.is_some()
            )),
            "legacy 3px focus halo shadow must be suppressed for the two-layer ring"
        );
    }

    #[test]
    fn switch_thumb_moves_when_checked() {
        let checked = Node::new("on", Role::Switch, "On").with_state(NodeState {
            checked: Some(true),
            ..NodeState::default()
        });
        let unchecked = Node::new("off", Role::Switch, "Off");
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(checked)
                .child(unchecked),
        );
        let (layout, scene) = build_scene(&tree);
        let thumb = |node_id: &str| -> Rect {
            let node_rect = layout.boxes[node_id].rect;
            scene
                .commands
                .iter()
                .find_map(|cmd| match cmd {
                    SceneCommand::Rect(rect)
                        if rect.rect.width == 18.0
                            && rect.rect.height == 18.0
                            && rect.fill.is_some()
                            && rect.rect.x >= node_rect.x
                            && rect.rect.right() <= node_rect.right()
                            && rect.rect.y >= node_rect.y
                            && rect.rect.bottom() <= node_rect.bottom() =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .expect("switch thumb")
        };
        let on_rect = layout.boxes["on"].rect;
        let off_rect = layout.boxes["off"].rect;
        let on_thumb = thumb("on");
        let off_thumb = thumb("off");
        assert!((on_thumb.x - (on_rect.right() - 20.0)).abs() < 1e-3);
        assert!((off_thumb.x - (off_rect.right() - 38.0)).abs() < 1e-3);
        assert!(on_thumb.x > off_thumb.x);
        let texts: Vec<&str> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                SceneCommand::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"On") && texts.contains(&"Off"));
    }

    #[test]
    fn checkbox_check_icon_is_rendered_when_checked() {
        let node = Node::new("cb", Role::Checkbox, "Accept").with_state(NodeState {
            checked: Some(true),
            ..NodeState::default()
        });
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["cb"].rect;
        let image = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Image(image)
                    if image.rect.center().x > rect.x
                        && image.rect.center().x < rect.right()
                        && image.rect.center().y > rect.y
                        && image.rect.center().y < rect.bottom() =>
                {
                    Some(image)
                }
                _ => None,
            })
            .expect("checkbox check image");
        assert!(image
            .image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0));
        assert!(scene
            .commands
            .iter()
            .any(|cmd| matches!(cmd, SceneCommand::Text(text) if text.text.contains("Accept"))));
    }

    #[test]
    fn radio_dot_is_rendered_when_checked() {
        let node = Node::new("radio", Role::Radio, "One").with_state(NodeState {
            checked: Some(true),
            ..NodeState::default()
        });
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["radio"].rect;
        let dot = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && rect_cmd.rect.width <= 8.0
                        && rect_cmd.rect.height <= 8.0
                        && rect_cmd.rect.width > 4.0
                        && rect_cmd.rect.x >= rect.x
                        && rect_cmd.rect.right() <= rect.x + 20.5 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("radio dot");
        assert!((dot.center().x - (rect.x + 10.0)).abs() < 1e-3);
        assert!((dot.center().y - (rect.y + 10.0)).abs() < 1e-3);
        assert!(scene
            .commands
            .iter()
            .any(|cmd| matches!(cmd, SceneCommand::Text(text) if text.text.contains("One"))));
    }

    #[test]
    fn progress_fill_width_matches_percent_value() {
        let node = Node::new("progress", Role::Progress, "")
            .value("40%")
            .style(fixed_size_style(100.0, 8.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["progress"].rect;
        let fill = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && rect_cmd.rect.width < rect_cmd.rect.width.max(0.0) + 1.0
                        && (rect_cmd.rect.x - rect.x).abs() < 1e-3
                        && rect_cmd.rect.width > 1.0
                        && rect_cmd.rect.width < rect.width - 1.0 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("progress fill");
        assert!(
            (fill.width - 40.0).abs() < 1e-3,
            "fill width {}",
            fill.width
        );
        assert!((fill.height - 6.0).abs() < 1e-3);
        assert!((fill.bottom() - rect.bottom()).abs() < 1e-3);

        let default_node =
            Node::new("progress", Role::Progress, "").style(fixed_size_style(100.0, 20.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(default_node));
        let (_, default_scene) = build_scene(&tree);
        let working = default_scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "working" => Some(text),
                _ => None,
            })
            .expect("indeterminate value label");
        assert_eq!(working.style.text_transform, TextTransform::Uppercase);
        let options = SceneOptions {
            animation_time: 0.65,
            ..SceneOptions::default()
        };
        let (_, moving_scene) = build_scene_with_options(&tree, &options);
        let moving_fill = moving_scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && rect_cmd.rect.y > rect.y + rect.height / 2.0
                        && rect_cmd.rect.width > 1.0
                        && rect_cmd.rect.width <= rect.width * 0.35 + 0.01 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("moving indeterminate fill");
        assert!(moving_fill.x > rect.x);
        assert!(moving_fill.right() <= rect.right() + 0.01);

        let circular = Node::new("ring", Role::Progress, "Storage used")
            .description("circular")
            .value("50")
            .style(fixed_size_style(160.0, 80.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(circular));
        let (layout, scene) = build_scene(&tree);
        let ring_rect = layout.boxes["ring"].rect;
        assert!(texts(&scene).contains(&"50%".to_string()));
        assert!(texts(&scene).contains(&"Storage used".to_string()));
        let ring_fills = scene
            .commands
            .iter()
            .filter(|cmd| {
                matches!(cmd, SceneCommand::Rect(rect_cmd) if rect_cmd.fill.is_some()
                    && rect_cmd.rect.center().y < ring_rect.bottom() - 10.0
                    && rect_cmd.rect.width <= 8.0)
            })
            .count();
        assert!(ring_fills >= 24, "ring segments: {ring_fills}");
    }

    #[test]
    fn avatar_draws_centered_initials() {
        let node = Node::new("avatar", Role::Avatar, "Ada Lovelace");
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["avatar"].rect;
        let text = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "AL" => Some(text),
                _ => None,
            })
            .expect("avatar initials");
        assert_eq!(text.style.text_align, CoreTextAlign::Center);
        assert!((text.rect.center().x - rect.center().x).abs() < 1e-3);
        assert!((text.rect.center().y - rect.center().y).abs() < 1e-3);

        let empty = Node::new("avatar", Role::Avatar, "");
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(empty));
        let (_, empty_scene) = build_scene(&tree);
        assert!(empty_scene
            .commands
            .iter()
            .any(|cmd| matches!(cmd, SceneCommand::Text(text) if text.text == "?")));
    }

    #[test]
    fn card_title_flows_above_children_and_combobox_keeps_label_external() {
        let card = Node::new("card", Role::Card, "Card title")
            .child(Node::new("body", Role::Text, "Card body").style(fixed_size_style(120.0, 20.0)));
        let combo = Node::new("combo", Role::Combobox, "Plan").description("Choose a plan");
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(card)
                .child(combo),
        );
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let card_rect = layout.boxes["card"].rect;
        let body = layout.boxes["body"].rect;
        let title = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Card title" => Some(text),
                _ => None,
            })
            .expect("card title");
        assert!(title.rect.y >= card_rect.y + 24.0);
        assert!(
            body.y >= title.rect.bottom() + 12.0,
            "body flows below title: {body:?} vs {title:?}"
        );
        let all = texts(&scene);
        assert!(all.contains(&"Plan".to_string()), "{all:?}");
        assert!(all.contains(&"Choose a plan".to_string()));
        assert!(
            !all.contains(&"Plan".to_string())
                || !layout.boxes["combo"].rect.contains(title.rect.center()),
            "sanity"
        );
        let combo_rect = layout.boxes["combo"].rect;
        assert!(
            !scene.commands.iter().any(|command| matches!(
                command,
                SceneCommand::Text(text) if text.text == "Plan" && combo_rect.contains(text.rect.center())
            )),
            "empty combobox value must not paint its label inside the control"
        );
    }

    #[test]
    fn unselected_tab_panel_is_hidden() {
        let hidden = Node::new("hidden", Role::TabPanel, "Hidden").child(Node::new(
            "hidden-body",
            Role::Text,
            "Hidden body",
        ));
        let shown = Node::new("shown", Role::TabPanel, "Shown")
            .selected(true)
            .child(Node::new("shown-body", Role::Text, "Shown body"));
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(hidden)
                .child(shown),
        );
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let all = texts(&scene);
        assert!(!all.contains(&"Hidden body".to_string()), "{all:?}");
        assert!(all.contains(&"Shown body".to_string()));
        assert!(!layout.boxes.contains_key("hidden") || layout.boxes["hidden"].rect.is_empty());
    }

    #[test]
    fn combobox_renders_chevron_and_shrinks_text_rect() {
        let node = Node::new("combo", Role::Combobox, "Choose one")
            .value("Option")
            .style(fixed_size_style(200.0, 36.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["combo"].rect;
        let chevron = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Image(image)
                    if image.rect.right() <= rect.right() - 10.0 + 1e-3
                        && image.rect.right() >= rect.right() - 30.0 =>
                {
                    Some(image)
                }
                _ => None,
            })
            .expect("combobox chevron image");
        assert!((chevron.rect.width - 20.0).abs() < 1e-3);
        assert!((chevron.rect.height - 20.0).abs() < 1e-3);
        assert!((chevron.rect.right() - (rect.right() - 12.0)).abs() < 1e-3);
        let text = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "Option" => Some(text),
                _ => None,
            })
            .expect("combobox text");
        assert!(text.rect.right() <= rect.right() - 26.0 + 1e-3);
    }

    #[test]
    fn tab_underline_is_emitted_for_line_tab_list() {
        let tabs = Node::new("tabs", Role::TabList, "").variant("line").child(
            Node::new("tab", Role::Tab, "Overview")
                .with_state(NodeState {
                    selected: true,
                    ..NodeState::default()
                })
                .style(fixed_size_style(100.0, 32.0)),
        );
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(tabs));
        let (layout, scene) = build_scene(&tree);
        let tab_rect = layout.boxes["tab"].rect;
        let indicator = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && (rect_cmd.rect.height - 2.0).abs() < 1e-3
                        && (rect_cmd.rect.width - tab_rect.width).abs() < 1e-3
                        && (rect_cmd.rect.bottom() - tab_rect.bottom()).abs() < 1e-3 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("tab underline indicator");
        assert!((indicator.x - tab_rect.x).abs() < 1e-3);

        // Default TabList tabs use the same underline indicator as the HTML
        // Trel Zinc baseline.
        let default_tabs = Node::new("tabs", Role::TabList, "").child(
            Node::new("tab", Role::Tab, "Overview")
                .with_state(NodeState {
                    selected: true,
                    ..NodeState::default()
                })
                .style(fixed_size_style(100.0, 32.0)),
        );
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(default_tabs));
        let (default_layout, default_scene) = build_scene(&tree);
        let default_rect = default_layout.boxes["tab"].rect;
        let default_indicator = default_scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && (rect_cmd.rect.height - 2.0).abs() < 1e-3
                        && (rect_cmd.rect.width - default_rect.width).abs() < 1e-3
                        && (rect_cmd.rect.bottom() - default_rect.bottom()).abs() < 1e-3 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("default tab underline indicator");
        assert!((default_indicator.x - default_rect.x).abs() < 1e-3);
    }

    #[test]
    fn collapsed_expansion_tile_omits_descendant_commands() {
        let tile = Node::new("tile", Role::ExpansionTile, "Advanced settings")
            .description("Optional configuration")
            .child(Node::new("tile/body", Role::Text, "Hidden body"));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(tile));
        let (_, scene) = build_scene(&tree);
        let texts: Vec<&str> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                SceneCommand::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"Advanced settings"));
        assert!(texts.contains(&"Optional configuration"));
        assert!(!texts.contains(&"Hidden body"));

        let expanded = Node::new("tile", Role::ExpansionTile, "Advanced settings")
            .expanded(true)
            .child(Node::new("tile/body", Role::Text, "Visible body"));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(expanded));
        let (_, scene) = build_scene(&tree);
        assert!(scene.commands.iter().any(|cmd| matches!(
            cmd,
            SceneCommand::Text(text) if text.text == "Visible body"
        )));
    }

    #[test]
    fn progress_draws_label_value_and_six_pixel_bar() {
        let node = Node::new("progress", Role::Progress, "Storage").value("42");
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["progress"].rect;
        let texts: Vec<&str> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                SceneCommand::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&"Storage"));
        assert!(texts.contains(&"42%"));
        let fill = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && (rect_cmd.rect.x - rect.x).abs() < 1e-3
                        && (rect_cmd.rect.height - 6.0).abs() < 1e-3
                        && (rect_cmd.rect.width - rect.width * 0.42).abs() < 1e-2 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("progress fill");
        assert!((fill.bottom() - rect.bottom()).abs() < 1e-3);
    }

    #[test]
    fn list_item_description_renders_on_second_line() {
        let node =
            Node::new("item", Role::ListItem, "Chat workspace shell").description("Streaming · 2m");
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let title = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "Chat workspace shell" => Some(text),
                _ => None,
            })
            .expect("list item title");
        let desc = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "Streaming · 2m" => Some(text),
                _ => None,
            })
            .expect("list item description");
        assert!(
            desc.rect.y >= title.rect.bottom() + 1.0,
            "description should flow beneath title: {title:?} / {desc:?}"
        );
        assert!(
            layout.boxes["item"].rect.height >= title.rect.height + desc.rect.height,
            "layout height should include both text lines"
        );
    }

    #[test]
    fn status_reserves_space_for_leading_mark_and_uses_uppercase_mono() {
        let node = Node::new("status", Role::Status, "All changes saved");
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["status"].rect;
        let text = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "All changes saved" => Some(text),
                _ => None,
            })
            .expect("status text");
        let bullet = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && (rect_cmd.rect.width - 6.0).abs() < 1e-3
                        && (rect_cmd.rect.height - 6.0).abs() < 1e-3 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("status mark");
        assert!(bullet.x >= rect.x);
        assert!(text.rect.x >= bullet.right() + 7.0);
        assert!(text.rect.width > 0.0);
        assert_eq!(text.style.text_transform, TextTransform::Uppercase);
        assert!(text.style.letter_spacing > 0.0);
    }

    #[test]
    fn build_with_overrides_uses_supplied_style() {
        let node = Node::new("override", Role::Stack, "")
            .style(fixed_size_style(60.0, 20.0).background(ColorRef::hex("#00ff00")));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = crate::layout::LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(300.0, 200.0));
        let mut overrides = HashMap::new();
        let mut style = theme.resolve_style(tree.find("override").expect("node"));
        style.background = Some(CompiledBackground::Color(
            ResolvedColor::parse("#ff0000").expect("red"),
        ));
        overrides.insert("override".to_string(), style);
        let scene = SceneBuilder::build_with_overrides(
            &tree,
            &layout,
            &theme,
            &mut text,
            1.0,
            Some(&overrides),
        );
        let rect = layout.boxes["override"].rect;
        let fill = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.rect == rect && rect_cmd.fill.is_some() =>
                {
                    Some(rect_cmd.fill.expect("fill"))
                }
                _ => None,
            })
            .expect("override fill");
        assert_eq!(fill.to_rgba8(), [255, 0, 0, 255]);
    }

    #[test]
    fn spinner_ring_rotates_and_refresh_indicator_paints_label() {
        for (id, role) in [
            ("spinner", Role::Spinner),
            ("refresh", Role::RefreshIndicator),
        ] {
            let node = Node::new(id, role, "Loading");
            let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
            let (layout, scene) = build_scene(&tree);
            let rect = layout.boxes[id].rect;
            let ring_rects = scene
                .commands
                .iter()
                .filter(|cmd| match cmd {
                    SceneCommand::Rect(rect_cmd) => {
                        rect_cmd.fill.is_some()
                            && rect_cmd.rect.x >= rect.x - 1.0
                            && rect_cmd.rect.right() <= rect.right() + 1.0
                            && rect_cmd.rect.y >= rect.y - 1.0
                            && rect_cmd.rect.bottom() <= rect.bottom() + 1.0
                    }
                    _ => false,
                })
                .count();
            assert!(ring_rects >= 20, "{id} should render a ring of marks");
            if role == Role::RefreshIndicator {
                assert!(scene
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd, SceneCommand::Text(text) if text.text == "Loading")));
            } else {
                assert!(!scene
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd, SceneCommand::Text(text) if text.text == "Loading")));
            }
        }
    }

    #[test]
    fn slider_draws_thumb_at_value_percent() {
        let node = Node::new("slider", Role::Slider, "")
            .value("25")
            .style(fixed_size_style(100.0, 47.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["slider"].rect;
        let thumb = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && (rect_cmd.rect.width - 16.0).abs() < 1e-3
                        && (rect_cmd.rect.height - 16.0).abs() < 1e-3 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("slider thumb");
        let expected_center_x = rect.x + 8.0 + (rect.width - 16.0) * 0.25;
        assert!((thumb.center().x - expected_center_x).abs() < 1e-3);
        let control_center_y = rect.bottom() - 10.0;
        assert!((thumb.center().y - control_center_y).abs() < 1e-3);
        let filled = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && (rect_cmd.rect.height - 4.0).abs() < 1e-3
                        && (rect_cmd.rect.x - (rect.x + 8.0)).abs() < 1e-3
                        && rect_cmd.rect.width < rect.width - 17.0 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("filled slider track");
        assert!((filled.width - (rect.width - 16.0) * 0.25).abs() < 1e-3);
    }

    #[test]
    fn badge_dot_shifts_text_and_draws_marker() {
        let node = Node::new("badge", Role::Badge, "New").description("dot:online");
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let (layout, scene) = build_scene(&tree);
        let rect = layout.boxes["badge"].rect;
        let text = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "New" => Some(text),
                _ => None,
            })
            .expect("badge text");
        assert!(text.rect.x > rect.x);
        let dot = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Rect(rect_cmd)
                    if rect_cmd.fill.is_some()
                        && (rect_cmd.rect.width - 6.0).abs() < 1e-3
                        && (rect_cmd.rect.height - 6.0).abs() < 1e-3 =>
                {
                    Some(rect_cmd.rect)
                }
                _ => None,
            })
            .expect("badge dot");
        assert!((dot.center().y - rect.center().y).abs() < 1e-3);
    }

    #[test]
    fn text_alignment_centers_buttons_but_preserves_input_alignment() {
        let button = Node::new("btn", Role::Button, "Click");
        let input = Node::new("input", Role::TextInput, "Name").value("Ada");
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(button)
                .child(input),
        );
        let (_, scene) = build_scene(&tree);
        let button_text = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "Click" => Some(text),
                _ => None,
            })
            .expect("button text");
        assert_eq!(button_text.style.text_align, CoreTextAlign::Center);
        let input_text = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "Ada" => Some(text),
                _ => None,
            })
            .expect("input text");
        assert_eq!(input_text.style.text_align, CoreTextAlign::Start);
    }

    fn build_scene_with_options(
        tree: &SemanticTree,
        options: &SceneOptions,
    ) -> (crate::layout::LayoutResult, Scene) {
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = crate::layout::LayoutEngine::new();
        let layout = engine.layout(tree, &theme, &mut text, Size::new(360.0, 260.0));
        let scene =
            SceneBuilder::build_with_options(tree, &layout, &theme, &mut text, 1.0, None, options);
        (layout, scene)
    }

    fn texts(scene: &Scene) -> Vec<String> {
        scene
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Text(text) => Some(text.text.clone()),
                _ => None,
            })
            .collect()
    }

    fn images_in(scene: &Scene, rect: Rect) -> Vec<&ImageCommand> {
        scene
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Image(image)
                    if image.rect.center().x >= rect.x
                        && image.rect.center().x <= rect.right()
                        && image.rect.center().y >= rect.y
                        && image.rect.center().y <= rect.bottom() =>
                {
                    Some(image)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn modal_overlay_emits_full_viewport_scrim_below_content() {
        let dialog = Node::new("dialog", Role::Dialog, "Confirm changes")
            .action(Action::Close)
            .style(fixed_size_style(240.0, 120.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(dialog));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let dialog_rect = layout.boxes["dialog"].rect;
        let scrim = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(rect)
                    if rect.rect.width == 360.0
                        && rect.rect.height == 260.0
                        && rect.z_index == crate::overlay::z_order(Role::Dialog) as i32 - 1
                        && rect.fill.is_some_and(|fill| fill.a > 0.25) =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .expect("full viewport scrim");
        let dialog_fill_z = scene
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Rect(rect) if rect.rect == dialog_rect && rect.fill.is_some() => {
                    Some(rect.z_index)
                }
                _ => None,
            })
            .max()
            .expect("dialog background");
        assert_eq!(
            scrim.z_index,
            crate::overlay::z_order(Role::Dialog) as i32 - 1
        );
        assert_eq!(dialog_fill_z, crate::overlay::z_order(Role::Dialog) as i32);
        assert!(scrim.fill.expect("scrim color").a > 0.25);
        assert!(
            images_in(&scene, dialog_rect).is_empty(),
            "HTML dialog has no chrome icon"
        );
        assert!(texts(&scene).iter().any(|text| text == "DIALOG"));
    }

    #[test]
    fn dialog_flow_anatomy_separates_header_body_and_footer() {
        let dialog = Node::new("dialog", Role::Dialog, "Confirm changes")
            .action(Action::Close)
            .style(trel_core::NodeStyle::new().with_width(trel_core::Dimension::Px(420.0)))
            .child(Node::new(
                "body",
                Role::Text,
                "Save changes to this workspace?",
            ))
            .child(Node::new("cancel", Role::Button, "Cancel").action(Action::Click))
            .child(
                Node::new("save", Role::Button, "Save")
                    .variant("primary")
                    .action(Action::Click),
            );
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(dialog));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["dialog"].rect;
        approx_rect_width(rect.width, 328.0);
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"DIALOG".to_string()), "{all_texts:?}");
        assert!(all_texts.contains(&"Confirm changes".to_string()));
        assert!(all_texts
            .iter()
            .any(|text| text.starts_with("Save changes")));
        let body = layout.boxes["body"].rect;
        let cancel = layout.boxes["cancel"].rect;
        let save = layout.boxes["save"].rect;
        assert!(body.y >= rect.y + 24.0 + 18.0 + 8.0 + 25.0);
        assert!(cancel.right() <= save.x);
        assert!((save.right() - (rect.right() - 24.0)).abs() <= 0.75);
        assert!((save.bottom() - (rect.bottom() - 24.0)).abs() <= 0.75);
        assert!(body.bottom() <= cancel.y);
        // Buttons use the HTML primary/secondary heuristic.
        let cancel_fill = scene.commands.iter().find_map(|command| match command {
            SceneCommand::Rect(cmd) if cmd.rect == cancel && cmd.fill.is_some() => cmd.fill,
            _ => None,
        });
        let save_fill = scene.commands.iter().find_map(|command| match command {
            SceneCommand::Rect(cmd) if cmd.rect == save && cmd.fill.is_some() => cmd.fill,
            _ => None,
        });
        assert_ne!(cancel_fill, save_fill);
    }

    #[test]
    fn overlay_hidden_expanded_false_is_not_rendered() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(
                    Node::new("sheet", Role::BottomSheet, "Hidden sheet")
                        .expanded(false)
                        .child(Node::new("sheet-body", Role::Text, "Hidden sheet body")),
                )
                .child(
                    Node::new("confirm", Role::ConfirmDialog, "Hidden confirm")
                        .expanded(false)
                        .child(Node::new("confirm-action", Role::Button, "Hidden action")),
                )
                .child(
                    Node::new("menu", Role::PopupMenu, "")
                        .expanded(false)
                        .child(Node::new("menu-item", Role::Button, "Hidden item")),
                )
                .child(
                    Node::new("context", Role::ContextMenu, "")
                        .expanded(false)
                        .child(Node::new("context-item", Role::Button, "Hidden context")),
                ),
        );
        let (_, scene) = build_scene_with_scene_options(&tree);
        let all_texts = texts(&scene);
        for hidden in [
            "Hidden sheet",
            "Hidden sheet body",
            "Hidden confirm",
            "Hidden action",
            "Hidden item",
            "Hidden context",
        ] {
            assert!(
                !all_texts.iter().any(|text| text == hidden),
                "hidden overlay text {hidden:?} rendered: {all_texts:?}"
            );
        }
    }

    #[test]
    fn confirm_dialog_renders_message_and_right_aligned_actions() {
        let confirm = Node::new("confirm", Role::ConfirmDialog, "Delete workspace")
            .description("This action cannot be undone.")
            .style(trel_core::NodeStyle::new().with_width(trel_core::Dimension::Px(360.0)))
            .child(Node::new("cancel", Role::Button, "Cancel").action(Action::Click))
            .child(
                Node::new("delete", Role::Button, "Delete")
                    .variant("destructive")
                    .action(Action::Click),
            );
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(confirm));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["confirm"].rect;
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Delete workspace".to_string()));
        assert!(all_texts.contains(&"This action cannot be undone.".to_string()));
        assert!(images_in(&scene, rect).is_empty(), "no alert icon");
        let cancel = layout.boxes["cancel"].rect;
        let delete = layout.boxes["delete"].rect;
        assert!(cancel.right() <= delete.x);
        assert!((delete.right() - (rect.right() - 24.0)).abs() <= 0.75);
        assert!((delete.bottom() - (rect.bottom() - 24.0)).abs() <= 0.75);
    }

    #[test]
    fn menu_items_and_command_palette_match_html_rows() {
        let menu = Node::new("menu", Role::PopupMenu, "")
            .expanded(true)
            .child(
                Node::new("rename", Role::Button, "Rename")
                    .description("⌘R")
                    .action(Action::Click),
            )
            .child(Node::new("delete", Role::Button, "Delete").action(Action::Click));
        let palette = Node::new("palette", Role::CommandPalette, "Commands")
            .style(trel_core::NodeStyle::new().with_width(trel_core::Dimension::Px(400.0)))
            .child(
                Node::new("theme", Role::Button, "Toggle theme")
                    .description("⌘K")
                    .action(Action::Click),
            );
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(menu)
                .child(palette),
        );
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Rename".to_string()));
        assert!(all_texts.contains(&"⌘R".to_string()));
        assert!(all_texts.contains(&"Type a command…".to_string()));
        assert!(all_texts.contains(&"⌘K".to_string()));
        let menu_rect = layout.boxes["menu"].rect;
        let rename = layout.boxes["rename"].rect;
        assert!((rename.x - (menu_rect.x + 4.0)).abs() <= 0.75);
        assert!(rename.width >= menu_rect.width - 8.5);
        // Menu row text is left aligned, not centered like a regular button.
        let rename_text = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Rename" => Some(text),
                _ => None,
            })
            .expect("rename text");
        assert!(rename_text.rect.x <= rename.x + 10.0);
        // No dark primary fill behind menu rows.
        assert!(!scene.commands.iter().any(|command| match command {
            SceneCommand::Rect(cmd) => {
                cmd.rect == rename
                    && cmd
                        .fill
                        .is_some_and(|fill| fill.to_rgba8() == [0x18, 0x18, 0x1B, 0xFF])
            }
            _ => false,
        }));
    }

    #[test]
    fn popover_and_toast_use_html_content_and_hint() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(
                    Node::new("pop", Role::Popover, "Details")
                        .description("Quick actions")
                        .style(
                            trel_core::NodeStyle::new().with_width(trel_core::Dimension::Px(210.0)),
                        )
                        .child(Node::new("pop-body", Role::Text, "Anchored popover body")),
                )
                .child(Node::new("toast", Role::Toast, "Changes saved")),
        );
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Details".to_string()));
        assert!(all_texts.contains(&"Quick actions".to_string()));
        assert!(all_texts.contains(&"Anchored popover body".to_string()));
        assert!(all_texts.contains(&"Changes saved".to_string()));
        assert!(all_texts.contains(&"click to dismiss".to_string()));
        let pop = layout.boxes["pop"].rect;
        let body = layout.boxes["pop-body"].rect;
        assert!(body.y >= pop.y + 4.0 + 19.5 + 8.0 + 19.0);
        let toast = layout.boxes["toast"].rect;
        assert!(toast.width > 0.0 && toast.bottom() <= 260.0);
    }

    fn approx_rect_width(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 0.75,
            "expected width {expected}, got {actual}"
        );
    }

    fn build_scene_with_scene_options(tree: &SemanticTree) -> (crate::layout::LayoutResult, Scene) {
        build_scene_with_options(tree, &SceneOptions::default())
    }

    #[test]
    fn tooltip_bubble_and_arrow_are_rendered_at_overlay_z() {
        let tooltip = Node::new("tip", Role::Tooltip, "Help")
            .value("More info")
            .description("bottom")
            .style(fixed_size_style(180.0, 60.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(tooltip));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["tip"].rect;
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Help".to_string()));
        assert!(all_texts.contains(&"More info".to_string()));
        assert!(scene.commands.iter().any(|command| matches!(
            command,
            SceneCommand::Rect(cmd)
                if cmd.rect == rect
                    && cmd.fill.is_some()
                    && cmd.z_index == crate::overlay::z_order(Role::Tooltip) as i32
        )));
        assert!(scene
            .commands
            .iter()
            .filter(|command| matches!(command, SceneCommand::Text(_)))
            .all(|command| command.z_index() >= 100));
        // Arrow rect sits along the bottom edge of the bubble.
        assert!(scene.commands.iter().any(|command| matches!(
            command,
            SceneCommand::Rect(cmd)
                if (cmd.rect.bottom() - rect.bottom()).abs() < 1.0
                    && cmd.rect.width < rect.width / 2.0
                    && cmd.fill.is_some()
        )));
    }

    #[test]
    fn calendar_emits_cells_selected_day_and_month_header() {
        let calendar = Node::new("cal", Role::Calendar, "Due date")
            .value("2027-01-15")
            .style(fixed_size_style(320.0, 240.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(calendar));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["cal"].rect;
        let all_texts = texts(&scene);
        assert!(
            all_texts.contains(&"January 2027".to_string()),
            "{all_texts:?}"
        );
        assert!(all_texts.contains(&"Mo".to_string()));
        assert!(all_texts.contains(&"15".to_string()));
        let cell_rects = scene
            .commands
            .iter()
            .filter(|command| match command {
                SceneCommand::Rect(cmd) => {
                    cmd.rect.x >= rect.x
                        && cmd.rect.right() <= rect.right() + 1.0
                        && cmd.rect.y >= rect.y
                        && cmd.rect.bottom() <= rect.bottom() + 1.0
                        && cmd.rect.width < rect.width / 3.0
                }
                _ => false,
            })
            .count();
        assert_eq!(cell_rects, 1, "only the selected day paints a cell rect");
        assert!(images_in(&scene, rect).len() >= 2, "prev/next chevrons");
        assert!(!all_texts.iter().any(|text| text.contains("Due date")));
    }

    #[test]
    fn rating_emits_star_icons_for_max() {
        let rating = Node::new("rating", Role::Rating, "Rating")
            .value("3/5")
            .style(fixed_size_style(150.0, 28.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(rating));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["rating"].rect;
        let images = images_in(&scene, rect);
        assert_eq!(images.len(), 5);
        assert!(!texts(&scene).iter().any(|text| text == "Rating"));

        let custom = Node::new("rating", Role::Rating, "")
            .value("4")
            .description("max=3")
            .style(fixed_size_style(150.0, 28.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(custom));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["rating"].rect;
        assert_eq!(images_in(&scene, rect).len(), 3);
    }

    #[test]
    fn otp_input_renders_single_mono_field_with_label() {
        let otp = Node::new("otp", Role::OtpInput, "Code")
            .value("123456")
            .description("length=6")
            .style(fixed_size_style(260.0, 36.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(otp));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["otp"].rect;
        let boxes = scene
            .commands
            .iter()
            .filter(|command| match command {
                SceneCommand::Rect(cmd) => {
                    cmd.border.is_some()
                        && cmd.rect.x >= rect.x
                        && cmd.rect.right() <= rect.right() + 1.0
                        && cmd.rect.height <= rect.height + 1.0
                        && cmd.rect.width < rect.width / 3.0
                }
                _ => false,
            })
            .count();
        assert_eq!(boxes, 0, "OTP uses a single input, not segmented boxes");
        let text = scene
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                SceneCommand::Text(text) if text.text == "123456" => Some(text),
                _ => None,
            })
            .expect("otp value text");
        assert!((text.style.size - 13.0).abs() < 1e-3);
        assert!(text.style.letter_spacing > 4.0);
        assert!(texts(&scene).contains(&"Code".to_string()));
    }

    #[test]
    fn multi_select_and_tag_input_match_html_layout() {
        let multi = Node::new("multi", Role::MultiSelect, "Tags")
            .description("Choose tags")
            .expanded(false)
            .child(Node::new("a", Role::Checkbox, "Alpha").checked(true))
            .child(Node::new("b", Role::Checkbox, "Beta").checked(true))
            .child(Node::new("c", Role::Checkbox, "Gamma"))
            .style(fixed_size_style(240.0, 36.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(multi));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["multi"].rect;
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Tags".to_string()), "{all_texts:?}");
        assert!(all_texts.contains(&"Choose tags".to_string()));
        assert!(
            all_texts.contains(&"Alpha, Beta".to_string()),
            "{all_texts:?}"
        );
        assert!(
            !all_texts.contains(&"Gamma".to_string()),
            "hidden options not painted"
        );
        assert_eq!(images_in(&scene, rect).len(), 1, "trigger chevron");

        let list = Node::new("list", Role::MultiSelect, "Tags")
            .description("Choose tags")
            .child(Node::new("a", Role::Checkbox, "Alpha").checked(true))
            .child(Node::new("b", Role::Checkbox, "Beta"))
            .style(fixed_size_style(240.0, 120.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(list));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let list_rect = layout.boxes["list"].rect;
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Tags".to_string()));
        assert!(all_texts.contains(&"Choose tags".to_string()));
        assert!(all_texts.contains(&"Alpha".to_string()), "{all_texts:?}");
        assert!(all_texts.contains(&"Beta".to_string()));
        assert_eq!(
            images_in(&scene, list_rect).len(),
            1,
            "list mode has checkbox check icon but no chevron"
        );

        let empty =
            Node::new("empty", Role::MultiSelect, "Tags").style(fixed_size_style(240.0, 60.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(empty));
        let (_, scene) = build_scene_with_scene_options(&tree);
        assert!(texts(&scene).contains(&"No options".to_string()));

        let tag_input = Node::new("tags", Role::TagInput, "Keywords")
            .description("Add tags")
            .value("one,two")
            .action(Action::SetText)
            .style(fixed_size_style(240.0, 36.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(tag_input));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["tags"].rect;
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"one".to_string()));
        assert!(all_texts.contains(&"two".to_string()));
        assert!(all_texts.contains(&"Add tags".to_string()));
        assert_eq!(images_in(&scene, rect).len(), 2, "remove x icons");
        assert!(all_texts.iter().any(|text| text == "Keywords"));
    }

    #[test]
    fn upload_draws_dashed_border_icon_and_label() {
        let upload = Node::new("upload", Role::Upload, "Drop files here")
            .description("PNG or JPG")
            .style(fixed_size_style(240.0, 120.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(upload));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["upload"].rect;
        let dashes = scene
            .commands
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    SceneCommand::Rect(cmd)
                        if cmd.fill.is_some()
                            && (cmd.rect.width <= 4.0 || cmd.rect.height <= 4.0)
                            && cmd.rect.x >= rect.x - 1.0
                            && cmd.rect.right() <= rect.right() + 1.0
                            && cmd.rect.y >= rect.y - 1.0
                            && cmd.rect.bottom() <= rect.bottom() + 1.0
                )
            })
            .count();
        assert!(dashes >= 12, "dashed border segments: {dashes}");
        assert!(!images_in(&scene, rect).is_empty(), "upload icon");
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Drop files here".to_string()));
        assert!(all_texts.contains(&"PNG or JPG".to_string()));
    }

    #[test]
    fn statistic_renders_title_value_and_trend_color() {
        let statistic = Node::new("stat", Role::Statistic, "Revenue")
            .value("$12.4k")
            .description("+8.2%")
            .style(fixed_size_style(200.0, 90.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(statistic));
        let (_, scene) = build_scene_with_scene_options(&tree);
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Revenue".to_string()));
        assert!(all_texts.contains(&"$12.4k".to_string()));
        assert!(all_texts.contains(&"+8.2%".to_string()));
        let value_text = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "$12.4k" => Some(text),
                _ => None,
            })
            .expect("statistic value");
        let title_text = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Revenue" => Some(text),
                _ => None,
            })
            .expect("statistic title");
        assert!(value_text.style.size > title_text.style.size);
        let trend = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "+8.2%" => Some(text.style.color),
                _ => None,
            })
            .expect("trend");
        let success = WgpuTheme::light()
            .token_color_or("--status-success-solid", Color::new(0.13, 0.64, 0.30, 1.0));
        assert_eq!(trend.to_rgba8(), success.to_rgba8());
    }

    #[test]
    fn timeline_draws_line_and_dots_for_children() {
        let timeline = Node::new("timeline", Role::Timeline, "Activity")
            .style(fixed_size_style(240.0, 160.0))
            .children(vec![
                Node::new("a", Role::ListItem, "Created").style(fixed_size_style(200.0, 36.0)),
                Node::new("b", Role::ListItem, "Updated").style(fixed_size_style(200.0, 36.0)),
            ]);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(timeline));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["timeline"].rect;
        let line = scene.commands.iter().any(|command| {
            matches!(
                command,
                SceneCommand::Rect(cmd)
                    if (cmd.rect.width - 2.0).abs() < 0.1
                        && (cmd.rect.height - (rect.height - 8.0)).abs() < 1.0
                        && cmd.fill.is_some()
            )
        });
        assert!(line, "timeline vertical line");
        let dots = scene
            .commands
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    SceneCommand::Rect(cmd)
                        if (cmd.rect.width - 8.0).abs() < 0.1
                            && (cmd.rect.height - 8.0).abs() < 0.1
                )
            })
            .count();
        assert_eq!(dots, 2);
    }

    #[test]
    fn carousel_renders_only_active_child_with_controls() {
        let carousel = Node::new("carousel", Role::Carousel, "Gallery")
            .value("1")
            .style(fixed_size_style(300.0, 160.0))
            .children(vec![
                Node::new("a", Role::Text, "Slide A").style(fixed_size_style(240.0, 80.0)),
                Node::new("b", Role::Text, "Slide B").style(fixed_size_style(240.0, 80.0)),
                Node::new("c", Role::Text, "Slide C").style(fixed_size_style(240.0, 80.0)),
            ]);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(carousel));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["carousel"].rect;
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Slide B".to_string()), "{all_texts:?}");
        assert!(!all_texts.contains(&"Slide A".to_string()));
        assert!(!all_texts.contains(&"Slide C".to_string()));
        assert!(images_in(&scene, rect).len() >= 2, "prev/next controls");
        let dots = scene
            .commands
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    SceneCommand::Rect(cmd)
                        if (cmd.rect.width - 6.0).abs() < 0.1
                            && (cmd.rect.height - 6.0).abs() < 0.1
                )
            })
            .count();
        assert!(dots >= 3);
    }

    #[test]
    fn breadcrumb_draws_separators_and_dims_links() {
        let breadcrumb = Node::new("crumb", Role::Breadcrumb, "")
            .style(fixed_size_style(300.0, 28.0))
            .children(vec![
                Node::new("home", Role::Text, "Home"),
                Node::new("docs", Role::Text, "Docs"),
                Node::new("page", Role::Text, "Page"),
            ]);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(breadcrumb));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["crumb"].rect;
        assert!(images_in(&scene, rect).is_empty(), "slash separators only");
        assert_eq!(all_texts_slash(&scene), 2, "two breadcrumb slashes");
        let home = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Home" => Some(&text.style),
                _ => None,
            })
            .expect("home text");
        let page = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Page" => Some(&text.style),
                _ => None,
            })
            .expect("page text");
        assert_ne!(home.color.to_rgba8(), page.color.to_rgba8());
        assert_eq!(home.size, 12.5);
        assert_eq!(home.weight, 400);
        assert_eq!(page.weight, 500);
    }

    fn all_texts_slash(scene: &Scene) -> usize {
        scene
            .commands
            .iter()
            .filter(|command| matches!(command, SceneCommand::Text(text) if text.text == "/"))
            .count()
    }

    #[test]
    fn pagination_without_children_generates_page_buttons() {
        let pagination = Node::new("pager", Role::Pagination, "")
            .value("2,5")
            .style(fixed_size_style(260.0, 34.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(pagination));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["pager"].rect;
        let all_texts = texts(&scene);
        for label in ["1", "2", "3", "4", "5"] {
            assert!(all_texts.contains(&label.to_string()), "{all_texts:?}");
        }
        assert!(images_in(&scene, rect).len() >= 2, "prev/next chevrons");
        let current = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "2" => Some(&text.style),
                _ => None,
            })
            .expect("current page");
        assert_eq!(current.weight, 400);
    }

    #[test]
    fn stepper_draws_vertical_markers_numbers_and_titles() {
        let stepper = Node::new("steps", Role::Stepper, "")
            .style(trel_core::NodeStyle::new().with_width(trel_core::Dimension::Px(320.0)))
            .children(vec![
                Node::new("s1", Role::ListItem, "Account"),
                Node::new("s2", Role::ListItem, "Profile").selected(true),
                Node::new("s3", Role::ListItem, "Done"),
            ]);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(stepper));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["steps"].rect;
        approx_rect_height(rect.height, 96.0);
        let markers = scene
            .commands
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    SceneCommand::Rect(cmd)
                        if (cmd.rect.width - 24.0).abs() < 0.1
                            && (cmd.rect.height - 24.0).abs() < 0.1
                )
            })
            .count();
        assert_eq!(markers, 3, "three circular markers");
        assert_eq!(images_in(&scene, rect).len(), 1, "done step check icon");
        let all = texts(&scene);
        assert!(all.contains(&"Account".to_string()), "{all:?}");
        assert!(all.contains(&"Profile".to_string()));
        assert!(all.contains(&"Done".to_string()));
        assert!(all.contains(&"2".to_string()));
        assert!(all.contains(&"3".to_string()));
    }

    fn approx_rect_height(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 0.75,
            "expected height {expected}, got {actual}"
        );
    }

    #[test]
    fn tree_view_draws_expand_chevrons_for_nested_rows() {
        let tree_view = Node::new("tree", Role::TreeView, "")
            .style(fixed_size_style(260.0, 140.0))
            .child(
                Node::new("folder", Role::ListItem, "src")
                    .expanded(true)
                    .style(fixed_size_style(200.0, 30.0))
                    .child(
                        Node::new("file", Role::ListItem, "main.rs")
                            .style(fixed_size_style(180.0, 30.0)),
                    ),
            );
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(tree_view));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["tree"].rect;
        assert_eq!(images_in(&scene, rect).len(), 1);
    }

    #[test]
    fn heatmap_draws_cells_from_csv_and_cols() {
        let heatmap = Node::new("heat", Role::Heatmap, "")
            .value("0,1,2,3,4,5")
            .description("cols=3")
            .style(fixed_size_style(210.0, 80.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(heatmap));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["heat"].rect;
        let cells = scene
            .commands
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    SceneCommand::Rect(cmd)
                        if cmd.fill.is_some()
                            && cmd.rect.width < rect.width - 10.0
                            && cmd.rect.height < rect.height / 2.0
                            && cmd.rect.x >= rect.x
                            && cmd.rect.right() <= rect.right() + 1.0
                            && cmd.rect.y >= rect.y
                            && cmd.rect.bottom() <= rect.bottom() + 1.0
                )
            })
            .count();
        assert_eq!(cells, 6);

        let empty = Node::new("heat", Role::Heatmap, "").style(fixed_size_style(210.0, 80.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(empty));
        let (_, scene) = build_scene_with_scene_options(&tree);
        assert!(scene.commands.iter().any(|command| matches!(
            command,
            SceneCommand::Rect(cmd) if cmd.fill.is_some()
        )));
    }

    #[test]
    fn chart_renders_bars_lines_pies_paths_and_legend() {
        let bar = Node::new("chart", Role::Chart, "Sales")
            .value("3,5,2")
            .description("bar labels=Q1,Q2,Q3")
            .style(fixed_size_style(260.0, 160.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(bar));
        let (_, scene) = build_scene_with_scene_options(&tree);
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Sales".to_string()));
        assert!(all_texts.contains(&"Q1".to_string()));
        assert!(all_texts.contains(&"Q3".to_string()));
        let bars = scene
            .commands
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    SceneCommand::Rect(cmd)
                        if cmd.fill.is_some()
                            && cmd.rect.height > 4.0
                            && cmd.rect.width < 60.0
                            && cmd.rect.width > 4.0
                )
            })
            .count();
        assert!(bars >= 3, "bars: {bars}");

        for kind in ["line", "area", "pie", "donut"] {
            let chart = Node::new("chart", Role::Chart, "")
                .value("1,4,2,5")
                .description(kind)
                .style(fixed_size_style(260.0, 160.0));
            let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(chart));
            let (_, scene) = build_scene_with_scene_options(&tree);
            assert!(
                scene
                    .commands
                    .iter()
                    .any(|command| matches!(command, SceneCommand::Path(_))),
                "{kind} chart should emit a Path command"
            );
        }

        let fallback = Node::new("chart", Role::Chart, "").style(fixed_size_style(260.0, 160.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(fallback));
        let (_, scene) = build_scene_with_scene_options(&tree);
        assert!(scene
            .commands
            .iter()
            .any(|command| matches!(command, SceneCommand::Path(_))));
    }

    #[test]
    fn code_viewer_renders_gutter_numbers_and_highlights() {
        let code = Node::new("code", Role::CodeViewer, "Example")
            .value("let x = 42; // note\nfn main() {}\n")
            .description("lang=rust")
            .style(fixed_size_style(300.0, 100.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(code));
        let (_, scene) = build_scene_with_scene_options(&tree);
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"1".to_string()));
        assert!(all_texts.contains(&"2".to_string()));
        assert!(all_texts.iter().any(|text| text.contains("let")));
        assert!(all_texts.iter().any(|text| text.contains("// note")));
        assert!(!all_texts.contains(&"Example".to_string()));

        let diff = Node::new("diff", Role::CodeViewer, "")
            .value("-old line\n+new line\n context")
            .description("diff lang=rust")
            .style(fixed_size_style(300.0, 100.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(diff));
        let (_, scene) = build_scene_with_scene_options(&tree);
        let all_texts = texts(&scene);
        assert!(all_texts.iter().any(|text| text.contains("old line")));
        assert!(all_texts.iter().any(|text| text.contains("new line")));
        assert!(all_texts.contains(&"+".to_string()));
        assert!(all_texts.contains(&"-".to_string()));
        let diff_backgrounds = scene
            .commands
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    SceneCommand::Rect(cmd)
                        if cmd.fill.is_some()
                            && (cmd.rect.height - 19.0).abs() < 0.1
                            && cmd.rect.width > 200.0
                )
            })
            .count();
        assert!(
            diff_backgrounds >= 2,
            "diff line backgrounds: {diff_backgrounds}"
        );
    }

    #[test]
    fn rich_text_renders_headings_lists_quotes_and_code_blocks() {
        let source = "# Title\n\nHello **bold** and `code`\n\n- first\n1. second\n\n> quoted\n\n---\n\n```rust\nfn main() {}\n```\n\n[Link](https://example.com)";
        let rich = Node::new("rich", Role::RichText, "")
            .value(source)
            .style(fixed_size_style(320.0, 280.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(rich));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["rich"].rect;
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Title".to_string()));
        assert!(all_texts.iter().any(|text| text.contains("Hello")));
        assert!(all_texts.contains(&"•".to_string()));
        assert!(all_texts.contains(&"1.".to_string()));
        assert!(all_texts.iter().any(|text| text.contains("quoted")));
        assert!(all_texts.iter().any(|text| text.contains("fn main")));
        assert!(all_texts.contains(&"Link".to_string()));
        let title = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Title" => Some(text.style.size),
                _ => None,
            })
            .expect("heading");
        let body = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text.contains("Hello") => Some(text.style.size),
                _ => None,
            })
            .expect("body span");
        assert!(title > body);
        let code_bg = scene.commands.iter().any(|command| {
            matches!(
                command,
                SceneCommand::Rect(cmd)
                    if cmd.fill.is_some()
                        && cmd.rect.width > rect.width * 0.8
                        && cmd.rect.height >= 28.0
            )
        });
        assert!(code_bg, "code block background");
        let link = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Link" => Some(&text.style),
                _ => None,
            })
            .expect("link");
        assert!(link.underline);
    }

    #[test]
    fn image_placeholder_and_safe_local_loading() {
        let placeholder = Node::new("img", Role::Image, "Logo")
            .value("http://example.com/logo.png")
            .style(fixed_size_style(120.0, 80.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(placeholder));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["img"].rect;
        assert!(texts(&scene).contains(&"Logo".to_string()));
        assert!(!images_in(&scene, rect).is_empty(), "placeholder icon");

        let dir = std::env::temp_dir().join(format!(
            "trel-wgpu-scene-image-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let assets = dir.join("assets");
        std::fs::create_dir_all(&assets).expect("temp assets");
        let png = crate::paint::RgbaImage::new(4, 2, [255, 0, 0, 255].repeat(8));
        std::fs::write(assets.join("logo.png"), png.encode_png().expect("encode")).expect("write");

        let image = Node::new("img", Role::Image, "Logo")
            .value("logo.png")
            .description("contain")
            .style(fixed_size_style(120.0, 80.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(image));
        let options = SceneOptions {
            allow_local_images: true,
            asset_root: Some(assets.clone()),
            animation_time: 0.0,
            overlay_offsets: Default::default(),
            focus_visible: true,
            calendar_focus: Default::default(),
        };
        let (layout, scene) = build_scene_with_options(&tree, &options);
        let rect = layout.boxes["img"].rect;
        assert!(scene.commands.iter().any(|command| match command {
            SceneCommand::Image(image) => {
                image.rect.x >= rect.x - 0.5
                    && image.rect.right() <= rect.right() + 0.5
                    && image.rect.y >= rect.y - 0.5
                    && image.rect.bottom() <= rect.bottom() + 0.5
                    && image.rect.width > 60.0
            }
            _ => false,
        }));

        let blocked = Node::new("img", Role::Image, "Logo")
            .value("../secret.png")
            .style(fixed_size_style(120.0, 80.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(blocked));
        let (_, scene) = build_scene_with_options(&tree, &options);
        assert!(texts(&scene).contains(&"Logo".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scrollbar_draws_thumb_from_ratio_and_offset() {
        let vertical = Node::new("bar", Role::Scrollbar, "Scroll")
            .value("0.5")
            .description("offset=50")
            .style(fixed_size_style(12.0, 100.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(vertical));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["bar"].rect;
        let thumb = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(cmd)
                    if cmd.fill.is_some()
                        && (cmd.rect.height - 50.0).abs() < 0.1
                        && (cmd.rect.width - 12.0).abs() < 0.1 =>
                {
                    Some(cmd.rect)
                }
                _ => None,
            })
            .expect("scrollbar thumb");
        assert!((thumb.y - (rect.y + 25.0)).abs() < 0.5);
        assert!(texts(&scene).is_empty());
    }

    #[test]
    fn map_webview_video_canvas_placeholders_are_safe() {
        let build = |node: Node| {
            let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
            build_scene_with_scene_options(&tree)
        };

        let (layout, scene) = build(
            Node::new("map", Role::Map, "Office")
                .value("37.77,-122.42")
                .style(fixed_size_style(240.0, 160.0)),
        );
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Office".to_string()));
        assert!(all_texts.contains(&"37.77,-122.42".to_string()));
        assert!(!images_in(&scene, layout.boxes["map"].rect).is_empty());
        assert!(scene
            .commands
            .iter()
            .any(|command| matches!(command, SceneCommand::Path(_))));

        let (layout, scene) = build(
            Node::new("web", Role::WebView, "Docs")
                .value("https://example.com")
                .style(fixed_size_style(240.0, 140.0)),
        );
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"WebView placeholder".to_string()));
        assert!(all_texts.contains(&"Docs".to_string()));
        assert!(!all_texts.contains(&"https://example.com".to_string()));
        assert!(!images_in(&scene, layout.boxes["web"].rect).is_empty());

        let (layout, scene) = build(
            Node::new("video", Role::Video, "Demo")
                .value("01:20")
                .style(fixed_size_style(240.0, 140.0)),
        );
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Demo".to_string()));
        assert!(all_texts.contains(&"01:20".to_string()));
        assert!(!images_in(&scene, layout.boxes["video"].rect).is_empty());

        let (layout, scene) =
            build(Node::new("canvas", Role::Canvas, "Art").style(fixed_size_style(200.0, 120.0)));
        let canvas_rect = layout.boxes["canvas"].rect;
        assert!(scene.commands.iter().any(|command| match command {
            SceneCommand::Path(path) => {
                path.rect.x >= canvas_rect.x
                    && path.rect.right() <= canvas_rect.right() + 1.0
                    && path.stroke.is_some()
            }
            _ => false,
        }));
    }

    #[test]
    fn pickers_form_field_and_masked_input_draw_custom_content() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(
                    Node::new("date", Role::DatePicker, "Due")
                        .value("2027-01-15")
                        .style(fixed_size_style(200.0, 36.0)),
                )
                .child(
                    Node::new("time", Role::TimePicker, "At")
                        .value("09:30")
                        .style(fixed_size_style(160.0, 36.0)),
                )
                .child(
                    Node::new("color", Role::ColorPicker, "Accent")
                        .value("#ff0000")
                        .style(fixed_size_style(180.0, 36.0)),
                )
                .child(
                    Node::new("field", Role::FormField, "Email")
                        .required(true)
                        .invalid(Some("Required".to_string()))
                        .style(fixed_size_style(240.0, 80.0)),
                )
                .child(
                    Node::new("masked", Role::MaskedInput, "Card")
                        .value("12345678")
                        .description("mask=XXXX-XXXX")
                        .style(fixed_size_style(200.0, 36.0)),
                ),
        );
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let date_rect = layout.boxes["date"].rect;
        let time_rect = layout.boxes["time"].rect;
        let color_rect = layout.boxes["color"].rect;
        assert!(
            images_in(&scene, date_rect).len() >= 2,
            "calendar + chevron(s)"
        );
        assert!(
            images_in(&scene, time_rect).len() >= 2,
            "clock + chevron(s)"
        );
        assert!(scene.commands.iter().any(|command| matches!(
            command,
            SceneCommand::Rect(cmd)
                if cmd.rect.x >= color_rect.x
                    && cmd.rect.right() <= color_rect.right()
                    && cmd.fill.is_some_and(|fill| fill.to_rgba8() == [255, 0, 0, 255])
        )));
        let all_texts = texts(&scene);
        assert!(all_texts.iter().any(|text| text.contains("Email")));
        assert!(all_texts.contains(&"Required".to_string()));
        assert!(all_texts.contains(&"1234-5678".to_string()));
    }

    #[test]
    fn scene_options_default_disallows_local_images_and_build_delegates() {
        let options = SceneOptions::default();
        assert!(!options.allow_local_images);
        assert!(options.asset_root.is_none());
        let node = Node::new("box", Role::Card, "Card").style(fixed_size_style(80.0, 40.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(node));
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = crate::layout::LayoutEngine::new();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(360.0, 260.0));
        let via_build = SceneBuilder::build(&tree, &layout, &theme, &mut text, 1.0);
        let via_options = SceneBuilder::build_with_options(
            &tree,
            &layout,
            &theme,
            &mut text,
            1.0,
            None,
            &SceneOptions::default(),
        );
        assert_eq!(via_build.commands.len(), via_options.commands.len());
    }

    #[test]
    fn loading_overlay_renders_inline_panel_spinner_and_text() {
        let overlay = Node::new("loading", Role::LoadingOverlay, "Loading data")
            .description("Fetching records")
            .style(fixed_size_style(320.0, 200.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(overlay));
        let (layout, scene) = build_scene_with_scene_options(&tree);
        let rect = layout.boxes["loading"].rect;
        let all_texts = texts(&scene);
        assert!(all_texts.contains(&"Loading data".to_string()));
        assert!(all_texts.contains(&"Fetching records".to_string()));
        assert!(scene.commands.iter().any(|command| matches!(
            command,
            SceneCommand::Rect(cmd)
                if cmd.rect == rect && cmd.fill.is_some() && cmd.border.is_some() && cmd.shadow.is_none()
        )));
        assert!(!scene.commands.iter().any(|command| matches!(
            command,
            SceneCommand::Rect(cmd)
                if cmd.rect.width == 360.0
                    && cmd.rect.height == 260.0
                    && cmd.z_index > 0
                    && cmd.fill.is_some()
        )));
        let spinner_dots = scene
            .commands
            .iter()
            .filter(|command| match command {
                SceneCommand::Rect(cmd) => {
                    cmd.rect.width <= 4.0
                        && cmd.rect.center().x >= rect.x
                        && cmd.rect.center().x <= rect.right()
                }
                _ => false,
            })
            .count();
        assert!(spinner_dots >= 20, "spinner ring dots: {spinner_dots}");
    }

    #[test]
    fn overlay_descendants_inherit_overlay_z_above_scrim_and_surface() {
        let dialog = Node::new("dialog", Role::Dialog, "Confirm")
            .style(fixed_size_style(220.0, 120.0))
            .child(Node::new("body", Role::Text, "Dialog body"));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(dialog));
        let (_, scene) = build_scene_with_scene_options(&tree);
        let scrim_z = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Rect(rect)
                    if (rect.rect.width - 360.0).abs() < 0.5
                        && (rect.rect.height - 260.0).abs() < 0.5
                        && rect.fill.is_some_and(|fill| fill.a > 0.2 && fill.a < 0.9) =>
                {
                    Some(rect.z_index)
                }
                _ => None,
            })
            .expect("dialog scrim");
        let body_z = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Dialog body" => Some(text.z_index),
                _ => None,
            })
            .expect("dialog child text");
        assert_eq!(scrim_z, crate::overlay::z_order(Role::Dialog) as i32 - 1);
        assert_eq!(body_z, crate::overlay::z_order(Role::Dialog) as i32);
        assert!(body_z > scrim_z, "dialog child paints above scrim/surface");
    }

    #[test]
    fn nested_popover_child_inside_dialog_stacks_above_dialog() {
        let popover = Node::new("pop", Role::Popover, "Popover")
            .style(fixed_size_style(160.0, 80.0))
            .child(Node::new("pop-text", Role::Text, "Popover body"));
        let dialog = Node::new("dialog", Role::Dialog, "Confirm")
            .style(fixed_size_style(220.0, 120.0))
            .child(popover);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(dialog));
        let (_, scene) = build_scene_with_scene_options(&tree);
        let dialog_z = crate::overlay::z_order(Role::Dialog) as i32;
        let popover_text_z = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Popover body" => Some(text.z_index),
                _ => None,
            })
            .expect("popover text");
        assert_eq!(popover_text_z, dialog_z + 1);
        assert!(popover_text_z > dialog_z);
    }

    #[test]
    fn style_z_index_orders_sibling_commands() {
        let low = Node::new("low", Role::Text, "Low").style(NodeStyle::new().z_index(5));
        let high = Node::new("high", Role::Text, "High").style(NodeStyle::new().z_index(40));
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(low)
                .child(high),
        );
        let (_, scene) = build_scene_with_scene_options(&tree);
        let low_z = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Low" => Some(text.z_index),
                _ => None,
            })
            .expect("low text");
        let high_z = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "High" => Some(text.z_index),
                _ => None,
            })
            .expect("high text");
        assert_eq!(low_z, 5);
        assert_eq!(high_z, 40);
    }

    #[test]
    fn toast_and_loading_overlay_children_inherit_overlay_z() {
        let toast = Node::new("toast", Role::Toast, "Saved")
            .style(fixed_size_style(220.0, 70.0))
            .child(Node::new("toast-text", Role::Text, "Toast child"));
        let loading = Node::new("loading", Role::LoadingOverlay, "Loading")
            .description("Fetching")
            .style(fixed_size_style(220.0, 140.0))
            .child(Node::new("loading-text", Role::Text, "Loading child"));
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(toast)
                .child(loading),
        );
        let (_, scene) = build_scene_with_scene_options(&tree);
        let toast_z = crate::overlay::z_order(Role::Toast) as i32;
        let loading_z = crate::overlay::z_order(Role::LoadingOverlay) as i32;
        let toast_child_z = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Toast child" => Some(text.z_index),
                _ => None,
            })
            .expect("toast child");
        let loading_child_z = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Loading child" => Some(text.z_index),
                _ => None,
            })
            .expect("loading child");
        assert_eq!(toast_child_z, toast_z);
        assert_eq!(loading_child_z, loading_z);
    }

    #[test]
    fn scrolled_virtual_list_tooltip_paints_at_positive_viewport_coordinates() {
        let mut rows: Vec<Node> = (0..40)
            .map(|index| {
                let row = Node::new(
                    format!("row{index}"),
                    Role::ListItem,
                    format!("Row {index}"),
                );
                if index == 25 {
                    row.child(
                        Node::new("tip", Role::Tooltip, "Tip")
                            .value("Helpful")
                            .style(fixed_size_style(140.0, 40.0)),
                    )
                } else {
                    row
                }
            })
            .collect();
        rows.truncate(40);
        let list = Node::new("list", Role::List, "Rows")
            .description("virtual max-h=320 item-h=36")
            .children(rows);
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(list));
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut offsets = std::collections::HashMap::new();
        offsets.insert("list".to_string(), Point::new(0.0, 900.0));
        let mut engine = crate::layout::LayoutEngine::new();
        let layout =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(300.0, 400.0), &offsets);
        let tip_rect = layout.boxes["tip"].rect;
        assert!(
            tip_rect.y >= 0.0 && tip_rect.bottom() <= 400.0,
            "tooltip should be placed next to the painted row, got {tip_rect:?}"
        );
        let scene = SceneBuilder::build(&tree, &layout, &theme, &mut text, 1.0);
        let text_rect = scene
            .commands
            .iter()
            .find_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Tip" || text.text == "Helpful" => {
                    Some(text.rect)
                }
                _ => None,
            })
            .expect("tooltip text");
        assert!(
            text_rect.y >= -1.0 && text_rect.bottom() <= 401.0,
            "tooltip text should paint in viewport coords, got {text_rect:?}"
        );
    }

    #[test]
    fn code_viewer_scrolls_visible_lines_using_layout_offset() {
        let source: String = (0..100)
            .map(|_| "some code line")
            .collect::<Vec<_>>()
            .join("\n");
        let code = Node::new("code", Role::CodeViewer, "")
            .value(source)
            .style(fixed_size_style(300.0, 100.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(code));
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = crate::layout::LayoutEngine::new();
        let initial_layout = engine.layout(&tree, &theme, &mut text, Size::new(320.0, 200.0));
        let initial = SceneBuilder::build(&tree, &initial_layout, &theme, &mut text, 1.0);
        let initial_texts: Vec<String> = initial
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Text(text) => Some(text.text.clone()),
                _ => None,
            })
            .collect();
        assert!(initial_texts.contains(&"1".to_string()));
        assert!(!initial_texts.contains(&"20".to_string()));

        let mut offsets = std::collections::HashMap::new();
        offsets.insert("code".to_string(), Point::new(0.0, 150.0));
        let scrolled_layout =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(320.0, 200.0), &offsets);
        assert_eq!(scrolled_layout.boxes["code"].scroll_offset.y, 150.0);
        let scrolled = SceneBuilder::build(&tree, &scrolled_layout, &theme, &mut text, 1.0);
        let scrolled_texts: Vec<String> = scrolled
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Text(text) => Some(text.text.clone()),
                _ => None,
            })
            .collect();
        assert!(
            scrolled_texts.contains(&"8".to_string()),
            "{scrolled_texts:?}"
        );
        assert!(!scrolled_texts.contains(&"1".to_string()));
    }

    #[test]
    fn rich_text_scrolls_content_using_layout_offset() {
        let source: String = (1..=30)
            .map(|index| format!("Paragraph {index} has enough words to wrap across lines."))
            .collect::<Vec<_>>()
            .join("\n\n");
        let rich = Node::new("rich", Role::RichText, "")
            .value(source)
            .style(fixed_size_style(300.0, 100.0));
        let tree = SemanticTree::new(Node::new("root", Role::Window, "App").child(rich));
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = crate::layout::LayoutEngine::new();
        let initial_layout = engine.layout(&tree, &theme, &mut text, Size::new(320.0, 200.0));
        let initial = SceneBuilder::build(&tree, &initial_layout, &theme, &mut text, 1.0);
        let initial_min_y = initial
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Paragraph" => Some(text.rect.y),
                _ => None,
            })
            .fold(f32::INFINITY, f32::min);

        let mut offsets = std::collections::HashMap::new();
        offsets.insert("rich".to_string(), Point::new(0.0, 300.0));
        let scrolled_layout =
            engine.layout_with_scroll(&tree, &theme, &mut text, Size::new(320.0, 200.0), &offsets);
        assert!(scrolled_layout.boxes["rich"].scroll_offset.y > 250.0);
        let scrolled = SceneBuilder::build(&tree, &scrolled_layout, &theme, &mut text, 1.0);
        let scrolled_min_y = scrolled
            .commands
            .iter()
            .filter_map(|command| match command {
                SceneCommand::Text(text) if text.text == "Paragraph" => Some(text.rect.y),
                _ => None,
            })
            .fold(f32::INFINITY, f32::min);
        let delta = initial_min_y - scrolled_min_y;
        assert!(
            delta > 250.0,
            "rich text should move up with scroll: initial {initial_min_y}, scrolled {scrolled_min_y}"
        );
        let rect = scrolled_layout.boxes["rich"].rect;
        assert!(scrolled.commands.iter().any(|command| matches!(
            command,
            SceneCommand::Text(text)
                if text.text == "Paragraph"
                    && text.clip.is_some_and(|clip| clip.y >= rect.y - 0.5 && clip.bottom() <= rect.bottom() + 0.5)
        )));
    }

    #[test]
    fn calendar_and_rating_draw_roving_focus_rings() {
        let state = trel_core::NodeState {
            focused: true,
            ..trel_core::NodeState::default()
        };
        let calendar = Node::new("cal", Role::Calendar, "Calendar")
            .value("2027-01-15")
            .action(Action::SetValue)
            .with_state(state.clone());
        let rating = Node::new("rating", Role::Rating, "Rating")
            .description("max=5")
            .value("4")
            .action(Action::SetValue)
            .with_state(state);
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "App")
                .child(calendar)
                .child(rating),
        );
        let mut options = SceneOptions::default();
        options.calendar_focus.insert("cal".into(), (2027, 1, 20));
        let (layout, scene) = build_scene_with_options(&tree, &options);
        let cal_rect = layout.boxes["cal"].rect;
        let cal_node = tree.find("cal").expect("cal");
        let cal_layout = crate::geometry::calendar_layout(cal_node, cal_rect);
        let day20 = cal_layout
            .days
            .iter()
            .find(|day| day.day == 20)
            .expect("day 20")
            .rect;
        let rating_node = tree.find("rating").expect("rating");
        let star4 = crate::geometry::rating_layout(rating_node, layout.boxes["rating"].rect)[3];
        let has_ring = |target: Rect| {
            let outer = target.inset(-4.0);
            let inner = target.inset(-2.0);
            let mut outer_found = false;
            let mut inner_found = false;
            for command in &scene.commands {
                if let SceneCommand::Rect(rect) = command {
                    if rect
                        .border
                        .as_ref()
                        .is_some_and(|border| border.width == 2.0)
                        && rect.fill.is_none()
                    {
                        outer_found |= rect.rect == outer;
                        inner_found |= rect.rect == inner;
                    }
                }
            }
            outer_found && inner_found
        };
        assert!(has_ring(day20), "calendar focused day ring");
        assert!(has_ring(star4), "rating focused star ring");
    }
}
