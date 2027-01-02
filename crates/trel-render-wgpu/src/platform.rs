//! Minimal winit platform shell for the wgpu renderer.
//!
//! The shell owns one native window, forwards input/IME events into
//! [`crate::input::InputState`], drives on-demand redraws, and publishes the
//! hierarchical AccessKit tree through `accesskit_winit`.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use accesskit::ActionData;
use trel_core::SemanticTree;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use crate::a11y;
use crate::controller::{ControlHost, NativeController};
use crate::input::{ActionEvent, InputEvent, Key as TrelKey, Modifiers, PointerButton};
use crate::motion;
use crate::paint::WgpuRenderer;
use crate::renderer::{NativeRenderer, RenderOptions};
use crate::theme::ColorScheme;
use crate::types::{Point, Size};
use trel_core::Role;

/// Error returned by the platform shell.
#[derive(Debug)]
pub struct PlatformError {
    pub message: String,
}

impl PlatformError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PlatformError {}

impl From<winit::error::EventLoopError> for PlatformError {
    fn from(error: winit::error::EventLoopError) -> Self {
        Self::new(format!("event loop error: {error}"))
    }
}

impl From<winit::error::OsError> for PlatformError {
    fn from(error: winit::error::OsError) -> Self {
        Self::new(format!("window error: {error}"))
    }
}

impl From<crate::paint::PaintError> for PlatformError {
    fn from(error: crate::paint::PaintError) -> Self {
        Self::new(format!("paint error: {error}"))
    }
}

enum UserEvent {
    Access(accesskit_winit::Event),
    Control {
        line: String,
        reply: std::sync::mpsc::Sender<(String, bool)>,
    },
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::Access(event)
    }
}

/// Thread-safe sender used by background control servers to marshal protocol
/// request lines onto the winit main thread.
#[derive(Clone)]
pub struct HostEventSender {
    proxy: EventLoopProxy<UserEvent>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
}

impl HostEventSender {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            proxy,
            cancelled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Cancels pending and future request waits (used while shutting down the
    /// window so the server worker cannot deadlock the main thread).
    pub fn cancel(&self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn request_line(&self, line: &str) -> Option<(String, bool)> {
        use std::sync::atomic::Ordering;
        if self.cancelled.load(Ordering::SeqCst) {
            return None;
        }
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::Control {
                line: line.to_string(),
                reply: reply_tx,
            })
            .ok()?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if self.cancelled.load(Ordering::SeqCst) {
                return None;
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let wait = (deadline - now).min(Duration::from_millis(50));
            match reply_rx.recv_timeout(wait) {
                Ok(reply) => return Some(reply),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            }
        }
    }
}

fn normalized_scale(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

/// Converts a physical-pixel coordinate (winit) into logical layout pixels.
fn physical_to_logical(value: f64, scale_factor: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    (value / f64::from(normalized_scale(scale_factor))) as f32
}

/// Converts a winit wheel delta into logical scroll pixels. Line deltas are
/// already logical and expand to 24 logical px per line; pixel deltas are
/// physical and must be divided by the window scale factor.
fn scroll_delta_logical(delta: MouseScrollDelta, scale_factor: f32) -> (f32, f32) {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => (x * 24.0, y * 24.0),
        MouseScrollDelta::PixelDelta(PhysicalPosition { x, y }) => (
            physical_to_logical(x, scale_factor),
            physical_to_logical(y, scale_factor),
        ),
    }
}

/// Roles that accept text composition through the OS IME.
fn is_ime_editable_role(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput
            | Role::Search
            | Role::NumberInput
            | Role::MaskedInput
            | Role::TagInput
            | Role::OtpInput
            | Role::Textarea
            | Role::RichText
            | Role::Combobox
            | Role::MultiSelect
            | Role::DatePicker
            | Role::TimePicker
            | Role::ColorPicker
    )
}

fn is_ime_editable_node(node: &trel_core::Node) -> bool {
    node.state.enabled && !node.state.read_only && is_ime_editable_role(node.role)
}

/// Clamps a frame delta in seconds to the renderer's motion step bound.
fn clamped_frame_delta(seconds: f64) -> f32 {
    if !seconds.is_finite() {
        return 0.0;
    }
    seconds.clamp(0.0, 0.1) as f32
}

