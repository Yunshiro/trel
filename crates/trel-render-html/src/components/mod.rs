//! Component dispatch and the shared per-role renderer registry.

use crate::escape_html;
use crate::markdown::*;
use std::fmt::Write as _;
use trel_core::*;

mod controls;
pub(crate) use controls::*;
mod inputs;
pub(crate) use inputs::*;
mod overlays;
pub(crate) use overlays::*;
mod table;
pub(crate) use table::*;
mod layout;
pub(crate) use layout::*;
mod display;
pub(crate) use display::*;
mod media;
pub(crate) use media::*;
mod navigation;
pub(crate) use navigation::*;

/// Renders a single semantic node as a standalone component (used for cards, galleries and
/// any role that is not part of the fixed window/screen/table/dialog layout).
pub(crate) fn render_component(node: &Node) -> String {
    let html = match node.role {
        Role::Button => render_button(node, false),
        Role::IconButton => render_icon_button(node),
        Role::Switch => render_switch_choice(node),
        Role::Checkbox => render_checkbox_choice(node),
        Role::Radio => render_radio_choice(node),
        Role::Tag => render_tag(node),
        Role::TextInput => render_text_field(node),
        Role::Textarea => render_textarea_field(node),
        Role::Combobox => render_dialog_select(node),
        Role::Spinner => render_spinner(node),
        Role::Skeleton => render_skeleton(node),
        Role::Progress => render_progress(node),
        Role::Avatar => render_avatar(node),
        Role::Banner => render_banner(node),
        Role::Tooltip => render_tooltip(node),
        Role::Scrollbar => render_scrollbar(node),
        Role::Empty => render_empty(node),
        Role::Drawer => render_drawer(node),
        Role::Separator => render_separator(node),
        Role::Stack => render_stack(node),
        Role::Positioned => render_positioned(node),
        Role::Grid => render_grid(node),
        Role::Wrap => render_wrap(node),
        Role::Padding => render_padding(node),
        Role::Spacer => render_spacer(node),
        Role::Scroll => render_scroll(node),
        Role::Icon => render_icon(node),
        Role::Image => render_image(node),
        Role::Badge => render_badge(node),
        Role::Slider => render_slider(node),
        Role::NumberInput => render_number_input(node),
        Role::Search => render_search(node),
        Role::MultiSelect => render_multi_select(node),
        Role::SegmentedButton => render_segmented_button(node),
        Role::DatePicker => render_date_picker(node),
        Role::TimePicker => render_time_picker(node),
        Role::PopupMenu => render_popup_menu(node),
        Role::BottomSheet => render_bottom_sheet(node),
        Role::LoadingOverlay => render_loading_overlay(node),
        Role::ConfirmDialog => render_confirm_dialog(node),
        Role::Form => render_form(node),
        Role::FormField => render_form_field(node),
        Role::Pagination => render_pagination(node),
        Role::ExpansionTile => render_expansion_tile(node),
        Role::Breadcrumb => render_breadcrumb(node),
        Role::TreeView => render_tree_view(node),
        Role::Stepper => render_stepper(node),
        Role::Chip => render_chip(node),
        Role::Upload => render_upload(node),
        Role::ColorPicker => render_color_picker(node),
        Role::Rating => render_rating(node),
        Role::TagInput => render_tag_input(node),
        Role::MaskedInput => render_masked_input(node),
        Role::OtpInput => render_otp_input(node),
        Role::Timeline => render_timeline(node),
        Role::Carousel => render_carousel(node),
        Role::Calendar => render_date_picker(node),
        Role::Statistic => render_statistic(node),
        Role::Chart => render_chart(node),
        Role::Heatmap => render_heatmap(node),
        Role::CodeViewer => render_code_viewer(node),
        Role::RichText => format!(
            r#"<div class="trel-richtext" data-node="{}">{}</div>"#,
            escape_html(&node.id),
            render_markdown_block(node)
        ),
        Role::TabPanel => render_tab_panel(node),
        Role::Popover => render_popover(node, false),
        Role::HoverCard => render_popover(node, true),
        Role::CommandPalette => render_command_palette(node),
        Role::ContextMenu => render_context_menu(node),
        Role::RefreshIndicator => render_refresh_indicator(node),
        Role::AppBar => render_app_bar(node),
        Role::NavigationBar => render_navigation_bar(node, false),
        Role::NavigationRail => render_navigation_bar(node, true),
        Role::NavigationDrawer => render_navigation_drawer(node),
        Role::Scaffold => render_scaffold(node),
        Role::Map => render_map(node),
        Role::WebView => render_web_view(node),
        Role::Video => render_video(node),
        Role::Canvas => render_canvas(node),
        Role::TabList => render_tab_list(node),
        Role::Tab => render_tab(node),
        Role::Card => render_card(node),
        Role::Toolbar => render_toolbar(node),
        Role::List => render_list(node),
        Role::ListItem => render_list_item(node),
        Role::Row => format!(
            r#"<div class="g-row{disabled_class}"{action_attr} data-node="{}"{aria_disabled}>{}</div>"#,
            escape_html(&node.id),
            node.children
                .iter()
                .map(render_component)
                .collect::<String>(),
            disabled_class = if node.state.enabled {
                ""
            } else {
                " is-disabled"
            },
            action_attr =
                crate::util::preferred_action_attr(node, &[Action::Click, Action::Select]),
            aria_disabled = crate::util::aria_disabled(node)
        ),
        Role::Heading => format!(
            r#"<h3 class="group-title" data-node="{}">{}</h3>"#,
            escape_html(&node.id),
            escape_html(&node.label)
        ),
        Role::Text => render_text_node(node),
        Role::Status => format!(
            r#"<div class="inline-status" data-node="{}"><span class="empty-mark" aria-hidden="true"></span>{}</div>"#,
            escape_html(&node.id),
            escape_html(&node.label)
        ),
        Role::Table => format!(r#"<div class="table-scroll">{}</div>"#, render_table(node)),
        Role::Toast => render_toast(node),
        Role::Dialog => render_dialog(node),
        _ => render_generic(node),
    };
    crate::style::apply_node_style(node, html)
}

pub(crate) fn render_generic(node: &Node) -> String {
    let mut out = format!(
        r#"<span class="gen-node" data-role="{}" data-node="{}">{}"#,
        node.role.as_str(),
        escape_html(&node.id),
        escape_html(&node.label)
    );
    if let Some(value) = &node.value {
        if !value.is_empty() {
            let _ = write!(out, ": {}", escape_html(value));
        }
    }
    out.push_str("</span>");
    out
}

/// Renders the body of a free-form screen (no toolbar/table layout): every direct child
/// becomes a component, so galleries and custom screens compose naturally.
pub(crate) fn render_screen_body(screen: &Node) -> String {
    screen
        .children
        .iter()
        .filter(|c| {
            !matches!(
                c.role,
                Role::Heading
                    | Role::Dialog
                    | Role::Drawer
                    | Role::Toast
                    | Role::BottomSheet
                    | Role::ConfirmDialog
            )
        })
        .map(render_component)
        .collect()
}
