//! Reusable GPUI mock-platform interaction driver for integration tests.
//!
//! Wraps the `TestAppContext` / `VisualTestContext` setup used across the
//! native interaction tests with deterministic, bounds-based pointer helpers,
//! keyboard/IME helpers, wheel events and virtual-clock advancement. No GPU,
//! display or real OS input is involved.

#![allow(dead_code)]

use std::future::Future;
use std::time::Duration;

use gpui::{
    point, px, size, AnyWindowHandle, Bounds, Entity, Modifiers, MouseButton, Pixels, Point,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
};
use trel_core::SemanticTree;
use trel_render_gpui::{RenderOptions, TrelView};

/// Mock-platform driver around a single [`TrelView`] window.
pub struct Driver {
    pub view: Entity<TrelView>,
    pub cx: VisualTestContext,
    pub window: AnyWindowHandle,
}

impl Driver {
    /// Opens a 900x700 test window with the default `TestAppContext`.
    pub fn open(tree: SemanticTree, options: &RenderOptions) -> Self {
        Self::open_sized(tree, options, 900.0, 700.0)
    }

    /// Opens a test window of the given logical size.
    pub fn open_sized(
        tree: SemanticTree,
        options: &RenderOptions,
        width: f32,
        height: f32,
    ) -> Self {
        let mut app = TestAppContext::single();
        let window = app.open_window(size(px(width), px(height)), |_, _| {
            TrelView::new(tree, options)
        });
        let view = window.root(&mut app).expect("window root view");
        let handle: AnyWindowHandle = window.into();
        let mut cx = VisualTestContext::from_window(handle, &app);
        cx.update(|window, _| window.activate_window());
        Self {
            view,
            cx,
            window: handle,
        }
    }

    /// Runs one frame (`window.draw` + async layout probes) to quiescence.
    pub fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });
        self.cx.run_until_parked();
    }

    /// Draws twice, matching the first-frame probe + refinement pattern used
    /// by virtualized lists/tables.
    pub fn draw_until_settled(&mut self) {
        self.draw();
        self.draw();
    }

    /// Bounds of a painted node in window logical coordinates.
    pub fn bounds(&mut self, node_id: &str) -> Bounds<Pixels> {
        self.view
            .update(&mut self.cx, |view, _| view.node_bounds(node_id))
            .unwrap_or_else(|| panic!("missing bounds for {node_id}"))
    }

    /// Center point of a painted node.
    pub fn center_of(&mut self, node_id: &str) -> Point<Pixels> {
        let bounds = self.bounds(node_id);
        point(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        )
    }

    /// Clicks the center of a node and redraws.
    pub fn click_node(&mut self, node_id: &str) {
        let position = self.center_of(node_id);
        self.cx.simulate_click(position, Modifiers::default());
        self.draw();
    }

    /// Right-clicks the center of a node and redraws.
    pub fn right_click_node(&mut self, node_id: &str) {
        let position = self.center_of(node_id);
        self.cx
            .simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
        self.cx
            .simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
        self.draw();
    }

    /// Sends keystrokes and redraws.
    pub fn keystrokes(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.draw();
    }

    /// Sends a mouse move and redraws.
    pub fn mouse_move(&mut self, position: Point<Pixels>, held: Option<MouseButton>) {
        self.cx
            .simulate_mouse_move(position, held, Modifiers::default());
        self.draw();
    }

    /// Sends a mouse down and redraws.
    pub fn mouse_down(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        self.draw();
    }

    /// Sends a mouse up and redraws.
    pub fn mouse_up(&mut self, position: Point<Pixels>) {
        self.cx
            .simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
        self.draw();
    }

    /// Performs a full left-button drag from the center of `from` to the center
    /// of `to`, crossing the configured threshold with an intermediate move.
    pub fn drag_between(&mut self, from: &str, to: &str) {
        let start = self.center_of(from);
        let target = self.center_of(to);
        self.mouse_down(start);
        self.mouse_move(point(start.x + px(10.0), start.y), Some(MouseButton::Left));
        self.mouse_move(target, Some(MouseButton::Left));
        self.mouse_up(target);
    }

    /// Moves the pointer over `position`, sends a wheel scroll event and redraws.
    pub fn wheel(&mut self, position: Point<Pixels>, delta: ScrollDelta) {
        // GPUI routes wheel events through the hovered view, so move the
        // pointer first (matching real trackpad/mouse input).
        self.cx
            .simulate_mouse_move(position, None, Modifiers::default());
        self.cx.simulate_event(ScrollEvent {
            position,
            delta,
            ..Default::default()
        });
        self.draw();
    }

    /// Advances the deterministic test clock and processes scheduled work.
    pub fn advance_clock(&mut self, millis: u64) {
        self.cx
            .executor()
            .advance_clock(Duration::from_millis(millis));
        self.cx.run_until_parked();
        self.draw();
    }

    /// Spawns a task on the GPUI foreground executor and drives it until idle.
    pub fn spawn_and_run<F>(&mut self, future: F)
    where
        F: Future<Output = ()> + 'static,
    {
        self.cx.spawn(move |_| future).detach();
        self.cx.run_until_parked();
    }

    pub fn focused(&mut self) -> Option<String> {
        self.view.update(&mut self.cx, |view, _| {
            view.focused_node_id().map(str::to_string)
        })
    }

    pub fn text_value(&mut self, node_id: &str) -> Option<String> {
        self.view.update(&mut self.cx, |view, _| {
            view.text_value(node_id).map(str::to_string)
        })
    }

    pub fn control_value(&mut self, node_id: &str) -> Option<String> {
        self.view.update(&mut self.cx, |view, _| {
            view.control_value(node_id).map(str::to_string)
        })
    }

    pub fn is_node_visible(&mut self, node_id: &str) -> bool {
        self.view
            .update(&mut self.cx, |view, _| view.is_node_visible(node_id))
    }

    pub fn is_dragging(&mut self) -> bool {
        self.view.update(&mut self.cx, |view, _| view.is_dragging())
    }

    pub fn drag_source_id(&mut self) -> Option<String> {
        self.view.update(&mut self.cx, |view, _| {
            view.drag_source_id().map(str::to_string)
        })
    }

    pub fn drag_target_id(&mut self) -> Option<String> {
        self.view.update(&mut self.cx, |view, _| {
            view.drag_target_id().map(str::to_string)
        })
    }

    pub fn virtual_stats(&mut self, node_id: &str) -> trel_render_gpui::VirtualRenderStats {
        self.view
            .update(&mut self.cx, |view, _| view.virtual_stats(node_id))
            .unwrap_or_else(|| panic!("missing virtual stats for {node_id}"))
    }

    /// Calls `TrelView::set_tree` from the host side and redraws.
    pub fn set_tree(&mut self, tree: SemanticTree) {
        self.view
            .update(&mut self.cx, |view, cx| view.set_tree(tree, cx));
        self.draw();
    }
}