/// Computes the physical IME candidate cursor rectangle for a focused editable
/// node, accounting for ancestor scroll translation and clipping.
fn ime_cursor_area(
    tree: &SemanticTree,
    layout: &crate::layout::LayoutResult,
    focused_id: &str,
    scale_factor: f32,
) -> Option<(f64, f64, f64, f64)> {
    let layout_box = layout.boxes.get(focused_id)?;
    let mut nodes: HashMap<&str, &trel_core::Node> = HashMap::new();
    let mut parents: HashMap<&str, &str> = HashMap::new();
    for (node, _) in tree.flatten() {
        nodes.insert(node.id.as_str(), node);
        for child in &node.children {
            parents.insert(child.id.as_str(), node.id.as_str());
        }
    }
    if nodes
        .get(focused_id)
        .is_some_and(|node| crate::overlay::is_overlay_role(node.role))
    {
        return None;
    }
    let mut scroll_x = 0.0f32;
    let mut scroll_y = 0.0f32;
    let mut current = parents.get(focused_id).copied();
    let mut guard = 0usize;
    while let Some(parent_id) = current {
        if let Some(parent_node) = nodes.get(parent_id) {
            if crate::overlay::is_overlay_role(parent_node.role) {
                break;
            }
        }
        if let Some(parent_box) = layout.boxes.get(parent_id) {
            scroll_x += parent_box.scroll_offset.x;
            scroll_y += parent_box.scroll_offset.y;
        }
        current = parents.get(parent_id).copied();
        guard += 1;
        if guard > 256 {
            break;
        }
    }
    let mut rect = layout_box.rect.translate(-scroll_x, -scroll_y);
    if let Some(clip) = layout_box.clip {
        rect = rect.intersect(clip)?;
    }
    if rect.is_empty() {
        return None;
    }
    let scale = f64::from(normalized_scale(scale_factor));
    Some((
        f64::from(rect.x) * scale,
        f64::from(rect.y) * scale,
        f64::from(rect.width.max(1.0)) * scale,
        f64::from(rect.height.max(1.0)) * scale,
    ))
}

struct WindowState {
    window: Arc<Window>,
    renderer: NativeRenderer,
    painter: WgpuRenderer,
    layout: crate::layout::LayoutResult,
    scale_factor: f32,
    cursor: Point,
    modifiers: ModifiersState,
    a11y_adapter: Option<accesskit_winit::Adapter>,
    a11y_tree: Option<crate::a11y::AccessibilityTree>,
    ime_allowed: bool,
    last_frame: Instant,
    last_caret_activity: Instant,
    last_caret_visible: bool,
    /// A redraw callback has already been requested.
    redraw_requested: bool,
    /// Log per-frame stage timings to stderr (`TREL_FRAME_TRACE=1`).
    frame_trace: bool,
}

impl WindowState {
    fn mark_dirty(&mut self) {
        self.request_redraw();
    }

    /// Requests one redraw; the present path (FIFO/vsync) paces frames while
    /// continuous scroll or animation updates keep requesting the next one.
    fn request_redraw(&mut self) {
        if self.redraw_requested {
            return;
        }
        self.redraw_requested = true;
        self.window.request_redraw();
    }

    fn logical_size(&self) -> Size {
        let physical = self.window.inner_size();
        let scale = normalized_scale(self.scale_factor);
        Size::new(
            physical.width as f32 / scale,
            physical.height as f32 / scale,
        )
    }

    fn rebuild_layout(&mut self) {
        let size = self.logical_size();
        self.layout = self.renderer.layout(size);
    }

    /// Enables IME only while an editable semantic node is focused and places
    /// the candidate window next to that node's layout rect (physical pixels).
    fn sync_ime(&mut self) {
        let focused_id = self.renderer.input.focused.clone();
        let focused_node = focused_id
            .as_deref()
            .and_then(|id| self.renderer.tree.find(id));
        let editable = focused_node.is_some_and(is_ime_editable_node);
        let cursor_area = if editable {
            focused_id.as_deref().and_then(|id| {
                ime_cursor_area(&self.renderer.tree, &self.layout, id, self.scale_factor)
            })
        } else {
            None
        };
        if self.ime_allowed != editable {
            self.window.set_ime_allowed(editable);
            self.ime_allowed = editable;
        }
        if let Some((x, y, width, height)) = cursor_area {
            self.window.set_ime_cursor_area(
                PhysicalPosition::new(x, y),
                PhysicalSize::new(width, height),
            );
        }
    }

    fn refresh_a11y_tree(&mut self) {
        let Some(adapter) = self.a11y_adapter.as_mut() else {
            return;
        };
        let renderer = &self.renderer;
        let layout = &self.layout;
        let a11y_tree = &mut self.a11y_tree;
        // Build the AccessKit update lazily: when accessibility is inactive
        // this avoids cloning the tree and recomputing bounds every frame.
        adapter.update_if_active(|| {
            let tree = renderer.accessibility_tree(layout);
            let update = tree.update.clone();
            *a11y_tree = Some(tree);
            update
        });
    }

    fn focused_editable(&self) -> bool {
        self.renderer
            .input
            .focused
            .as_deref()
            .and_then(|id| self.renderer.tree.find(id))
            .is_some_and(is_ime_editable_node)
    }

    fn reset_caret_blink(&mut self, now: Instant) {
        self.last_caret_activity = now;
        self.last_caret_visible = true;
    }
}

type TreeUpdater = Box<dyn FnMut(&mut SemanticTree, &ActionEvent)>;

struct Application {
    tree: SemanticTree,
    options: RenderOptions,
    proxy: EventLoopProxy<UserEvent>,
    state: Option<WindowState>,
    startup_error: Option<PlatformError>,
    updater: Option<TreeUpdater>,
    controller: Option<Box<dyn NativeController>>,
}

