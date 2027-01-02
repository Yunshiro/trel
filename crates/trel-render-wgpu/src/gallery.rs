//! Interactive 94-role gallery application state and semantic tree builder.
//!
//! The gallery showcases every [`Role::ALL`] entry: non-overlay roles render
//! inline cards from deterministic samples, overlay roles are opened on demand
//! (Tooltip is demonstrated inline on its trigger card), and the shell uses the
//! real Trel layout primitives (AppBar, NavigationDrawer, Toolbar, TabList,
//! TabPanel, Scroll, Grid, cards). Category tabs/sidebar, search filtering,
//! sample state toggles, overlay open/close and small sample edits are handled
//! by [`GalleryState::apply_action`] and drive the live window through
//! [`crate::platform::run_dynamic`].

use std::collections::{HashMap, HashSet};

use trel_core::{
    Action, Align, Border, ColorRef, Dimension, Edges, FontSize, LineHeight, Node, NodeStyle, Role,
    SemanticTree, TextStyle,
};

use crate::paint::RgbaImage;
use crate::platform::{run_dynamic, PlatformError};
use crate::renderer::NativeRenderer;
use crate::role_matrix::{role_parity, RoleWave};
use crate::snapshot::role_sample_node;
use crate::theme::ColorScheme;
use crate::types::Size;
use crate::RenderOptions;

fn token(name: &str) -> ColorRef {
    ColorRef::token(name)
}

/// Gallery filter category.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GalleryCategory {
    #[default]
    All,
    Core,
    Overlay,
    Form,
    Data,
    Placeholder,
}

impl GalleryCategory {
    pub const ALL: [GalleryCategory; 6] = [
        GalleryCategory::All,
        GalleryCategory::Core,
        GalleryCategory::Overlay,
        GalleryCategory::Form,
        GalleryCategory::Data,
        GalleryCategory::Placeholder,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            GalleryCategory::All => "all",
            GalleryCategory::Core => "core",
            GalleryCategory::Overlay => "overlay",
            GalleryCategory::Form => "form",
            GalleryCategory::Data => "data",
            GalleryCategory::Placeholder => "placeholder",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            GalleryCategory::All => "All roles",
            GalleryCategory::Core => "Core",
            GalleryCategory::Overlay => "Overlay",
            GalleryCategory::Form => "Form",
            GalleryCategory::Data => "Data",
            GalleryCategory::Placeholder => "Media & placeholders",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.key().eq_ignore_ascii_case(raw))
    }

    pub fn wave(self) -> Option<RoleWave> {
        match self {
            GalleryCategory::All => None,
            GalleryCategory::Core => Some(RoleWave::Core),
            GalleryCategory::Overlay => Some(RoleWave::Overlay),
            GalleryCategory::Form => Some(RoleWave::Form),
            GalleryCategory::Data => Some(RoleWave::Data),
            GalleryCategory::Placeholder => Some(RoleWave::Placeholder),
        }
    }

    pub fn matches(self, role: Role) -> bool {
        self.wave()
            .is_none_or(|wave| role_parity(role).wave == wave)
    }
}

/// Mutable gallery state rebound into a new semantic tree after actions.
const GALLERY_PAGE_SIZE: usize = 6;

#[derive(Clone, Debug, Default)]
pub struct GalleryState {
    pub category: GalleryCategory,
    pub search: String,
    pub page: usize,
    pub open_overlay: Option<Role>,
    values: HashMap<String, String>,
    checked: HashMap<String, bool>,
    selected: HashMap<String, bool>,
}

