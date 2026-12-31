//! Persistent regression tests for the native GPUI showcase examples.
//!
//! Verifies that every showcase tree validates against the core prop schema
//! and the shadcn/ui Zinc theme tokens, and that the mock-platform layout keeps
//! shell chrome, cards, inputs, tables and chat composer inside the window at
//! 900x700, 1180x820 and 1440x900 in both light and dark schemes.

#[path = "../examples/support/showcase.rs"]
mod showcase_support;

use gpui::{px, size, TestAppContext, VisualTestContext};
use trel_core::SemanticTree;
use trel_render_gpui::{ColorScheme, RenderOptions, TrelView};
use trel_theme::Theme;

const SIZES: [(f32, f32); 3] = [(900.0, 700.0), (1180.0, 820.0), (1440.0, 900.0)];

type Bounds = (f32, f32, f32, f32);

fn showcase_cases() -> Vec<(&'static str, SemanticTree, &'static [&'static str])> {
    vec![
        (
            "dashboard",
            showcase_support::dashboard_tree(),
            &[
                "app",
                "app/appbar",
                "app/rail",
                "app/rail/nav",
                "app/main",
                "dashboard/header",
                "dashboard/new-report",
                "dashboard/tabs",
                "dashboard/scroll",
                "dashboard/stats",
                "dashboard/stat-revenue",
                "dashboard/revenue-card",
                "dashboard/sessions-card",
                "dashboard/revenue-chart",
            ],
        ),
        (
            "settings",
            showcase_support::settings_tree(),
            &[
                "app",
                "app/appbar",
                "app/sidebar",
                "app/sidebar/nav",
                "app/sidebar/plan",
                "app/main",
                "settings/header",
                "settings/save",
                "settings/tabs",
                "settings/scroll",
                "settings/profile",
                "settings/name",
                "settings/email",
                "settings/role",
                "settings/bio",
                "settings/preferences",
                "settings/public-profile",
                "settings/sidebar-width",
            ],
        ),
        (
            "tasks",
            showcase_support::tasks_tree(),
            &[
                "app",
                "app/appbar",
                "app/sidebar",
                "app/main",
                "tasks/header",
                "tasks/new-task",
                "tasks/toolbar",
                "tasks/filter-status",
                "tasks/filter-priority",
                "tasks/scroll",
                "tasks/table",
                "tasks/table/row/1",
                "tasks/table/row/6",
                "tasks/pagination",
            ],
        ),
        (
            "assistant",
            showcase_support::assistant_tree(),
            &[
                "app",
                "app/appbar",
                "assistant/sidebar",
                "assistant/sidebar/conversations",
                "assistant/main",
                "assistant/header",
                "assistant/messages",
                "assistant/attachments",
                "assistant/browse",
                "assistant/composer",
                "assistant/composer/input",
                "assistant/composer/toolbar",
                "assistant/composer/model",
                "assistant/composer/send",
            ],
        ),
        (
            "chat",
            showcase_support::chat_tree(),
            &[
                "app",
                "workspace",
                "app/body",
                "sidebar",
                "sidebar/conversations",
                "thread",
                "thread/header",
                "messages",
                "composer",
                "composer/input",
                "composer/toolbar",
                "composer/model",
                "composer/attach",
                "composer/send",
            ],
        ),
    ]
}

fn render_bounds(
    tree: SemanticTree,
    ids: &[&str],
    width: f32,
    height: f32,
    scheme: ColorScheme,
) -> Vec<Bounds> {
    let mut app = TestAppContext::single();
    let options = RenderOptions::default()
        .size(width, height)
        .theme(Theme::shadcn_zinc())
        .color_scheme(scheme);
    let window = app.open_window(size(px(width), px(height)), |_, _| {
        TrelView::new(tree, &options)
    });
    let view = window.root(&mut app).expect("window root view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    ids.iter()
        .map(|id| {
            let bounds = view
                .update(&mut cx, |view, _| view.node_bounds(id))
                .unwrap_or_else(|| panic!("missing bounds for {id}"));
            (
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
                bounds.size.height.as_f32(),
            )
        })
        .collect()
}

fn assert_bounds_inside(context: &str, id: &str, bounds: Bounds, width: f32, height: f32) {
    let (x, y, w, h) = bounds;
    assert!(
        w > 0.0 && h > 0.0,
        "{context}: {id} must have positive bounds, got {bounds:?}"
    );
    assert!(
        x >= -0.5 && y >= -0.5 && x + w <= width + 0.5 && y + h <= height + 0.5,
        "{context}: {id} must stay inside the {width}x{height} window, got {bounds:?}"
    );
}

fn by_id<'a>(ids: &[&str], bounds: &'a [Bounds], id: &str) -> &'a Bounds {
    let index = ids
        .iter()
        .position(|item| *item == id)
        .unwrap_or_else(|| panic!("sampled id {id} not found"));
    &bounds[index]
}