impl Application {
    fn handle_access_event(&mut self, event: accesskit_winit::Event) {
        let callback = self.options.on_action.clone();
        let mut updater = self.updater.as_mut();
        let app_tree = &mut self.tree;
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match event.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                state.refresh_a11y_tree();
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                let node_id = state
                    .a11y_tree
                    .as_ref()
                    .and_then(|tree| tree.node_id(request.target_node))
                    .map(str::to_string);
                if let Some(node_id) = node_id {
                    let node = state.renderer.tree.find(&node_id).cloned();
                    if let Some(node) = node {
                        if let Some(action) = a11y::action_for_a11y(&node, request.action) {
                            let arg = match request.data {
                                Some(ActionData::Value(value)) => Some(value.to_string()),
                                _ => None,
                            };
                            let event = ActionEvent {
                                node_id,
                                role: node.role,
                                action,
                                arg,
                            };
                            if let Some(controller) = self.controller.as_deref_mut() {
                                if let Some(callback) = callback {
                                    callback(event.clone());
                                }
                                let size = state.logical_size();
                                let scale = normalized_scale(state.scale_factor);
                                let mut host = ControlHost::new(
                                    &mut state.renderer,
                                    &mut state.layout,
                                    Some(state.window.clone()),
                                    size,
                                    scale,
                                );
                                controller.on_action(&event, &mut host);
                                state.sync_ime();
                                state.refresh_a11y_tree();
                            } else if let Some(updater_fn) = updater.as_mut() {
                                if let Some(callback) = callback {
                                    callback(event.clone());
                                }
                                updater_fn(app_tree, &event);
                                state.renderer.set_tree(app_tree.clone());
                                state.rebuild_layout();
                                state.sync_ime();
                                state.refresh_a11y_tree();
                            } else if let Some(callback) = callback {
                                callback(event);
                            }
                            state.mark_dirty();
                        }
                    }
                }
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
        }
    }

    fn redraw(&mut self) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        state.redraw_requested = false;
        let now = Instant::now();
        let dt = clamped_frame_delta(
            now.saturating_duration_since(state.last_frame)
                .as_secs_f64(),
        );
        state.last_frame = now;
        let caret_elapsed = now
            .saturating_duration_since(state.last_caret_activity)
            .as_secs_f32();
        let caret_visible = motion::caret_visible_at(caret_elapsed, state.focused_editable());
        state.renderer.set_caret_visible(caret_visible);
        state.last_caret_visible = caret_visible;
        let trace = state.frame_trace;
        let trace_start = trace.then(Instant::now);
        let size = state.logical_size();
        let scale = normalized_scale(state.scale_factor);
        if let Some(controller) = self.controller.as_deref_mut() {
            let mut host = ControlHost::new(
                &mut state.renderer,
                &mut state.layout,
                Some(state.window.clone()),
                size,
                scale,
            );
            controller.tick(dt, &mut host);
        }
        state.renderer.advance_motion(dt);
        let (layout, mut scene) = state.renderer.build_scene(size, scale);
        state.layout = layout;
        if let Some(controller) = self.controller.as_deref_mut() {
            controller.decorate(&mut scene, &state.layout, &state.renderer.theme);
            controller.on_frame(&scene, &mut state.renderer, scale);
        }
        state.sync_ime();
        let scene_done = trace.then(Instant::now);
        if let Err(error) =
            state
                .painter
                .render_to_surface(&scene, &mut state.renderer.text_engine, scale)
        {
            // Do not spin: wait for the next event (resize/focus/input) to
            // trigger another redraw. Surface errors are surfaced on stderr in
            // debug mode instead of busy-looping on a lost/occluded surface.
            if std::env::var_os("TREL_RENDER_DEBUG").is_some() {
                eprintln!("trel-render-wgpu: surface render error: {error}");
            }
            if let Some(start) = trace_start {
                eprintln!(
                    "trel-render-wgpu frame: scene={:.2}ms present=error total={:.2}ms",
                    scene_done
                        .map(|done| done.duration_since(start).as_secs_f64() * 1000.0)
                        .unwrap_or(0.0),
                    start.elapsed().as_secs_f64() * 1000.0
                );
            }
            return;
        }
        let present_done = trace.then(Instant::now);
        state.refresh_a11y_tree();
        if let Some(start) = trace_start {
            let done = Instant::now();
            let scene_end = scene_done.unwrap_or(start);
            let present_end = present_done.unwrap_or(scene_end);
            let ms = |from: Instant, to: Instant| {
                to.saturating_duration_since(from).as_secs_f64() * 1000.0
            };
            eprintln!(
                "trel-render-wgpu frame: scene={:.2}ms present={:.2}ms a11y={:.2}ms total={:.2}ms",
                ms(start, scene_end),
                ms(scene_end, present_end),
                ms(present_end, done),
                ms(start, done)
            );
        }
    }
}