impl GalleryState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_category(&mut self, category: GalleryCategory) {
        self.category = category;
        self.page = 0;
        self.open_overlay = None;
    }

    pub fn set_search(&mut self, search: impl Into<String>) {
        self.search = search.into();
        self.page = 0;
    }

    pub fn set_page(&mut self, page: usize) {
        self.page = page;
    }

    pub fn page_count(&self) -> usize {
        self.visible_roles()
            .len()
            .div_ceil(GALLERY_PAGE_SIZE)
            .max(1)
    }

    pub fn open_overlay(&mut self, role: Option<Role>) {
        self.open_overlay = role;
    }

    /// Roles visible under the current category + search filter.
    pub fn visible_roles(&self) -> Vec<Role> {
        let query = self.search.trim().to_ascii_lowercase();
        Role::ALL
            .iter()
            .copied()
            .filter(|role| self.category.matches(*role))
            .filter(|role| {
                if query.is_empty() {
                    return true;
                }
                let parity = role_parity(*role);
                role.as_str().to_ascii_lowercase().contains(&query)
                    || parity.notes.to_ascii_lowercase().contains(&query)
                    || parity.wave.as_str().to_ascii_lowercase().contains(&query)
            })
            .collect()
    }

    /// Sets a sample node value override (used by inputs/calendar/rating/etc.).
    pub fn set_value(&mut self, node_id: impl Into<String>, value: impl Into<String>) {
        self.values.insert(node_id.into(), value.into());
    }

    pub fn set_checked(&mut self, node_id: impl Into<String>, checked: bool) {
        self.checked.insert(node_id.into(), checked);
    }

    pub fn set_selected(&mut self, node_id: impl Into<String>, selected: bool) {
        self.selected.insert(node_id.into(), selected);
    }

    /// Applies one semantic action. Returns true when the tree should rebuild.
    pub fn apply_action(&mut self, event: &crate::ActionEvent) -> bool {
        let id = event.node_id.as_str();
        if (event.action == Action::Close || id.contains("/close"))
            && (self.open_overlay.is_some() || id.starts_with("gallery/overlay"))
        {
            self.open_overlay = None;
            return true;
        }
        if id == "gallery/search" {
            if matches!(event.action, Action::SetText | Action::SetValue) {
                self.search = event.arg.clone().unwrap_or_default();
                self.page = 0;
                return true;
            }
            return false;
        }
        if id == "gallery/clear-search" && event.action == Action::Click {
            self.search.clear();
            self.page = 0;
            return true;
        }
        if let Some(key) = id.strip_prefix("gallery/category/") {
            if let Some(category) = GalleryCategory::parse(key) {
                self.set_category(category);
                return true;
            }
        }
        if let Some(key) = id.strip_prefix("gallery/tab/") {
            if let Some(category) = GalleryCategory::parse(key) {
                self.set_category(category);
                return true;
            }
        }
        if let Some(name) = id.strip_prefix("gallery/open/") {
            if let Some(role) = Role::parse(name) {
                if self.open_overlay == Some(role) {
                    self.open_overlay = None;
                } else {
                    self.open_overlay = Some(role);
                }
                return true;
            }
        }
        if id == "gallery/page-prev" && event.action == Action::Click {
            self.page = self.page.saturating_sub(1);
            return true;
        }
        if id == "gallery/page-next" && event.action == Action::Click {
            if self.page + 1 < self.page_count() {
                self.page += 1;
                return true;
            }
            return false;
        }
        if id.starts_with("gallery/overlay") {
            return false;
        }
        if id.starts_with("gallery/sample/") {
            match event.action {
                Action::SetText | Action::SetValue => {
                    if let Some(arg) = event.arg.as_ref() {
                        self.values.insert(id.to_string(), arg.clone());
                        return true;
                    }
                }
                Action::Click | Action::Press | Action::Select => {
                    if id.starts_with("gallery/sample/checkbox")
                        || id.starts_with("gallery/sample/switch")
                        || id.starts_with("gallery/sample/radio")
                    {
                        let role_name = id
                            .strip_prefix("gallery/sample/")
                            .unwrap_or_default()
                            .split('/')
                            .next()
                            .unwrap_or_default();
                        let checked = *self.checked.get(id).unwrap_or(&false);
                        self.checked.insert(id.to_string(), !checked);
                        let _ = role_name;
                        return true;
                    }
                    if id.starts_with("gallery/sample/tag") || id.starts_with("gallery/sample/chip")
                    {
                        let selected = *self.selected.get(id).unwrap_or(&false);
                        self.selected.insert(id.to_string(), !selected);
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    /// Builds the complete interactive gallery semantic tree.
    pub fn tree(&self) -> SemanticTree {
        let visible = self.visible_roles();
        let total = visible.len();
        let pages = total.div_ceil(GALLERY_PAGE_SIZE).max(1);
        let page = self.page.min(pages.saturating_sub(1));
        let start = page.saturating_mul(GALLERY_PAGE_SIZE);
        let end = (start + GALLERY_PAGE_SIZE).min(total);
        let page_roles = if start < end {
            &visible[start..end]
        } else {
            &[][..]
        };
        let cards: Vec<Node> = page_roles
            .iter()
            .map(|role| self.role_card(*role))
            .collect();

        let nav_items: Vec<Node> = GalleryCategory::ALL
            .iter()
            .map(|category| {
                let count = Role::ALL
                    .iter()
                    .filter(|role| category.matches(**role))
                    .count();
                Node::new(
                    format!("gallery/category/{}", category.key()),
                    Role::ListItem,
                    category.label(),
                )
                .description(format!("{count} roles"))
                .selected(*category == self.category)
                .action(Action::Click)
                .style(
                    NodeStyle::new()
                        .background(if *category == self.category {
                            token("surface.selected")
                        } else {
                            token("surface.canvas").with_alpha(0.0)
                        })
                        .border(clear_border())
                        .padding(Edges::xy(Dimension::px(10.0), Dimension::px(7.0)))
                        .gap(Dimension::Px(2.0))
                        .with_width(Dimension::Percent(100.0)),
                )
            })
            .collect();

        let tabs: Vec<Node> = GalleryCategory::ALL
            .iter()
            .map(|category| {
                Node::new(
                    format!("gallery/tab/{}", category.key()),
                    Role::Tab,
                    category.label(),
                )
                .selected(*category == self.category)
                .action(Action::Click)
            })
            .collect();

        let nav = Node::new("gallery/nav", Role::NavigationDrawer, "Categories")
            .style(
                plain_box()
                    .background(token("sidebar.bg"))
                    .foreground(token("sidebar.fg"))
                    .border(Border::all(1.0, token("sidebar.border")))
                    .padding(Edges::all(Dimension::px(14.0)))
                    .gap(Dimension::px(8.0))
                    .with_width(Dimension::px(224.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .children(vec![
                text_node(
                    "gallery/nav/brand",
                    "TREL / 94",
                    "sm",
                    600,
                    "sidebar.fg",
                ),
                text_node(
                    "gallery/nav/subtitle",
                    "Native wgpu component gallery",
                    "xs",
                    400,
                    "sidebar.fg",
                ),
                Node::new("gallery/nav/sep", Role::Separator, ""),
                Node::new("gallery/nav/items", Role::List, "Gallery categories")
                    .style(NodeStyle::new().gap(Dimension::px(2.0)).with_width(Dimension::Percent(100.0)))
                    .children(nav_items),
                Node::new("gallery/nav/sep2", Role::Separator, ""),
                text_node(
                    "gallery/nav/hint",
                    "Search by role name or note. Click category rows/tabs to filter. Open overlays from their cards; press Escape or click the scrim to dismiss.",
                    "xs",
                    400,
                    "text.secondary",
                ),
                Node::new("gallery/nav/spacer", Role::Spacer, ""),
                Node::new("gallery/nav/status", Role::Status, "94 roles · native wgpu")
                    .style(NodeStyle::new().foreground(token("text.tertiary"))),
            ]);

        let toolbar_controls = Node::new("gallery/toolbar/controls", Role::Row, "")
            .style(
                plain_box()
                    .gap(Dimension::px(10.0))
                    .with_height(Dimension::px(36.0))
                    .align(Align::Center),
            )
            .children(vec![
                Node::new(
                    "gallery/toolbar/status",
                    Role::Status,
                    format!(
                        "Showing {}-{} of {total} · page {}/{}",
                        if total == 0 { 0 } else { start + 1 },
                        end,
                        page + 1,
                        pages
                    ),
                )
                .style(NodeStyle::new().foreground(token("text.secondary"))),
                Node::new("gallery/page-prev", Role::Button, "Prev")
                    .variant("outline")
                    .description("small")
                    .action(Action::Click)
                    .enabled(page > 0),
                Node::new("gallery/page-next", Role::Button, "Next")
                    .variant("outline")
                    .description("small")
                    .action(Action::Click)
                    .enabled(page + 1 < pages),
                if self.open_overlay.is_some() {
                    Node::new(
                        "gallery/toolbar/overlay-status",
                        Role::Status,
                        "Overlay open · Esc to close",
                    )
                    .style(NodeStyle::new().foreground(token("text.accent")))
                } else {
                    Node::new(
                        "gallery/toolbar/overlay-status",
                        Role::Status,
                        "Click bold cards for overlays",
                    )
                    .style(NodeStyle::new().foreground(token("text.tertiary")))
                },
                Node::new("gallery/toolbar/refresh", Role::RefreshIndicator, "Live"),
            ]);
        let toolbar = Node::new("gallery/toolbar", Role::Toolbar, "Gallery toolbar")
            .style(
                plain_box()
                    .background(token("surface.raised"))
                    .border(Border::all(1.0, token("border.default")))
                    .radius(10.0)
                    .padding(Edges::all(Dimension::px(10.0)))
                    .gap(Dimension::px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::End),
            )
            .children(vec![
                Node::new("gallery/search", Role::Search, "Search roles")
                    .description("Filter by role name, category or note")
                    .value(self.search.clone())
                    .action(Action::SetText)
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::px(320.0))
                            .min_width(Dimension::px(180.0)),
                    ),
                Node::new("gallery/toolbar/spacer", Role::Spacer, ""),
                toolbar_controls,
            ]);

        let grid = if cards.is_empty() {
            Node::new("gallery/empty", Role::Empty, "No matching roles")
                .description(format!("No roles match \"{}\"", self.search))
                .style(
                    plain_box()
                        .background(token("surface.subtle"))
                        .border(Border::all(1.0, token("border.default")))
                        .radius(10.0)
                        .padding(Edges::all(Dimension::px(24.0)))
                        .gap(Dimension::px(10.0))
                        .with_width(Dimension::Percent(100.0))
                        .align(Align::Center),
                )
                .children(vec![
                    text_node(
                        "gallery/empty/title",
                        "No roles match your filter",
                        "base",
                        600,
                        "text.primary",
                    ),
                    Node::new("gallery/clear-search", Role::Button, "Clear search")
                        .variant("outline")
                        .action(Action::Click),
                ])
        } else {
            Node::new("gallery/grid", Role::Grid, "Role cards")
                .description("cols=3 gap=12")
                .style(NodeStyle::new().with_width(Dimension::Percent(100.0)))
                .children(cards)
        };

        let scroll = Node::new("gallery/scroll", Role::Scroll, "Role gallery")
            .style(
                plain_box()
                    .background(token("surface.canvas").with_alpha(0.0))
                    .padding(Edges::all(Dimension::px(2.0)))
                    .gap(Dimension::px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .flex_1(true)
                    .min_width(Dimension::px(0.0))
                    .min_height(Dimension::px(0.0)),
            )
            .child(grid);

        let panel = Node::new("gallery/panel", Role::TabPanel, "Component gallery panel")
            .selected(true)
            .style(
                plain_box()
                    .background(token("surface.canvas").with_alpha(0.0))
                    .gap(Dimension::px(8.0))
                    .with_width(Dimension::Percent(100.0))
                    .flex_1(true)
                    .min_width(Dimension::px(0.0))
                    .min_height(Dimension::px(0.0)),
            )
            .child(scroll);

        let main = Node::new("gallery/main", Role::Stack, "Gallery main")
            .style(
                plain_box()
                    .background(token("surface.canvas"))
                    .padding(Edges::all(Dimension::px(16.0)))
                    .gap(Dimension::px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0))
                    .flex_1(true)
                    .min_width(Dimension::px(0.0))
                    .min_height(Dimension::px(0.0)),
            )
            .children(vec![
                Node::new("gallery/header", Role::Row, "")
                    .style(
                        plain_box()
                            .background(token("surface.canvas").with_alpha(0.0))
                            .gap(Dimension::px(10.0))
                            .with_width(Dimension::Percent(100.0))
                            .align(Align::Center),
                    )
                    .children(vec![
                        Node::new("gallery/title", Role::Heading, "Component Gallery")
                            .style(
                                NodeStyle::new()
                                    .foreground(token("text.primary"))
                                    .text(TextStyle {
                                        font_size: Some(FontSize::Scale("xl".into())),
                                        font_weight: Some(600),
                                        line_height: Some(LineHeight::Multiple(1.2)),
                                        ..TextStyle::default()
                                    }),
                            ),
                        text_node(
                            "gallery/subtitle",
                            "94 semantic roles · live native wgpu rendering",
                            "sm",
                            400,
                            "text.secondary",
                        ),
                        Node::new("gallery/header/spacer", Role::Spacer, ""),
                        Node::new("gallery/header/badge", Role::Badge, "Agent Native"),
                        Node::new("gallery/header/avatar", Role::Avatar, "Ada Lovelace")
                            .description("sm online"),
                    ]),
                toolbar,
                Node::new("gallery/tabs", Role::TabList, "Categories").children(tabs),
                panel,
                Node::new("gallery/footer", Role::Row, "")
                    .style(
                        plain_box()
                            .background(token("surface.canvas").with_alpha(0.0))
                            .gap(Dimension::px(8.0))
                            .with_width(Dimension::Percent(100.0))
                            .align(Align::Center),
                    )
                    .children(vec![
                        text_node(
                            "gallery/footer/hint",
                            "Every card uses the same semantic tree · Click cards for overlays · Type to filter",
                            "xs",
                            400,
                            "text.tertiary",
                        ),
                        Node::new("gallery/footer/spacer", Role::Spacer, ""),
                        Node::new("gallery/footer/status", Role::Status, "wgpu · Taffy · cosmic-text · AccessKit"),
                    ]),
            ]);

        let body = Node::new("gallery/body", Role::Row, "Gallery body")
            .style(
                plain_box()
                    .background(token("surface.canvas").with_alpha(0.0))
                    .gap(Dimension::px(0.0))
                    .with_width(Dimension::Percent(100.0))
                    .flex_1(true)
                    .min_width(Dimension::px(0.0))
                    .min_height(Dimension::px(0.0))
                    .align(Align::Stretch),
            )
            .child(nav)
            .child(main);

        let mut scaffold = Node::new("gallery/scaffold", Role::Scaffold, "Trel Gallery")
            .style(
                plain_box()
                    .background(token("surface.canvas"))
                    .border(clear_border())
                    .gap(Dimension::px(0.0))
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(
                Node::new("gallery/appbar", Role::AppBar, "Trel 94 · Native Gallery")
                    .style(
                        NodeStyle::new()
                            .background(token("surface.raised"))
                            .foreground(token("text.primary"))
                            .border(Border::all(1.0, token("border.default")))
                            .padding(Edges::xy(Dimension::px(16.0), Dimension::px(10.0)))
                            .gap(Dimension::px(10.0))
                            .with_width(Dimension::Percent(100.0))
                            .align(Align::Center),
                    )
                    .children(vec![
                        text_node(
                            "gallery/appbar/brand",
                            "Trel Gallery",
                            "base",
                            600,
                            "text.primary",
                        ),
                        Node::new("gallery/appbar/badge", Role::Badge, "94 roles"),
                        Node::new("gallery/appbar/spacer", Role::Spacer, ""),
                        Node::new("gallery/appbar/status", Role::Status, "All systems nominal"),
                        Node::new("gallery/appbar/icon", Role::IconButton, "Settings")
                            .value("settings")
                            .variant("ghost")
                            .action(Action::Click),
                        Node::new("gallery/appbar/avatar", Role::Avatar, "Ada Lovelace"),
                    ]),
            )
            .child(body);

        if let Some(role) = self.open_overlay {
            scaffold = scaffold.child(self.overlay_node(role));
        }

        let window = Node::new("gallery/window", Role::Window, "Trel 94 · Native Gallery")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(scaffold);
        SemanticTree::new(window)
    }

    fn role_card(&self, role: Role) -> Node {
        let parity = role_parity(role);
        let card_id = format!("gallery/card/{}", role.as_str());
        let mut children = vec![
            Node::new(format!("{card_id}/header"), Role::Row, "")
                .style(
                    plain_box()
                        .background(token("surface.raised").with_alpha(0.0))
                        .gap(Dimension::px(6.0))
                        .with_width(Dimension::Percent(100.0))
                        .align(Align::Center),
                )
                .children(vec![
                    Node::new(format!("{card_id}/title"), Role::Heading, role.as_str()).style(
                        NodeStyle::new()
                            .foreground(token("text.primary"))
                            .text(TextStyle {
                                font_size: Some(FontSize::Scale("base".into())),
                                font_weight: Some(600),
                                line_height: Some(LineHeight::Multiple(1.25)),
                                ..TextStyle::default()
                            }),
                    ),
                    Node::new(format!("{card_id}/wave"), Role::Badge, parity.wave.as_str()),
                    Node::new(format!("{card_id}/spacer"), Role::Spacer, ""),
                    Node::new(
                        format!("{card_id}/status"),
                        Role::Status,
                        if parity.status == crate::RoleStatus::Placeholder {
                            "placeholder"
                        } else {
                            "implemented"
                        },
                    ),
                ]),
            text_node(
                &format!("{card_id}/note"),
                parity.notes,
                "xs",
                400,
                "text.secondary",
            ),
        ];

        if role == Role::Tooltip {
            let mut tooltip = rewrite_sample(
                role_sample_node(Role::Tooltip),
                &format!("gallery/sample/{}", role.as_str()),
            );
            apply_overrides(&mut tooltip, self);
            let trigger = Node::new("gallery/tooltip-trigger", Role::Button, "Hover or focus me")
                .variant("outline")
                .action(Action::Click)
                .child(tooltip);
            children.push(
                Node::new(format!("{card_id}/sample"), Role::Stack, "")
                    .style(
                        plain_box()
                            .background(token("surface.subtle"))
                            .border(Border::all(1.0, token("border.hairline")))
                            .radius(8.0)
                            .padding(Edges::all(Dimension::px(10.0)))
                            .gap(Dimension::px(6.0))
                            .with_width(Dimension::Percent(100.0))
                            .max_height(Dimension::px(150.0))
                            .overflow(trel_core::Overflow::Hidden),
                    )
                    .child(trigger),
            );
        } else if crate::overlay::is_overlay_role(role) {
            children.push(
                Node::new(
                    format!("gallery/open/{}", role.as_str()),
                    Role::Button,
                    if self.open_overlay == Some(role) {
                        format!("Close {}", role.as_str())
                    } else {
                        format!("Open {}", role.as_str())
                    },
                )
                .variant("default")
                .action(Action::Click)
                .style(NodeStyle::new().with_width(Dimension::Percent(100.0))),
            );
            children.push(text_node(
                &format!("{card_id}/overlay-hint"),
                "Overlay role: opens at viewport level with scrim/focus routing.",
                "xs",
                400,
                "text.tertiary",
            ));
        } else {
            let mut sample = rewrite_sample(
                role_sample_node(role),
                &format!("gallery/sample/{}", role.as_str()),
            );
            apply_overrides(&mut sample, self);
            children.push(
                Node::new(format!("{card_id}/sample"), Role::Stack, "")
                    .style(
                        plain_box()
                            .background(token("surface.subtle"))
                            .border(Border::all(1.0, token("border.hairline")))
                            .radius(8.0)
                            .padding(Edges::all(Dimension::px(10.0)))
                            .gap(Dimension::px(6.0))
                            .with_width(Dimension::Percent(100.0))
                            .min_height(Dimension::px(72.0))
                            .max_height(Dimension::px(220.0))
                            .overflow(trel_core::Overflow::Hidden),
                    )
                    .child(sample),
            );
        }

        Node::new(card_id, Role::Stack, "")
            .style(
                plain_box()
                    .background(token("surface.raised"))
                    .foreground(token("text.primary"))
                    .border(Border::all(1.0, token("border.default")))
                    .radius(12.0)
                    .padding(Edges::all(Dimension::px(12.0)))
                    .gap(Dimension::px(8.0))
                    .min_width(Dimension::px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(children)
    }

    fn overlay_node(&self, role: Role) -> Node {
        let prefix = format!("gallery/overlay/{}", role.as_str());
        let mut node = rewrite_sample(role_sample_node(role), &prefix);
        if !node.actions.contains(&Action::Close) {
            node.actions.push(Action::Close);
        }
        let close = Node::new(format!("{prefix}/close"), Role::Button, "Close")
            .variant("outline")
            .action(Action::Close);
        node.children.push(close);
        apply_overrides(&mut node, self);
        node
    }
}

/// Collects every `Role` appearing in a tree (including nested samples).
pub fn roles_in_tree(tree: &SemanticTree) -> HashSet<Role> {
    tree.root
        .flatten()
        .into_iter()
        .map(|(node, _)| node.role)
        .collect()
}

/// Renders the initial gallery screen offscreen (useful for previews/tests).
pub fn render_gallery_image(
    scheme: ColorScheme,
    size: Size,
    scale: f32,
) -> Result<RgbaImage, crate::PaintError> {
    let tree = GalleryState::new().tree();
    let mut renderer = NativeRenderer::new(tree, &trel_theme::Theme::zinc(), scheme, scale);
    renderer.render_to_image(size, scale)
}

/// Runs the interactive gallery native window.
pub fn run_gallery() -> Result<(), PlatformError> {
    let mut state = GalleryState::new();
    let tree = state.tree();
    let options = RenderOptions {
        title: "Trel 94 · Native Gallery".to_string(),
        size: Size::new(1440.0, 920.0),
        scheme: ColorScheme::from_env(),
        theme: trel_theme::Theme::zinc(),
        // Debug builds favour snappy state feedback over animated transitions.
        interactive_motion: !cfg!(debug_assertions),
        ..RenderOptions::default()
    };
    run_dynamic(tree, options, move |tree, event| {
        if state.apply_action(event) {
            *tree = state.tree();
        }
    })
}

fn plain_box() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.canvas").with_alpha(0.0))
        .border(clear_border())
        .padding(Edges::all(Dimension::px(0.0)))
        .gap(Dimension::px(0.0))
}

fn clear_border() -> Border {
    Border::all(0.0, token("border.default").with_alpha(0.0))
}

fn text_node(id: &str, text: impl Into<String>, size: &str, weight: u16, color: &str) -> Node {
    Node::new(id, Role::Text, text).style(NodeStyle::new().foreground(token(color)).text(
        TextStyle {
            font_size: Some(FontSize::Scale(size.to_string())),
            font_weight: Some(weight),
            line_height: Some(LineHeight::Multiple(1.35)),
            ..TextStyle::default()
        },
    ))
}

fn rewrite_sample(mut node: Node, prefix: &str) -> Node {
    rewrite_sample_in_place(&mut node, prefix);
    node
}

fn rewrite_sample_in_place(node: &mut Node, prefix: &str) {
    if node.id == "sample" {
        node.id = prefix.to_string();
    } else if let Some(rest) = node.id.strip_prefix("sample/") {
        node.id = format!("{prefix}/{rest}");
    } else {
        node.id = format!("{prefix}/{}", node.id.replace('/', "-"));
    }
    for child in &mut node.children {
        rewrite_sample_in_place(child, prefix);
    }
}

fn apply_overrides(node: &mut Node, state: &GalleryState) {
    if let Some(value) = state.values.get(&node.id) {
        node.value = Some(value.clone());
    }
    if let Some(checked) = state.checked.get(&node.id) {
        node.state.checked = Some(*checked);
    }
    if let Some(selected) = state.selected.get(&node.id) {
        node.state.selected = *selected;
    }
    for child in &mut node.children {
        apply_overrides(child, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ActionEvent;

    #[test]
    fn gallery_shell_aligns_small_buttons_and_field_wrapper() {
        let theme = crate::theme::WgpuTheme::light();
        let mut text = crate::text::TextEngine::new();
        let mut engine = crate::layout::LayoutEngine::new();
        let tree = GalleryState::new().tree();
        let layout = engine.layout(&tree, &theme, &mut text, Size::new(1440.0, 920.0));
        let toolbar = layout.boxes["gallery/toolbar"].rect;
        let search = layout.boxes["gallery/search"].rect;
        let tabs = layout.boxes["gallery/tabs"].rect;
        let prev = layout.boxes["gallery/page-prev"].rect;
        let next = layout.boxes["gallery/page-next"].rect;
        assert!(search.bottom() <= toolbar.bottom() + 0.01);
        assert!(
            toolbar.bottom() <= tabs.y + 0.01,
            "toolbar must grow above tabs"
        );
        assert!((prev.height - 32.0).abs() < 0.01, "prev: {prev:?}");
        assert!((next.height - 32.0).abs() < 0.01, "next: {next:?}");
        assert!(
            prev.width < 70.0 && next.width < 70.0,
            "small buttons shrink: {prev:?} {next:?}"
        );
        let prev_node = tree.find("gallery/page-prev").expect("prev node");
        let prev_style = theme.resolve_style(prev_node);
        assert_eq!(
            prev_style.height,
            Some(trel_theme::ResolvedDimension::Px(32.0))
        );
        assert_eq!(
            prev_style.text.as_ref().and_then(|t| t.font_size),
            Some(trel_theme::CompiledFontSize::Px(13.0))
        );
        let mut card_state = GalleryState::new();
        card_state.set_page(3);
        let card_layout = engine.layout(
            &card_state.tree(),
            &theme,
            &mut text,
            Size::new(1440.0, 920.0),
        );
        let card_body = card_layout.boxes["gallery/sample/card/body"].rect;
        let card = card_layout.boxes["gallery/sample/card"].rect;
        assert!(card_body.bottom() <= card.bottom() + 0.01);
        assert!(
            card_body.height < 30.0,
            "single-line card body must not wrap: {card_body:?}"
        );
        let mut tooltip_state = GalleryState::new();
        tooltip_state.set_page(4);
        let tooltip_layout = engine.layout(
            &tooltip_state.tree(),
            &theme,
            &mut text,
            Size::new(1440.0, 920.0),
        );
        let trigger = tooltip_layout.boxes["gallery/tooltip-trigger"].rect;
        assert!(
            trigger.width > 110.0,
            "triggered button keeps its label width: {trigger:?}"
        );
    }

    #[test]
    fn gallery_covers_every_role_across_overlay_states() {
        let mut state = GalleryState::new();
        state.set_category(GalleryCategory::All);
        let mut covered = HashSet::new();
        for page in 0..state.page_count() {
            state.set_page(page);
            covered.extend(roles_in_tree(&state.tree()));
        }
        for role in Role::ALL {
            if crate::overlay::is_overlay_role(role) {
                state.open_overlay(Some(role));
                covered.extend(roles_in_tree(&state.tree()));
            }
        }
        let missing: Vec<Role> = Role::ALL
            .into_iter()
            .filter(|role| !covered.contains(role))
            .collect();
        assert!(missing.is_empty(), "missing roles in gallery: {missing:?}");
        assert!(!roles_in_tree(&GalleryState::new().tree()).is_empty());
    }

    #[test]
    fn gallery_categories_and_search_filter_roles() {
        let mut state = GalleryState::new();
        state.set_category(GalleryCategory::Form);
        let form = state.visible_roles();
        assert!(form.contains(&Role::Calendar));
        assert!(!form.contains(&Role::Chart));
        state.set_category(GalleryCategory::All);
        state.set_search("calendar");
        assert!(state.visible_roles().contains(&Role::Calendar));
        assert!(!state.visible_roles().contains(&Role::Chart));
        state.set_search("chart");
        assert_eq!(state.visible_roles(), vec![Role::Chart]);
        state.set_search("no-such-role");
        assert!(state.visible_roles().is_empty());
    }

    #[test]
    fn gallery_actions_switch_category_open_overlay_and_filter() {
        let mut state = GalleryState::new();
        let category = ActionEvent {
            node_id: "gallery/category/data".into(),
            role: Role::ListItem,
            action: Action::Click,
            arg: None,
        };
        assert!(state.apply_action(&category));
        assert_eq!(state.category, GalleryCategory::Data);
        let open = ActionEvent {
            node_id: "gallery/open/dialog".into(),
            role: Role::Button,
            action: Action::Click,
            arg: None,
        };
        assert!(state.apply_action(&open));
        assert_eq!(state.open_overlay, Some(Role::Dialog));
        let close = ActionEvent {
            node_id: "gallery/overlay/dialog".into(),
            role: Role::Dialog,
            action: Action::Close,
            arg: None,
        };
        assert!(state.apply_action(&close));
        assert_eq!(state.open_overlay, None);
        let search = ActionEvent {
            node_id: "gallery/search".into(),
            role: Role::Search,
            action: Action::SetText,
            arg: Some("chart".into()),
        };
        assert!(state.apply_action(&search));
        assert_eq!(state.search, "chart");
        assert_eq!(state.visible_roles(), vec![Role::Chart]);
    }

    #[test]
    fn gallery_nav_category_tab_and_open_overlay_clicks_work() {
        use crate::input::{InputEvent, PointerButton};
        use crate::renderer::NativeRenderer;
        use crate::types::Point;
        let size = Size::new(1440.0, 920.0);
        let mut state = GalleryState::new();
        let mut renderer = NativeRenderer::new(
            state.tree(),
            &trel_theme::Theme::zinc(),
            ColorScheme::Light,
            1.0,
        );
        let click = |renderer: &mut NativeRenderer, layout: &crate::LayoutResult, id: &str| {
            let rect = layout.boxes.get(id).expect(id).rect;
            let point = Point::new(rect.center().x, rect.center().y);
            let mut events = renderer.handle_event(
                InputEvent::PointerDown {
                    position: point,
                    button: PointerButton::Primary,
                },
                layout,
            );
            events.extend(renderer.handle_event(
                InputEvent::PointerUp {
                    position: point,
                    button: PointerButton::Primary,
                },
                layout,
            ));
            events
        };
        let layout = renderer.layout(size);
        let events = click(&mut renderer, &layout, "gallery/category/overlay");
        assert!(
            events
                .iter()
                .any(|e| e.node_id == "gallery/category/overlay"),
            "no event: {events:?}"
        );
        assert!(state.apply_action(&events[0]));
        assert_eq!(state.category, GalleryCategory::Overlay);
        renderer.set_tree(state.tree());
        let layout = renderer.layout(size);
        let events = click(&mut renderer, &layout, "gallery/open/dialog");
        assert!(
            events.iter().any(|e| e.node_id == "gallery/open/dialog"),
            "no event: {events:?}"
        );
        assert!(state.apply_action(&events[0]));
        assert_eq!(state.open_overlay, Some(Role::Dialog));
        renderer.set_tree(state.tree());
        let layout = renderer.layout(size);
        let events = click(&mut renderer, &layout, "gallery/overlay/dialog/close");
        assert!(
            events
                .iter()
                .any(|e| e.node_id == "gallery/overlay/dialog/close"),
            "no event: {events:?}"
        );
        assert!(state.apply_action(&events[0]));
        assert_eq!(state.open_overlay, None);
        state.set_category(GalleryCategory::All);
        renderer.set_tree(state.tree());
        let layout = renderer.layout(size);
        let events = click(&mut renderer, &layout, "gallery/page-next");
        assert!(
            events.iter().any(|e| e.node_id == "gallery/page-next"),
            "no event: {events:?}"
        );
        assert!(state.apply_action(&events[0]));
        assert_eq!(state.page, 1);
    }

    #[test]
    fn gallery_renders_real_gpu_preview_with_ink() {
        let Ok(image) = render_gallery_image(ColorScheme::Light, Size::new(1440.0, 920.0), 1.0)
        else {
            return;
        };
        assert_eq!((image.width, image.height), (1440, 920));
        assert!(crate::snapshot::verify_fixture_has_ink(&image));
    }

    #[test]
    fn gallery_tree_has_unique_ids_and_valid_props() {
        let tree = GalleryState::new().tree();
        let mut seen = HashSet::new();
        for (node, _) in tree.root.flatten() {
            assert!(seen.insert(node.id.clone()), "duplicate id {}", node.id);
        }
        let issues = trel_core::validate_tree_props(&tree);
        assert!(issues.is_empty(), "{issues:#?}");
    }
}