#[test]
fn showcase_trees_pass_props_and_style_validation() {
    let theme = Theme::shadcn_zinc();
    for (name, tree, _sampled) in showcase_cases() {
        let props = trel_core::validate_tree_props(&tree);
        assert!(props.is_empty(), "{name}: prop diagnostics: {props:?}");
        let styles = trel_theme::validate_tree_style(&tree, &theme);
        assert!(styles.is_empty(), "{name}: style diagnostics: {styles:?}");
    }
}

#[test]
fn showcase_trees_render_inside_window_across_sizes() {
    for (width, height) in SIZES {
        for (name, tree, sampled) in showcase_cases() {
            let bounds = render_bounds(tree, sampled, width, height, ColorScheme::Light);
            for (id, rect) in sampled.iter().zip(bounds.iter()) {
                assert_bounds_inside(
                    &format!("{name} {width}x{height}"),
                    id,
                    *rect,
                    width,
                    height,
                );
            }
        }
    }
}

#[test]
fn chat_composer_and_message_list_stay_visible_across_sizes() {
    let ids = [
        "app",
        "sidebar",
        "thread",
        "thread/header",
        "messages",
        "composer",
        "composer/input",
        "composer/toolbar",
        "composer/model",
        "composer/send",
    ];
    for (width, height) in SIZES {
        let bounds = render_bounds(
            showcase_support::chat_tree(),
            &ids,
            width,
            height,
            ColorScheme::Light,
        );
        let context = format!("chat {width}x{height}");
        for (id, rect) in ids.iter().zip(bounds.iter()) {
            assert_bounds_inside(&context, id, *rect, width, height);
        }
        let (_, sidebar_y, sidebar_w, sidebar_h) = *by_id(&ids, &bounds, "sidebar");
        assert!(
            sidebar_y >= -0.5 && sidebar_y + sidebar_h <= height + 0.5 && sidebar_w > 0.0,
            "{context}: sidebar must fill the window height: {sidebar_w}x{sidebar_h} at {sidebar_y}"
        );
        let (list_x, list_y, list_w, list_h) = *by_id(&ids, &bounds, "messages");
        let (comp_x, comp_y, comp_w, comp_h) = *by_id(&ids, &bounds, "composer");
        let (thread_x, _, thread_w, _) = *by_id(&ids, &bounds, "thread");
        assert!(
            comp_y >= 0.0 && comp_h > 80.0 && comp_y + comp_h <= height + 0.5,
            "{context}: composer must keep a positive height inside the window: {:?}",
            (comp_x, comp_y, comp_w, comp_h)
        );
        assert!(
            comp_x >= thread_x - 0.5 && comp_x + comp_w <= thread_x + thread_w + 0.5,
            "{context}: composer must stay inside the main panel: composer={:?} thread={:?}",
            (comp_x, comp_y, comp_w, comp_h),
            (thread_x, thread_w)
        );
        assert!(
            list_h > 100.0 && list_y + list_h <= comp_y + 0.5,
            "{context}: message list must end above the composer: list={:?} composer={:?}",
            (list_x, list_y, list_w, list_h),
            (comp_x, comp_y, comp_w, comp_h)
        );
        assert!(
            list_x >= thread_x - 0.5 && list_x + list_w <= thread_x + thread_w + 0.5,
            "{context}: message list must stay inside the main panel: list={:?} thread={:?}",
            (list_x, list_y, list_w, list_h),
            (thread_x, thread_w)
        );
        let (_, input_y, _, input_h) = *by_id(&ids, &bounds, "composer/input");
        assert!(
            input_h >= 72.0
                && input_y >= comp_y - 0.5
                && input_y + input_h <= comp_y + comp_h + 0.5,
            "{context}: textarea must stay inside the composer: input={:?} composer={:?}",
            (input_y, input_h),
            (comp_x, comp_y, comp_w, comp_h)
        );
    }
}

#[test]
fn showcase_tree_renders_in_light_and_dark_schemes() {
    let sampled = [
        "app",
        "app/rail",
        "app/main",
        "dashboard/header",
        "dashboard/revenue-card",
        "dashboard/sessions-card",
        "dashboard/new-report",
    ];
    let light = render_bounds(
        showcase_support::dashboard_tree(),
        &sampled,
        1180.0,
        820.0,
        ColorScheme::Light,
    );
    let dark = render_bounds(
        showcase_support::dashboard_tree(),
        &sampled,
        1180.0,
        820.0,
        ColorScheme::Dark,
    );
    for ((id, light_rect), dark_rect) in sampled.iter().zip(light.iter()).zip(dark.iter()) {
        assert_bounds_inside("dashboard light 1180x820", id, *light_rect, 1180.0, 820.0);
        assert_bounds_inside("dashboard dark 1180x820", id, *dark_rect, 1180.0, 820.0);
        for (light_value, dark_value) in [light_rect.0, light_rect.1, light_rect.2, light_rect.3]
            .into_iter()
            .zip([dark_rect.0, dark_rect.1, dark_rect.2, dark_rect.3])
        {
            assert!(
                (light_value - dark_value).abs() < 0.5,
                "{id}: color scheme must not change layout: light={light_rect:?} dark={dark_rect:?}"
            );
        }
    }
}