impl ApplicationHandler<UserEvent> for Application {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.options.title.clone())
            .with_inner_size(LogicalSize::new(
                f64::from(self.options.size.width),
                f64::from(self.options.size.height),
            ))
            .with_visible(false);
        let window = match event_loop.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.startup_error = Some(PlatformError::new(format!(
                    "failed to create window: {error}"
                )));
                event_loop.exit();
                return;
            }
        };

        // AccessKit must be attached before the window is first shown.
        let a11y_adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        // Show before creating the GPU surface so macOS finishes clamping the
        // window to the visible display; configuring an oversized hidden
        // drawable and immediately resizing leaks the first IOSurface.
        window.set_visible(true);
        let physical = window.inner_size();
        let scale_factor = normalized_scale(
            self.options
                .scale_factor
                .unwrap_or_else(|| window.scale_factor() as f32),
        );
        let painter = match WgpuRenderer::new_for_window(
            window.clone(),
            physical.width.max(1),
            physical.height.max(1),
        ) {
            Ok(painter) => painter,
            Err(error) => {
                self.startup_error = Some(PlatformError::new(format!(
                    "failed to create wgpu renderer: {error}"
                )));
                event_loop.exit();
                return;
            }
        };
        let mut renderer = NativeRenderer::new(
            self.tree.clone(),
            &self.options.theme,
            self.options.scheme,
            scale_factor,
        );
        renderer.set_interactive_motion(self.options.interactive_motion);
        renderer.set_reduced_motion(self.options.reduced_motion);
        renderer.set_allow_local_images(self.options.allow_local_images);
        renderer.set_asset_root(self.options.asset_root.clone());
        let now = Instant::now();
        let frame_trace = std::env::var_os("TREL_FRAME_TRACE").is_some();
        let mut state = WindowState {
            window,
            renderer,
            painter,
            layout: crate::layout::LayoutResult::default(),
            scale_factor,
            cursor: Point::ZERO,
            modifiers: ModifiersState::empty(),
            a11y_adapter: Some(a11y_adapter),
            a11y_tree: None,
            ime_allowed: false,
            last_frame: now,
            last_caret_activity: now,
            last_caret_visible: true,
            redraw_requested: false,
            frame_trace,
        };
        state.rebuild_layout();
        state.sync_ime();
        state.refresh_a11y_tree();
        if let Some(controller) = self.controller.as_deref_mut() {
            let sender = HostEventSender::new(self.proxy.clone());
            let size = state.logical_size();
            let scale = state.scale_factor;
            let host = ControlHost::new(
                &mut state.renderer,
                &mut state.layout,
                Some(state.window.clone()),
                size,
                scale,
            );
            controller.on_ready(sender, &host);
        }
        state.mark_dirty();
        self.state = Some(state);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let action_callback = self.options.on_action.clone();
        let scale_override = self.options.scale_factor;
        let mut updater = self.updater.as_mut();
        let app_tree = &mut self.tree;
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let window = state.window.clone();
        if let Some(adapter) = state.a11y_adapter.as_mut() {
            adapter.process_event(&window, &event);
        }

        let mut redraw = false;
        let mut render_now = false;
        let mut events = Vec::new();
        match event {
            WindowEvent::CloseRequested => {
                if let Some(controller) = self.controller.as_deref_mut() {
                    controller.on_shutdown();
                }
                event_loop.exit();
                return;
            }
            WindowEvent::Resized(size) => {
                state.painter.resize(size.width.max(1), size.height.max(1));
                state.rebuild_layout();
                state.sync_ime();
                state.refresh_a11y_tree();
                redraw = true;
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let effective_scale = scale_override
                    .map(normalized_scale)
                    .unwrap_or_else(|| normalized_scale(scale_factor as f32));
                state.scale_factor = effective_scale;
                state.renderer.scale_factor = effective_scale;
                let physical = state.window.inner_size();
                state
                    .painter
                    .resize(physical.width.max(1), physical.height.max(1));
                state.rebuild_layout();
                state.sync_ime();
                state.refresh_a11y_tree();
                redraw = true;
            }
            WindowEvent::RedrawRequested => {
                render_now = true;
            }
            WindowEvent::CursorMoved { position, .. } => {
                state.cursor = Point::new(
                    physical_to_logical(position.x, state.scale_factor),
                    physical_to_logical(position.y, state.scale_factor),
                );
                events.push(InputEvent::PointerMove {
                    position: state.cursor,
                });
            }
            WindowEvent::MouseInput {
                state: button_state,
                button,
                ..
            } => {
                let Some(button) = map_mouse_button(button) else {
                    return;
                };
                let position = state.cursor;
                events.push(match button_state {
                    ElementState::Pressed => InputEvent::PointerDown { position, button },
                    ElementState::Released => InputEvent::PointerUp { position, button },
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta_x, delta_y) = scroll_delta_logical(delta, state.scale_factor);
                // Winit wheel delta is positive up; Trel scroll offset is
                // positive down for content movement.
                events.push(InputEvent::Scroll {
                    position: state.cursor,
                    delta_x: -delta_x,
                    delta_y: -delta_y,
                });
            }
            WindowEvent::DroppedFile(path) => {
                events.push(InputEvent::FileDropped {
                    position: state.cursor,
                    path: path.to_string_lossy().into_owned(),
                });
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                state.modifiers = modifiers.state();
            }
            WindowEvent::Focused(focused) => {
                if focused {
                    state.reset_caret_blink(Instant::now());
                    redraw = true;
                } else {
                    state.modifiers = ModifiersState::empty();
                }
            }
            WindowEvent::Ime(ime) => match ime {
                Ime::Commit(text) => events.push(InputEvent::ImeCommit { text }),
                // Forward empty preedits too: winit emits an empty preedit to
                // cancel an active composition.
                Ime::Preedit(text, _) => events.push(InputEvent::ImePreedit { text }),
                _ => {}
            },
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let modifiers = map_modifiers(state.modifiers);
                if let Some((key, text)) = map_key(&event.logical_key) {
                    events.push(InputEvent::KeyPress {
                        key,
                        modifiers,
                        text,
                    });
                }
            }
            _ => {}
        }

        if !events.is_empty() {
            let only_pointer_move =
                events.len() == 1 && matches!(events.first(), Some(InputEvent::PointerMove { .. }));
            let only_scroll = events
                .iter()
                .all(|event| matches!(event, InputEvent::Scroll { .. }));
            let scroll_before = only_scroll.then(|| state.renderer.input.scroll_offsets.clone());
            let before_move = only_pointer_move.then(|| {
                (
                    state.renderer.input.hovered.clone(),
                    state.renderer.input.pressed.clone(),
                    state.renderer.input.focused.clone(),
                    state.renderer.motion_active(),
                )
            });
            let mut dispatched = Vec::new();
            for event in events {
                dispatched.extend(state.renderer.handle_event(event, &state.layout));
            }
            if let Some(picker) = self.options.on_file_picker.clone() {
                let upload_activation = dispatched.iter().any(|event| {
                    event.role == Role::Upload
                        && matches!(
                            event.action,
                            trel_core::Action::Click
                                | trel_core::Action::Press
                                | trel_core::Action::Select
                        )
                });
                if upload_activation {
                    let position = dispatched
                        .iter()
                        .find(|event| event.role == Role::Upload)
                        .and_then(|event| state.layout.boxes.get(&event.node_id))
                        .map(|layout_box| layout_box.rect.center())
                        .unwrap_or_else(|| {
                            Point::new(
                                state.logical_size().width / 2.0,
                                state.logical_size().height / 2.0,
                            )
                        });
                    let paths = picker();
                    if !paths.is_empty() {
                        dispatched.extend(state.renderer.handle_event(
                            InputEvent::FilesDropped { position, paths },
                            &state.layout,
                        ));
                    }
                }
            }
            state.reset_caret_blink(Instant::now());
            if let Some((hovered, pressed, focused, motion)) = before_move.as_ref() {
                let changed = hovered != &state.renderer.input.hovered
                    || pressed != &state.renderer.input.pressed
                    || focused != &state.renderer.input.focused
                    || *motion != state.renderer.motion_active();
                redraw = changed || !dispatched.is_empty();
            }
            let had_dispatched = !dispatched.is_empty();
            if had_dispatched {
                if let Some(controller) = self.controller.as_deref_mut() {
                    let size = state.logical_size();
                    let scale = normalized_scale(state.scale_factor);
                    for event in &dispatched {
                        if let Some(callback) = action_callback.clone() {
                            callback(event.clone());
                        }
                        let mut host = ControlHost::new(
                            &mut state.renderer,
                            &mut state.layout,
                            Some(state.window.clone()),
                            size,
                            scale,
                        );
                        controller.on_action(event, &mut host);
                    }
                } else if let Some(updater_fn) = updater.as_mut() {
                    for event in &dispatched {
                        if let Some(callback) = action_callback.clone() {
                            callback(event.clone());
                        }
                        updater_fn(app_tree, event);
                    }
                    state.renderer.set_tree(app_tree.clone());
                } else if let Some(callback) = action_callback {
                    for event in dispatched {
                        callback(event);
                    }
                }
                state.rebuild_layout();
                state.sync_ime();
                state.refresh_a11y_tree();
            }
            if !only_scroll || had_dispatched {
                state.sync_ime();
            }
            if !only_pointer_move {
                let scroll_changed = scroll_before
                    .is_some_and(|before| before != state.renderer.input.scroll_offsets);
                redraw = !only_scroll || scroll_changed || had_dispatched;
            }
        }
        if render_now {
            self.redraw();
        } else if redraw {
            state.mark_dirty();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Access(event) => self.handle_access_event(event),
            UserEvent::Control { line, reply } => {
                let Some(state) = self.state.as_mut() else {
                    let _ = reply.send((
                        "{\"ok\":false,\"error\":{\"code\":\"protocol/unavailable\",\"message\":\"native window is not ready\"}}".to_string(),
                        false,
                    ));
                    return;
                };
                let Some(controller) = self.controller.as_deref_mut() else {
                    let _ = reply.send((
                        "{\"ok\":false,\"error\":{\"code\":\"protocol/unavailable\",\"message\":\"native control is not available\"}}".to_string(),
                        false,
                    ));
                    return;
                };
                let size = state.logical_size();
                let scale = normalized_scale(state.scale_factor);
                let (response, shutdown) = {
                    let mut host = ControlHost::new(
                        &mut state.renderer,
                        &mut state.layout,
                        Some(state.window.clone()),
                        size,
                        scale,
                    );
                    controller.on_control(&line, &mut host)
                };
                state.rebuild_layout();
                state.sync_ime();
                state.refresh_a11y_tree();
                if !shutdown {
                    state.mark_dirty();
                }
                let _ = reply.send((response, shutdown));
                if shutdown {
                    controller.on_shutdown();
                    event_loop.exit();
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // On-demand, frame-paced rendering: high-frequency wheel events only
        // mark the window dirty; at most one frame is requested per display
        // interval. Idle windows wait for events. While a motion transition is
        // in flight schedule animation frames, and while an editable node is
        // focused wake at the next caret blink boundary.
        let Some(state) = self.state.as_mut() else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };
        let now = Instant::now();
        let mut deadline: Option<Instant> = None;
        if state.renderer.motion_active()
            || self
                .controller
                .as_ref()
                .is_some_and(|controller| controller.wants_animation())
        {
            state.request_redraw();
        }
        if state.focused_editable() {
            let elapsed = now
                .saturating_duration_since(state.last_caret_activity)
                .as_secs_f32();
            let visible = motion::caret_visible_at(elapsed, true);
            if visible != state.last_caret_visible {
                state.request_redraw();
            }
            if let Some(delay) = motion::next_caret_flip(elapsed, true) {
                let blink_at = now + Duration::from_secs_f32(delay);
                deadline = Some(deadline.map_or(blink_at, |current| current.min(blink_at)));
            }
        }
        match deadline {
            Some(deadline) => event_loop.set_control_flow(ControlFlow::WaitUntil(deadline)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}

fn map_mouse_button(button: MouseButton) -> Option<PointerButton> {
    match button {
        MouseButton::Left => Some(PointerButton::Primary),
        MouseButton::Right => Some(PointerButton::Secondary),
        MouseButton::Middle => Some(PointerButton::Middle),
        _ => None,
    }
}

fn map_modifiers(modifiers: ModifiersState) -> Modifiers {
    Modifiers {
        shift: modifiers.shift_key(),
        ctrl: modifiers.control_key(),
        alt: modifiers.alt_key(),
        meta: modifiers.super_key(),
    }
}

fn map_key(key: &WinitKey) -> Option<(TrelKey, Option<String>)> {
    match key {
        WinitKey::Named(NamedKey::Tab) => Some((TrelKey::Tab, None)),
        WinitKey::Named(NamedKey::Enter) => Some((TrelKey::Enter, None)),
        WinitKey::Named(NamedKey::Escape) => Some((TrelKey::Escape, None)),
        WinitKey::Named(NamedKey::Backspace) => Some((TrelKey::Backspace, None)),
        WinitKey::Named(NamedKey::Delete) => Some((TrelKey::Delete, None)),
        WinitKey::Named(NamedKey::ArrowLeft) => Some((TrelKey::ArrowLeft, None)),
        WinitKey::Named(NamedKey::ArrowRight) => Some((TrelKey::ArrowRight, None)),
        WinitKey::Named(NamedKey::ArrowUp) => Some((TrelKey::ArrowUp, None)),
        WinitKey::Named(NamedKey::ArrowDown) => Some((TrelKey::ArrowDown, None)),
        WinitKey::Named(NamedKey::Home) => Some((TrelKey::Home, None)),
        WinitKey::Named(NamedKey::End) => Some((TrelKey::End, None)),
        WinitKey::Named(NamedKey::PageUp) => Some((TrelKey::PageUp, None)),
        WinitKey::Named(NamedKey::PageDown) => Some((TrelKey::PageDown, None)),
        WinitKey::Named(NamedKey::Space) => Some((TrelKey::Character(' '), Some(" ".into()))),
        WinitKey::Character(text) => text
            .chars()
            .next()
            .map(|character| (TrelKey::Character(character), Some(text.to_string()))),
        _ => None,
    }
}

/// Runs a native window driven by the wgpu renderer until the window closes.
///
/// `tree` is the initial semantic tree. [`RenderOptions::on_action`] is
/// notified of semantic actions emitted by input/accessibility events, but
/// this blocking entry point does not mutate or rebuild the renderer tree; a
/// host that needs live updates drives [`NativeRenderer`] through its own
/// window event loop or runtime integration.
pub fn run(tree: SemanticTree, options: RenderOptions) -> Result<(), PlatformError> {
    run_application(tree, options, None, None)
}

/// Runs a native window whose semantic tree can be rebuilt in response to
/// input/accessibility actions.
///
/// `updater` is called with the current tree and each emitted [`ActionEvent`]
/// (after [`RenderOptions::on_action`] when both are configured). When the
/// updater mutates the tree, the renderer installs the new tree, reconciles
/// renderer-local drafts, rebuilds layout and requests a redraw. This is the
/// entry point used by the interactive gallery example.
pub fn run_dynamic<F>(
    tree: SemanticTree,
    options: RenderOptions,
    updater: F,
) -> Result<(), PlatformError>
where
    F: FnMut(&mut SemanticTree, &ActionEvent) + 'static,
{
    run_application(tree, options, Some(Box::new(updater)), None)
}

/// Runs a native window driven by a [`NativeController`] (live control
/// bridge, virtual cursor choreography and deterministic recording hosts).
pub fn run_controller(
    controller: Box<dyn NativeController>,
    options: RenderOptions,
) -> Result<(), PlatformError> {
    let tree = controller.initial_tree();
    run_application(tree, options, None, Some(controller))
}

fn run_application(
    tree: SemanticTree,
    options: RenderOptions,
    updater: Option<TreeUpdater>,
    controller: Option<Box<dyn NativeController>>,
) -> Result<(), PlatformError> {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(PlatformError::from)?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let mut app = Application {
        tree,
        options,
        proxy,
        state: None,
        startup_error: None,
        updater,
        controller,
    };
    event_loop.run_app(&mut app).map_err(PlatformError::from)?;
    if let Some(error) = app.startup_error {
        return Err(error);
    }
    Ok(())
}

/// Helper for hosts that want to run a tree using the built-in light/dark
/// Trel Zinc theme selection.
pub fn run_with_scheme(tree: SemanticTree, scheme: ColorScheme) -> Result<(), PlatformError> {
    run(
        tree,
        RenderOptions {
            scheme,
            ..RenderOptions::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_to_logical_divides_by_scale_factor() {
        assert_eq!(physical_to_logical(200.0, 2.0), 100.0);
        assert_eq!(physical_to_logical(150.0, 1.5), 100.0);
        assert_eq!(physical_to_logical(42.0, 1.0), 42.0);
        // Invalid scales and coordinates fall back safely.
        assert_eq!(physical_to_logical(42.0, 0.0), 42.0);
        assert_eq!(physical_to_logical(42.0, -1.0), 42.0);
        assert_eq!(physical_to_logical(f64::NAN, 2.0), 0.0);
    }

    #[test]
    fn scroll_delta_scales_pixel_delta_but_not_line_delta() {
        let pixel = MouseScrollDelta::PixelDelta(PhysicalPosition::new(40.0, -80.0));
        assert_eq!(scroll_delta_logical(pixel, 2.0), (20.0, -40.0));
        let line = MouseScrollDelta::LineDelta(1.0, -2.0);
        assert_eq!(scroll_delta_logical(line, 2.0), (24.0, -48.0));
    }

    #[test]
    fn ime_roles_match_editable_inputs_and_respect_state() {
        for role in [
            Role::TextInput,
            Role::Search,
            Role::NumberInput,
            Role::MaskedInput,
            Role::TagInput,
            Role::OtpInput,
            Role::Textarea,
            Role::RichText,
            Role::Combobox,
            Role::MultiSelect,
            Role::DatePicker,
            Role::TimePicker,
            Role::ColorPicker,
        ] {
            assert!(is_ime_editable_role(role), "{role:?} should allow IME");
        }
        assert!(!is_ime_editable_role(Role::Button));
        assert!(!is_ime_editable_role(Role::Text));
        let editable = trel_core::Node::new("name", Role::TextInput, "Name");
        assert!(is_ime_editable_node(&editable));
        let disabled = trel_core::Node::new("name", Role::TextInput, "Name").enabled(false);
        assert!(!is_ime_editable_node(&disabled));
        let read_only = trel_core::Node::new("name", Role::TextInput, "Name").with_state(
            trel_core::NodeState {
                read_only: true,
                ..trel_core::NodeState::default()
            },
        );
        assert!(!is_ime_editable_node(&read_only));
    }

    #[test]
    fn render_options_default_scale_factor_follows_window() {
        let options = RenderOptions::default();
        assert_eq!(options.scale_factor, None);
        assert!(!options.allow_local_images);
        assert_eq!(options.asset_root, None);
    }

    #[test]
    fn map_key_covers_paging_and_editing_keys() {
        assert_eq!(
            map_key(&WinitKey::Named(NamedKey::PageUp)).map(|(key, _)| key),
            Some(TrelKey::PageUp)
        );
        assert_eq!(
            map_key(&WinitKey::Named(NamedKey::PageDown)).map(|(key, _)| key),
            Some(TrelKey::PageDown)
        );
        assert_eq!(
            map_key(&WinitKey::Named(NamedKey::Escape)).map(|(key, _)| key),
            Some(TrelKey::Escape)
        );
        let (key, text) = map_key(&WinitKey::Character("c".into())).expect("character");
        assert_eq!(key, TrelKey::Character('c'));
        assert_eq!(text.as_deref(), Some("c"));
    }

    #[test]
    fn frame_delta_is_clamped_for_motion_steps() {
        assert_eq!(clamped_frame_delta(0.016), 0.016f32);
        assert_eq!(clamped_frame_delta(0.25), 0.1);
        assert_eq!(clamped_frame_delta(-1.0), 0.0);
        assert_eq!(clamped_frame_delta(f64::NAN), 0.0);
        assert_eq!(clamped_frame_delta(f64::INFINITY), 0.0);
    }

    fn test_layout_box(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        clip: Option<crate::types::Rect>,
        scroll: crate::types::Point,
    ) -> crate::layout::LayoutBox {
        crate::layout::LayoutBox {
            rect: crate::types::Rect::new(x, y, width, height),
            content_rect: crate::types::Rect::new(x, y, width, height),
            clip,
            scroll_offset: scroll,
        }
    }

    #[test]
    fn ime_cursor_area_applies_scroll_clip_and_scale() {
        let tree = SemanticTree::new(trel_core::Node::new("root", Role::Window, "Demo").child(
            trel_core::Node::new("scroll", Role::Scroll, "Form").child(trel_core::Node::new(
                "input",
                Role::TextInput,
                "Name",
            )),
        ));
        let mut boxes = HashMap::new();
        let clip = crate::types::Rect::new(0.0, 0.0, 200.0, 100.0);
        boxes.insert(
            "root".to_string(),
            test_layout_box(0.0, 0.0, 300.0, 200.0, None, crate::types::Point::ZERO),
        );
        boxes.insert(
            "scroll".to_string(),
            test_layout_box(
                0.0,
                0.0,
                200.0,
                100.0,
                None,
                crate::types::Point::new(0.0, 40.0),
            ),
        );
        boxes.insert(
            "input".to_string(),
            test_layout_box(
                10.0,
                120.0,
                150.0,
                30.0,
                Some(clip),
                crate::types::Point::ZERO,
            ),
        );
        let mut layout = crate::layout::LayoutResult {
            viewport: crate::types::Size::new(300.0, 200.0),
            boxes: boxes.clone(),
            order: vec![
                "root".to_string(),
                "scroll".to_string(),
                "input".to_string(),
            ],
            stats: Default::default(),
            virtual_metrics: Default::default(),
        };
        // Painted y = 120 - 40 = 80, clipped to [0, 100] -> 80..100.
        let area = ime_cursor_area(&tree, &layout, "input", 2.0).expect("ime area");
        assert_eq!(area, (20.0, 160.0, 300.0, 40.0));

        boxes.insert(
            "input".to_string(),
            test_layout_box(
                10.0,
                60.0,
                150.0,
                30.0,
                Some(clip),
                crate::types::Point::ZERO,
            ),
        );
        layout.boxes = boxes;
        let area = ime_cursor_area(&tree, &layout, "input", 1.0).expect("ime area");
        assert_eq!(area, (10.0, 20.0, 150.0, 30.0));
    }

    #[test]
    fn ime_cursor_area_ignores_scroll_ancestors_above_overlay() {
        let tree = SemanticTree::new(trel_core::Node::new("root", Role::Window, "Demo").child(
            trel_core::Node::new("scroll", Role::Scroll, "Page").child(
                trel_core::Node::new("dialog", Role::Dialog, "Edit").child(trel_core::Node::new(
                    "input",
                    Role::TextInput,
                    "Name",
                )),
            ),
        ));
        let mut boxes = HashMap::new();
        boxes.insert(
            "root".to_string(),
            test_layout_box(0.0, 0.0, 400.0, 300.0, None, crate::types::Point::ZERO),
        );
        boxes.insert(
            "scroll".to_string(),
            test_layout_box(
                0.0,
                0.0,
                200.0,
                100.0,
                None,
                crate::types::Point::new(0.0, 900.0),
            ),
        );
        boxes.insert(
            "dialog".to_string(),
            test_layout_box(50.0, 80.0, 200.0, 120.0, None, crate::types::Point::ZERO),
        );
        boxes.insert(
            "input".to_string(),
            test_layout_box(70.0, 100.0, 150.0, 30.0, None, crate::types::Point::ZERO),
        );
        let layout = crate::layout::LayoutResult {
            viewport: crate::types::Size::new(400.0, 300.0),
            boxes,
            order: vec![
                "root".to_string(),
                "scroll".to_string(),
                "dialog".to_string(),
                "input".to_string(),
            ],
            stats: Default::default(),
            virtual_metrics: Default::default(),
        };
        let area = ime_cursor_area(&tree, &layout, "input", 1.0).expect("ime area");
        assert_eq!(area, (70.0, 100.0, 150.0, 30.0));
    }
}
