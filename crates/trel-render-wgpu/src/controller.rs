//! Native window controller hook used by live control, virtual cursor
//! choreography and deterministic recording hosts.

use std::sync::Arc;

use winit::window::Window;

use crate::input::{ActionEvent, InputEvent};
use crate::layout::LayoutResult;
use crate::platform::HostEventSender;
use crate::renderer::{NativeRenderer, NodeBounds};
use crate::scene::Scene;
use crate::theme::{ColorScheme, WgpuTheme};
use crate::types::{Point, Size};

/// Host services exposed to a [`NativeController`] while it runs inside the
/// native window event loop (or an offscreen deterministic runner).
pub struct ControlHost<'a> {
    pub(crate) renderer: &'a mut NativeRenderer,
    pub(crate) layout: &'a mut LayoutResult,
    pub(crate) window: Option<Arc<Window>>,
    pub(crate) size: Size,
    pub(crate) scale_factor: f32,
}

impl<'a> ControlHost<'a> {
    pub(crate) fn new(
        renderer: &'a mut NativeRenderer,
        layout: &'a mut LayoutResult,
        window: Option<Arc<Window>>,
        size: Size,
        scale_factor: f32,
    ) -> Self {
        Self {
            renderer,
            layout,
            window,
            size,
            scale_factor,
        }
    }

    pub fn renderer(&self) -> &NativeRenderer {
        self.renderer
    }

    pub fn renderer_mut(&mut self) -> &mut NativeRenderer {
        self.renderer
    }

    pub fn layout(&self) -> &LayoutResult {
        self.layout
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    pub fn refresh_layout(&mut self) {
        *self.layout = self.renderer.layout(self.size);
    }

    pub fn sync_tree(&mut self, tree: trel_core::SemanticTree) {
        self.renderer.set_tree(tree);
        self.refresh_layout();
    }

    pub fn dispatch_input(&mut self, event: InputEvent) -> Vec<ActionEvent> {
        let actions = self.renderer.handle_event(event, self.layout);
        self.refresh_layout();
        actions
    }

    pub fn locate(&self, node_id: &str) -> Option<NodeBounds> {
        self.renderer.locate_node(self.layout, node_id)
    }

    pub fn locate_center(&self, node_id: &str) -> Option<Point> {
        self.locate(node_id)
            .filter(|bounds| bounds.visible && !bounds.occluded)
            .map(|bounds| bounds.center)
    }

    pub fn set_scheme(&mut self, scheme: ColorScheme) {
        self.renderer.set_scheme(scheme);
        self.refresh_layout();
    }

    pub fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

/// Per-window controller owned by the platform shell. Implementations live in
/// the secure host layer (for example the session automation module).
pub trait NativeController: 'static {
    /// Current semantic tree used to seed the renderer.
    fn initial_tree(&self) -> trel_core::SemanticTree;

    /// Applies one semantic action emitted by real or virtual input.
    fn on_action(&mut self, event: &ActionEvent, host: &mut ControlHost<'_>);

    /// Handles one serialized `trel-proto` request line. Returns the serialized
    /// response and whether a shutdown was requested.
    fn on_control(&mut self, line: &str, host: &mut ControlHost<'_>) -> (String, bool);

    /// Advances choreography/animation state by `dt` seconds before the frame
    /// is built. Returns whether another animation frame is still needed.
    fn tick(&mut self, dt: f32, host: &mut ControlHost<'_>);

    /// Appends presentation-only overlays (virtual cursor, ripple) after the
    /// semantic scene has been built.
    fn decorate(&mut self, scene: &mut Scene, layout: &LayoutResult, theme: &WgpuTheme);

    /// Whether choreography or presentation effects still need redraws.
    fn wants_animation(&self) -> bool;

    /// Called once the native window and event-loop proxy are ready.
    fn on_ready(&mut self, sender: HostEventSender, host: &ControlHost<'_>);

    /// Called after a scene was built for a live frame; used by live recording.
    fn on_frame(&mut self, _scene: &Scene, _renderer: &mut NativeRenderer, _scale: f32) {}

    /// Called when the window/controller shuts down.
    fn on_shutdown(&mut self) {}
}
