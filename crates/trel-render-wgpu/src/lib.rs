//! `trel-render-wgpu`: self-hosted native renderer for Trel semantic trees.

pub mod a11y;
pub mod automation;
pub mod content;
pub mod controller;
pub mod gallery;
pub mod geometry;
pub mod icons;
pub mod input;
pub mod layout;
pub mod motion;
pub mod overlay;
pub mod paint;
pub mod platform;
pub mod recorder;
pub mod renderer;
pub mod role_matrix;
pub mod scene;
pub mod snapshot;
pub mod text;
pub mod theme;
pub mod tree;
pub mod types;
pub mod virtualize;

pub use a11y::{node_id_for, AccessibilityTree};
pub use automation::{
    enqueue_demo_script, run_demo_script, Choreographer, ControlServerConfig, DemoRecordOptions,
    DemoScript, DemoStep, SessionHost, UiEvent, UiTask, VirtualCursor,
};
pub use controller::{ControlHost, NativeController};
pub use input::{ActionEvent, InputEvent, InputState, Key, Modifiers, PointerButton};
pub use layout::{LayoutBox, LayoutEngine, LayoutResult, LayoutStats};
pub use overlay::{
    is_dismissable_role, is_modal_role, is_overlay_role, overlay_entries, top_dismissable,
    top_modal, z_order, OverlayEntry, OverlayPlacement, OverlaySide,
};
pub use paint::{render_scene_to_image, PaintError, PaintStats, RgbaImage, WgpuRenderer};
pub use platform::{run, run_controller, run_dynamic, HostEventSender, PlatformError};
pub use recorder::{FrameRecorder, RecordOptions, RecordOutput};
pub use renderer::{ActionCallback, FilePickerCallback, NativeRenderer, NodeBounds, RenderOptions};
pub use role_matrix::{
    all_role_parity, role_matrix_complete, role_parity, RoleParity, RoleStatus, RoleWave,
};
pub use scene::{Scene, SceneBuilder, SceneCommand, SceneOptions};
pub use snapshot::{
    fixtures, render_fixture, role_sample_node, role_sample_tree, role_sheets,
    verify_fixture_has_ink, Fixture,
};
pub use text::{TextEngine, TextImage, TextMetrics, TextStyleSpec};
pub use theme::{ColorScheme, FontRole, WgpuTheme};
pub use tree::{TreeReconciler, TreeStats};
pub use types::{Color, PathCommand, PathOp, Point, Radii, Rect, Size};
pub use virtualize::{compute_virtual_metrics, item_top, scroll_to_index, VirtualMetrics};
