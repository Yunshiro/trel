//! Live control, virtual cursor choreography, deterministic demo playback and
//! offscreen recording built on top of `trel-runtime` + `trel-proto`.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use trel_core::{Action, Role, SemanticTree, UserError};
use trel_proto::{LineServer, ProtocolContext};
use trel_runtime::{App, Session};
use trel_theme::Theme;

use crate::controller::{ControlHost, NativeController};
use crate::input::{ActionEvent, InputEvent, Key, Modifiers, PointerButton};
use crate::layout::LayoutResult;
use crate::paint::WgpuRenderer;
use crate::platform::HostEventSender;
use crate::recorder::{validate_record_path, FrameRecorder, RecordOptions, RecordOutput};
use crate::renderer::{NativeRenderer, NodeBounds};
use crate::scene::{Scene, SceneCommand};
use crate::theme::{ColorScheme, WgpuTheme};
use crate::types::{Color, PathCommand, PathOp, Point, Rect, Size};

// ---------------------------------------------------------------------------
// Virtual cursor
// ---------------------------------------------------------------------------

const RIPPLE_DURATION: f32 = 0.45;

#[derive(Clone, Copy, Debug)]
struct Ripple {
    origin: Point,
    elapsed: f32,
}

/// Presentation-only pointer overlay and click ripples.
#[derive(Clone, Debug, Default)]
pub struct VirtualCursor {
    pub visible: bool,
    pub position: Point,
    pub pressed: bool,
    ripples: Vec<Ripple>,
}

impl VirtualCursor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn set_position(&mut self, point: Point) {
        self.position = point;
    }

    pub fn advance(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for ripple in &mut self.ripples {
            ripple.elapsed += dt;
        }
        self.ripples
            .retain(|ripple| ripple.elapsed < RIPPLE_DURATION);
    }

    pub fn start_ripple(&mut self, origin: Point) {
        self.ripples.push(Ripple {
            origin,
            elapsed: 0.0,
        });
        if self.ripples.len() > 8 {
            self.ripples.remove(0);
        }
    }

    pub fn is_active(&self) -> bool {
        !self.ripples.is_empty()
    }

    /// Appends cursor + ripple commands to the top of the scene.
    pub fn decorate(&self, scene: &mut Scene) {
        for ripple in &self.ripples {
            let t = (ripple.elapsed / RIPPLE_DURATION).clamp(0.0, 1.0);
            if t >= 1.0 {
                continue;
            }
            let radius = 6.0 + 22.0 * t;
            let alpha = (1.0 - t) * (1.0 - t) * 0.38;
            let color = Color::new(0.23, 0.51, 0.96, alpha);
            let origin = ripple.origin;
            let rect = Rect::new(
                origin.x - radius - 2.0,
                origin.y - radius - 2.0,
                (radius + 2.0) * 2.0,
                (radius + 2.0) * 2.0,
            );
            let k = 0.552_284_8 * radius;
            let ops = vec![
                PathOp::MoveTo(Point::new(origin.x + radius, origin.y)),
                PathOp::CubicTo {
                    c1: Point::new(origin.x + radius, origin.y + k),
                    c2: Point::new(origin.x + k, origin.y + radius),
                    to: Point::new(origin.x, origin.y + radius),
                },
                PathOp::CubicTo {
                    c1: Point::new(origin.x - k, origin.y + radius),
                    c2: Point::new(origin.x - radius, origin.y + k),
                    to: Point::new(origin.x - radius, origin.y),
                },
                PathOp::CubicTo {
                    c1: Point::new(origin.x - radius, origin.y - k),
                    c2: Point::new(origin.x - k, origin.y - radius),
                    to: Point::new(origin.x, origin.y - radius),
                },
                PathOp::CubicTo {
                    c1: Point::new(origin.x + k, origin.y - radius),
                    c2: Point::new(origin.x + radius, origin.y - k),
                    to: Point::new(origin.x + radius, origin.y),
                },
                PathOp::Close,
            ];
            scene.commands.push(SceneCommand::Path(PathCommand {
                rect,
                ops,
                fill: None,
                stroke: Some((2.0, color)),
                clip: None,
                z_index: 2990,
                opacity: 1.0,
            }));
        }
        if !self.visible {
            return;
        }
        let p = self.position;
        let scale = if self.pressed { 0.92 } else { 1.0 };
        let points = [
            (0.0, 0.0),
            (0.0, 17.0),
            (4.6, 12.8),
            (7.8, 20.4),
            (10.8, 19.2),
            (7.6, 11.6),
            (13.0, 11.6),
        ];
        let mut ops = Vec::with_capacity(points.len() + 1);
        for (index, (x, y)) in points.into_iter().enumerate() {
            let point = Point::new(p.x + x * scale, p.y + y * scale);
            if index == 0 {
                ops.push(PathOp::MoveTo(point));
            } else {
                ops.push(PathOp::LineTo(point));
            }
        }
        ops.push(PathOp::Close);
        let rect = Rect::new(p.x - 2.0, p.y - 2.0, 18.0, 25.0);
        scene.commands.push(SceneCommand::Path(PathCommand {
            rect,
            ops,
            fill: Some(Color::new(1.0, 1.0, 1.0, 1.0)),
            stroke: Some((1.5, Color::new(0.06, 0.06, 0.07, 0.96))),
            clip: None,
            z_index: 3000,
            opacity: 1.0,
        }));
        if self.pressed {
            let dot = Rect::new(p.x - 3.0, p.y - 3.0, 6.0, 6.0);
            scene
                .commands
                .push(SceneCommand::Rect(crate::scene::RectCommand {
                    rect: dot,
                    radii: crate::types::Radii::uniform(3.0),
                    fill: Some(Color::new(0.23, 0.51, 0.96, 0.85)),
                    border: None,
                    shadow: None,
                    opacity: 1.0,
                    clip: None,
                    z_index: 3001,
                }));
        }
    }
}

// ---------------------------------------------------------------------------
// Choreographer
// ---------------------------------------------------------------------------

/// High-level automation task queued by control commands or demo scripts.
#[derive(Clone, Debug)]
pub enum UiTask {
    Wait {
        ms: u32,
    },
    Move {
        target: String,
        duration_ms: u32,
    },
    Click {
        target: String,
        move_ms: u32,
        hold_ms: u32,
    },
    Type {
        text: String,
        cps: f32,
    },
    Scroll {
        target: Option<String>,
        dy: f32,
        duration_ms: u32,
    },
    Theme {
        scheme: ColorScheme,
    },
    Act {
        node: String,
        action: String,
        arg: Option<String>,
    },
    Invoke {
        intent: String,
        input: Value,
    },
}

#[derive(Clone, Debug)]
pub enum UiEvent {
    PointerMove(Point),
    PointerDown(Point),
    PointerUp(Point),
    Scroll {
        position: Point,
        delta_y: f32,
    },
    KeyChar(char),
    Theme(ColorScheme),
    Act {
        node: String,
        action: String,
        arg: Option<String>,
    },
    Invoke {
        intent: String,
        input: Value,
    },
}

#[derive(Clone, Debug)]
enum ActiveTask {
    Move {
        target: String,
        duration_ms: f32,
        elapsed: f32,
        start: Option<Point>,
        end: Option<Point>,
        resolved: bool,
    },
    Click {
        target: String,
        move_ms: f32,
        hold_ms: f32,
        phase: u8,
        elapsed: f32,
        start: Option<Point>,
        end: Option<Point>,
        resolved: bool,
    },
    Type {
        chars: Vec<char>,
        cps: f32,
        elapsed: f32,
        index: usize,
    },
    Scroll {
        target: Option<String>,
        dy: f32,
        duration_ms: f32,
        elapsed: f32,
        sent: f32,
        position: Option<Point>,
    },
    Wait {
        ms: f32,
        elapsed: f32,
    },
}

/// Sequential UI task scheduler driven by real time (live window) or fixed
/// step time (deterministic offscreen recording).
#[derive(Clone, Debug, Default)]
pub struct Choreographer {
    queue: VecDeque<UiTask>,
    active: Option<ActiveTask>,
}

impl Choreographer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, task: UiTask) {
        self.queue.push_back(task);
    }

    pub fn extend<I: IntoIterator<Item = UiTask>>(&mut self, tasks: I) {
        self.queue.extend(tasks);
    }

    pub fn pending(&self) -> usize {
        self.queue.len() + usize::from(self.active.is_some())
    }

    pub fn is_idle(&self) -> bool {
        self.active.is_none() && self.queue.is_empty()
    }

    /// Advances the queue by `dt_ms` and applies tasks to the cursor/events.
    pub fn advance(
        &mut self,
        dt_ms: f32,
        cursor: &mut VirtualCursor,
        resolve: &mut dyn FnMut(&str) -> Option<Point>,
    ) -> Vec<UiEvent> {
        let mut events = Vec::new();
        let mut remaining = if dt_ms.is_finite() {
            dt_ms.max(0.0)
        } else {
            0.0
        };
        let mut guard = 0usize;
        while guard < 4096 {
            guard += 1;
            if self.active.is_none() {
                let Some(task) = self.queue.pop_front() else {
                    break;
                };
                match task {
                    UiTask::Theme { scheme } => {
                        events.push(UiEvent::Theme(scheme));
                        break;
                    }
                    UiTask::Act { node, action, arg } => {
                        events.push(UiEvent::Act { node, action, arg });
                        break;
                    }
                    UiTask::Invoke { intent, input } => {
                        events.push(UiEvent::Invoke { intent, input });
                        break;
                    }
                    UiTask::Wait { ms } => {
                        if ms == 0 {
                            continue;
                        }
                        self.active = Some(ActiveTask::Wait {
                            ms: ms as f32,
                            elapsed: 0.0,
                        });
                    }
                    UiTask::Move {
                        target,
                        duration_ms,
                    } => {
                        self.active = Some(ActiveTask::Move {
                            target,
                            duration_ms: duration_ms as f32,
                            elapsed: 0.0,
                            start: None,
                            end: None,
                            resolved: false,
                        });
                    }
                    UiTask::Click {
                        target,
                        move_ms,
                        hold_ms,
                    } => {
                        self.active = Some(ActiveTask::Click {
                            target,
                            move_ms: move_ms as f32,
                            hold_ms: hold_ms.max(1) as f32,
                            phase: 0,
                            elapsed: 0.0,
                            start: None,
                            end: None,
                            resolved: false,
                        });
                    }
                    UiTask::Type { text, cps } => {
                        let chars: Vec<char> = text.chars().collect();
                        if chars.is_empty() {
                            continue;
                        }
                        self.active = Some(ActiveTask::Type {
                            chars,
                            cps: cps.max(0.1),
                            elapsed: 0.0,
                            index: 0,
                        });
                    }
                    UiTask::Scroll {
                        target,
                        dy,
                        duration_ms,
                    } => {
                        self.active = Some(ActiveTask::Scroll {
                            target,
                            dy,
                            duration_ms: duration_ms.max(1) as f32,
                            elapsed: 0.0,
                            sent: 0.0,
                            position: None,
                        });
                    }
                }
            }
            let Some(active) = self.active.as_mut() else {
                continue;
            };
            let before_events = events.len();
            let (consumed, done) = advance_active(active, remaining, &mut events, cursor, resolve);
            remaining = (remaining - consumed).max(0.0);
            if done {
                self.active = None;
                // State-changing events must be applied before resolving the
                // next task's target against the updated layout.
                if events.len() > before_events {
                    break;
                }
            }
            if remaining <= 0.0001 {
                break;
            }
        }
        events
    }
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn advance_active(
    active: &mut ActiveTask,
    dt: f32,
    events: &mut Vec<UiEvent>,
    cursor: &mut VirtualCursor,
    resolve: &mut dyn FnMut(&str) -> Option<Point>,
) -> (f32, bool) {
    match active {
        ActiveTask::Wait { ms, elapsed } => {
            let take = dt.min((*ms - *elapsed).max(0.0));
            *elapsed += take;
            (take, *elapsed >= *ms - 0.0001)
        }
        ActiveTask::Move {
            target,
            duration_ms,
            elapsed,
            start,
            end,
            resolved,
        } => {
            if !*resolved {
                *resolved = true;
                let Some(point) = resolve(target) else {
                    return (0.0, true);
                };
                *start = Some(cursor.position);
                *end = Some(point);
            }
            let Some(point) = *end else {
                return (0.0, true);
            };
            let start = start.unwrap_or(cursor.position);
            if *duration_ms <= 0.0 {
                cursor.position = point;
                events.push(UiEvent::PointerMove(point));
                return (0.0, true);
            }
            let take = dt.min((*duration_ms - *elapsed).max(0.0));
            *elapsed += take;
            let t = ease_in_out(*elapsed / *duration_ms);
            let pos = if *elapsed >= *duration_ms - 0.0001 {
                point
            } else {
                lerp(start, point, t)
            };
            cursor.position = pos;
            events.push(UiEvent::PointerMove(pos));
            (take, *elapsed >= *duration_ms - 0.0001)
        }
        ActiveTask::Click {
            target,
            move_ms,
            hold_ms,
            phase,
            elapsed,
            start,
            end,
            resolved,
        } => {
            if !*resolved {
                *resolved = true;
                let Some(point) = resolve(target) else {
                    return (0.0, true);
                };
                *start = Some(cursor.position);
                *end = Some(point);
            }
            let Some(point) = *end else {
                return (0.0, true);
            };
            let start = start.unwrap_or(cursor.position);
            let mut remaining = dt;
            let mut consumed = 0.0f32;
            for _ in 0..8 {
                match *phase {
                    0 if *move_ms > 0.0 => {
                        if *elapsed == 0.0 {
                            cursor.position = start;
                            events.push(UiEvent::PointerMove(start));
                        }
                        if remaining <= 0.0 {
                            return (consumed, false);
                        }
                        let take = remaining.min((*move_ms - *elapsed).max(0.0));
                        *elapsed += take;
                        remaining -= take;
                        consumed += take;
                        let t = ease_in_out(*elapsed / *move_ms);
                        let pos = if *elapsed >= *move_ms - 0.0001 {
                            point
                        } else {
                            lerp(start, point, t)
                        };
                        cursor.position = pos;
                        events.push(UiEvent::PointerMove(pos));
                        if *elapsed < *move_ms - 0.0001 {
                            return (consumed, false);
                        }
                        *phase = 1;
                        *elapsed = 0.0;
                    }
                    0 => {
                        cursor.position = point;
                        events.push(UiEvent::PointerMove(point));
                        *phase = 1;
                        *elapsed = 0.0;
                    }
                    1 => {
                        let pause = 80.0;
                        if remaining <= 0.0 {
                            return (consumed, false);
                        }
                        let take = remaining.min((pause - *elapsed).max(0.0));
                        *elapsed += take;
                        remaining -= take;
                        consumed += take;
                        if *elapsed < pause - 0.0001 {
                            return (consumed, false);
                        }
                        events.push(UiEvent::PointerDown(point));
                        cursor.pressed = true;
                        *phase = 2;
                        *elapsed = 0.0;
                    }
                    _ => {
                        if remaining <= 0.0 {
                            return (consumed, false);
                        }
                        let take = remaining.min((*hold_ms - *elapsed).max(0.0));
                        *elapsed += take;
                        consumed += take;
                        if *elapsed < *hold_ms - 0.0001 {
                            return (consumed, false);
                        }
                        events.push(UiEvent::PointerUp(point));
                        cursor.pressed = false;
                        cursor.start_ripple(point);
                        return (consumed, true);
                    }
                }
                if remaining <= 0.0001 {
                    return (consumed, false);
                }
            }
            (consumed, false)
        }
        ActiveTask::Type {
            chars,
            cps,
            elapsed,
            index,
        } => {
            let period = 1000.0 / *cps;
            *elapsed += dt;
            while *index < chars.len() && (*index as f32) * period <= *elapsed + 0.0001 {
                events.push(UiEvent::KeyChar(chars[*index]));
                *index += 1;
            }
            (dt, *index >= chars.len())
        }
        ActiveTask::Scroll {
            target,
            dy,
            duration_ms,
            elapsed,
            sent,
            position,
        } => {
            if position.is_none() {
                *position = Some(
                    target
                        .as_deref()
                        .and_then(resolve)
                        .unwrap_or(cursor.position),
                );
            }
            let Some(position) = *position else {
                return (0.0, true);
            };
            let take = dt.min((*duration_ms - *elapsed).max(0.0));
            *elapsed += take;
            let t = ease_in_out(*elapsed / *duration_ms);
            let desired = *dy * t;
            let delta = desired - *sent;
            if delta.abs() > 0.0001 {
                *sent = desired;
                events.push(UiEvent::Scroll {
                    position,
                    delta_y: delta,
                });
            }
            (take, *elapsed >= *duration_ms - 0.0001)
        }
    }
}

// ---------------------------------------------------------------------------
// Control server configuration + live session controller
// ---------------------------------------------------------------------------

/// Configuration for exposing a native window over the local Trel protocol.
#[derive(Clone, Debug)]
pub struct ControlServerConfig {
    pub descriptor_path: PathBuf,
    pub socket_path: PathBuf,
    pub token: String,
}

impl ControlServerConfig {
    /// Creates a config with a private socket/descriptor path and random token.
    pub fn for_project(descriptor_path: impl Into<PathBuf>) -> Self {
        let descriptor_path = descriptor_path.into();
        let descriptor_path = if descriptor_path.is_absolute() {
            descriptor_path
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(descriptor_path)
        };
        // Keep the Unix socket path short (SUN_LEN limit) in the temp dir;
        // the descriptor recorded in the project still references it.
        let suffix = &random_token()[..8];
        let name = format!("trel-native-{}-{suffix}.sock", std::process::id());
        let socket_path = std::env::temp_dir().join(name);
        let token = random_token();
        Self {
            descriptor_path,
            socket_path,
            token,
        }
    }

    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        let token = token.into();
        if !token.trim().is_empty() {
            self.token = token;
        }
        self
    }

    pub fn with_socket_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.socket_path = path.into();
        self
    }
}

fn random_token() -> String {
    let mut bytes = [0u8; 16];
    let mut ok = false;
    if let Ok(mut file) = fs::File::open("/dev/urandom") {
        use std::io::Read;
        ok = file.read_exact(&mut bytes).is_ok();
    }
    if !ok {
        // Fallback for platforms without /dev/urandom: mix OS-seeded
        // RandomState keys with time and pid, matching the CLI token generator.
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id() as u128;
        let mut out = Vec::with_capacity(32);
        let mut counter = 0u64;
        while out.len() < bytes.len() {
            let state = RandomState::new();
            let mut hasher = state.build_hasher();
            hasher.write_u64(counter);
            hasher.write_u128(now);
            hasher.write_u128(pid);
            out.extend_from_slice(&hasher.finish().to_le_bytes());
            counter = counter.wrapping_add(1);
        }
        let len = bytes.len();
        bytes.copy_from_slice(&out[..len]);
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

struct LiveRecording {
    recorder: FrameRecorder,
    painter: WgpuRenderer,
    width: u32,
    height: u32,
    fps: u32,
    accum: f32,
    pending_frames: u32,
}

/// Protocol-backed native session host. Owns the `Session` on the main thread
/// and handles live control, virtual cursor choreography and theme switching.
pub struct SessionHost<A: App> {
    session: Session<A>,
    protocol: ProtocolContext,
    control: Option<ControlServerConfig>,
    server: Option<LineServer>,
    descriptor_written: Option<(PathBuf, String)>,
    control_sender: Option<HostEventSender>,
    cursor: VirtualCursor,
    choreographer: Choreographer,
    live_recording: Option<LiveRecording>,
}

impl<A: App> SessionHost<A> {
    pub fn new(session: Session<A>, control: Option<ControlServerConfig>) -> Self {
        let control = control.map(|mut config| {
            if config.token.trim().is_empty() {
                config.token = random_token();
            }
            config
        });
        let token = control
            .as_ref()
            .map(|config| config.token.clone())
            .unwrap_or_else(|| "local".to_string());
        Self {
            session,
            protocol: ProtocolContext::new(token),
            control,
            server: None,
            descriptor_written: None,
            control_sender: None,
            cursor: VirtualCursor::new(),
            choreographer: Choreographer::new(),
            live_recording: None,
        }
    }

    pub fn session(&self) -> &Session<A> {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut Session<A> {
        &mut self.session
    }

    pub fn cursor(&self) -> &VirtualCursor {
        &self.cursor
    }

    pub fn cursor_mut(&mut self) -> &mut VirtualCursor {
        &mut self.cursor
    }

    pub fn set_cursor_visible(&mut self, visible: bool) {
        self.cursor.set_visible(visible);
    }

    pub fn enqueue(&mut self, task: UiTask) {
        match task {
            UiTask::Type { text, cps } => self.choreographer.push(UiTask::Type { text, cps }),
            other => self.choreographer.push(other),
        }
    }

    pub fn choreographer_mut(&mut self) -> &mut Choreographer {
        &mut self.choreographer
    }

    pub fn is_idle(&self) -> bool {
        self.choreographer.is_idle() && !self.cursor.is_active()
    }

    pub fn pending_tasks(&self) -> usize {
        self.choreographer.pending()
    }

    fn apply_actions(&mut self, actions: Vec<ActionEvent>, host: &mut ControlHost<'_>) {
        for event in actions {
            let result = self
                .session
                .act(&event.node_id, event.action, event.arg.as_deref());
            if result.is_ok() {
                host.sync_tree(self.session.tree().clone());
            }
        }
    }

    pub fn apply_ui_events(&mut self, events: Vec<UiEvent>, host: &mut ControlHost<'_>) {
        for event in events {
            match event {
                UiEvent::PointerMove(point) => {
                    self.cursor.position = point;
                    let actions = host.dispatch_input(InputEvent::PointerMove { position: point });
                    self.apply_actions(actions, host);
                }
                UiEvent::PointerDown(point) => {
                    self.cursor.position = point;
                    self.cursor.pressed = true;
                    let actions = host.dispatch_input(InputEvent::PointerDown {
                        position: point,
                        button: PointerButton::Primary,
                    });
                    self.apply_actions(actions, host);
                }
                UiEvent::PointerUp(point) => {
                    self.cursor.position = point;
                    self.cursor.pressed = false;
                    let actions = host.dispatch_input(InputEvent::PointerUp {
                        position: point,
                        button: PointerButton::Primary,
                    });
                    self.apply_actions(actions, host);
                }
                UiEvent::Scroll { position, delta_y } => {
                    let actions = host.dispatch_input(InputEvent::Scroll {
                        position,
                        delta_x: 0.0,
                        delta_y,
                    });
                    self.apply_actions(actions, host);
                }
                UiEvent::KeyChar(ch) => {
                    let actions = host.dispatch_input(InputEvent::KeyPress {
                        key: Key::Character(ch),
                        modifiers: Modifiers::NONE,
                        text: Some(ch.to_string()),
                    });
                    self.apply_actions(actions, host);
                }
                UiEvent::Theme(scheme) => {
                    host.set_scheme(scheme);
                }
                UiEvent::Act { node, action, arg } => {
                    if let Some(action) = Action::parse(&action) {
                        if self.session.act(&node, action, arg.as_deref()).is_ok() {
                            host.sync_tree(self.session.tree().clone());
                        }
                    }
                }
                UiEvent::Invoke { intent, input } => {
                    if self.session.invoke(&intent, input).is_ok() {
                        host.sync_tree(self.session.tree().clone());
                    }
                }
            }
        }
    }
}

impl<A: App> NativeController for SessionHost<A> {
    fn initial_tree(&self) -> SemanticTree {
        self.session.tree().clone()
    }

    fn on_action(&mut self, event: &ActionEvent, host: &mut ControlHost<'_>) {
        if self
            .session
            .act(&event.node_id, event.action, event.arg.as_deref())
            .is_ok()
        {
            host.sync_tree(self.session.tree().clone());
        }
    }

    fn on_control(&mut self, line: &str, host: &mut ControlHost<'_>) -> (String, bool) {
        let before_rev = self.session.rev();
        let SessionHost {
            session,
            protocol,
            control,
            cursor,
            choreographer,
            live_recording,
            ..
        } = self;
        let (response, shutdown) = protocol.handle_line(session, line, |method, params| {
            handle_visual_command(
                method,
                params,
                control,
                cursor,
                choreographer,
                live_recording,
                host,
            )
        });
        if session.rev() != before_rev {
            host.sync_tree(session.tree().clone());
        }
        host.request_redraw();
        (response, shutdown)
    }

    fn tick(&mut self, dt: f32, host: &mut ControlHost<'_>) {
        self.cursor.advance(dt);
        if let Some(recording) = self.live_recording.as_mut() {
            recording.accum += dt.max(0.0);
            let due = (recording.accum * recording.fps as f32).floor() as u32;
            if due > 0 {
                recording.accum -= due as f32 / recording.fps as f32;
                recording.pending_frames = recording.pending_frames.saturating_add(due.min(4));
            }
        }
        let remaining = self.choreographer.pending();
        if remaining == 0 {
            return;
        }
        let mut resolve = |target: &str| host.locate_center(target);
        let events = self
            .choreographer
            .advance(dt * 1000.0, &mut self.cursor, &mut resolve);
        self.apply_ui_events(events, host);
    }

    fn decorate(&mut self, scene: &mut Scene, _layout: &LayoutResult, _theme: &WgpuTheme) {
        self.cursor.decorate(scene);
    }

    fn wants_animation(&self) -> bool {
        !self.is_idle() || self.live_recording.is_some()
    }

    fn on_frame(&mut self, _scene: &Scene, renderer: &mut NativeRenderer, _scale: f32) {
        let pending = self
            .live_recording
            .as_ref()
            .map(|recording| recording.pending_frames)
            .unwrap_or(0);
        if pending == 0 {
            return;
        }
        let Self {
            live_recording,
            cursor,
            ..
        } = self;
        let Some(recording) = live_recording.as_mut() else {
            return;
        };
        let viewport = Size::new(recording.width as f32, recording.height as f32);
        let (_layout, mut frame_scene) = renderer.build_scene(viewport, 1.0);
        cursor.decorate(&mut frame_scene);
        match recording
            .painter
            .render_to_image(&frame_scene, &mut renderer.text_engine, 1.0)
        {
            Ok(image) => {
                for _ in 0..recording.pending_frames {
                    if let Err(error) = recording.recorder.write_frame(&image) {
                        eprintln!("trel native recording: {error}");
                        break;
                    }
                }
            }
            Err(error) => eprintln!("trel native recording render failed: {error}"),
        }
        recording.pending_frames = 0;
    }

    fn on_ready(&mut self, sender: HostEventSender, _host: &ControlHost<'_>) {
        let Some(config) = self.control.clone() else {
            return;
        };
        if descriptor_is_active_session(&config.descriptor_path) {
            eprintln!(
                "trel native control: refusing to overwrite active session descriptor {}",
                config.descriptor_path.display()
            );
            return;
        }
        if let Some(parent) = config.descriptor_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
                }
            }
        }
        let socket = config.socket_path.to_string_lossy().to_string();
        self.control_sender = Some(sender.clone());
        let sender_for_server = sender;
        match LineServer::spawn(&socket, move |line| {
            sender_for_server.request_line(line).unwrap_or_else(|| {
                (
                    "{\"ok\":false,\"error\":{\"code\":\"protocol/unavailable\",\"message\":\"native window is closed\"}}".to_string(),
                    false,
                )
            })
        }) {
            Ok(server) => {
                self.server = Some(server);
                self.write_descriptor(&config);
            }
            Err(error) => {
                self.control_sender = None;
                eprintln!("trel native control: cannot start control server: {error}");
            }
        }
    }

    fn on_shutdown(&mut self) {
        if let Some(recording) = self.live_recording.take() {
            let _ = recording.recorder.finish();
        }
        if let Some(sender) = self.control_sender.take() {
            sender.cancel();
        }
        self.server.take();
        self.remove_owned_descriptor();
    }
}

impl<A: App> Drop for SessionHost<A> {
    fn drop(&mut self) {
        if let Some(recording) = self.live_recording.take() {
            let _ = recording.recorder.finish();
        }
        if let Some(sender) = self.control_sender.take() {
            sender.cancel();
        }
        self.server.take();
        self.remove_owned_descriptor();
    }
}

impl<A: App> SessionHost<A> {
    fn write_descriptor(&mut self, config: &ControlServerConfig) {
        if let Ok(metadata) = fs::symlink_metadata(&config.descriptor_path) {
            if metadata.file_type().is_symlink() {
                eprintln!(
                    "trel native control: descriptor path is a symlink: {}",
                    config.descriptor_path.display()
                );
                return;
            }
        }
        let socket_value = if cfg!(unix) {
            config.socket_path.to_string_lossy().to_string()
        } else {
            fs::read_to_string(&config.socket_path)
                .unwrap_or_else(|_| config.socket_path.to_string_lossy().to_string())
                .trim()
                .to_string()
        };
        let mut descriptor = json!({
            "pid": std::process::id(),
            "socket": socket_value,
            "token": config.token,
            "kind": "native",
        });
        if !cfg!(unix) {
            descriptor["socket_file"] = json!(config.socket_path.to_string_lossy());
        }
        let text = descriptor.to_string();
        let write_result = {
            use std::io::Write as _;
            let mut options = fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            options
                .open(&config.descriptor_path)
                .and_then(|mut file| file.write_all(text.as_bytes()))
        };
        if let Err(error) = write_result {
            eprintln!(
                "trel native control: cannot write descriptor {}: {error}",
                config.descriptor_path.display()
            );
            return;
        }
        self.descriptor_written = Some((config.descriptor_path.clone(), config.token.clone()));
    }

    fn remove_owned_descriptor(&mut self) {
        let Some((path, token)) = self.descriptor_written.take() else {
            return;
        };
        let owned = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| {
                value
                    .get("token")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .is_some_and(|current| current == token);
        if owned {
            let _ = fs::remove_file(path);
        }
    }
}

fn descriptor_is_active_session(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    let Some(socket) = value.get("socket").and_then(Value::as_str) else {
        return false;
    };
    #[cfg(unix)]
    {
        std::os::unix::net::UnixStream::connect(socket).is_ok()
    }
    #[cfg(not(unix))]
    {
        use std::net::{SocketAddr, TcpStream};
        use std::time::Duration;
        let Ok(addr) = socket.parse::<SocketAddr>() else {
            return false;
        };
        if !addr.ip().is_loopback() {
            return false;
        }
        TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok()
    }
}

fn bounds_to_json(node_id: &str, bounds: &NodeBounds) -> Value {
    let rect_json = |rect: Rect| {
        json!({
            "x": rect.x,
            "y": rect.y,
            "width": rect.width,
            "height": rect.height,
        })
    };
    json!({
        "id": node_id,
        "rect": rect_json(bounds.rect),
        "center": { "x": bounds.center.x, "y": bounds.center.y },
        "visible": bounds.visible,
        "visible_rect": bounds.visible_rect.map(rect_json),
        "clip": bounds.clip.map(rect_json),
        "occluded": bounds.occluded,
        "viewport": {
            "width": bounds.viewport.width,
            "height": bounds.viewport.height,
            "scale_factor": bounds.scale_factor,
        }
    })
}

fn handle_visual_command(
    method: &str,
    params: &Value,
    _control: &Option<ControlServerConfig>,
    cursor: &mut VirtualCursor,
    choreographer: &mut Choreographer,
    live_recording: &mut Option<LiveRecording>,
    host: &mut ControlHost<'_>,
) -> Option<Result<Value, UserError>> {
    let unsupported = || {
        Some(Err(UserError::new(
            "protocol/unsupported",
            format!("method `{method}` is not available in this context"),
        )))
    };
    match method {
        "locate" => Some(locate_command(params, host)),
        "ui_move" => {
            let Some(target) = params.get("target").and_then(Value::as_str) else {
                return Some(Err(
                    UserError::invalid_input("missing `target`").with_field("target")
                ));
            };
            let duration_ms =
                match duration_param(params, &["duration_ms"], 300, MAX_UI_DURATION_MS) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
            cursor.visible = true;
            choreographer.push(UiTask::Move {
                target: target.to_string(),
                duration_ms,
            });
            Some(Ok(
                json!({ "queued": true, "pending": choreographer.pending() }),
            ))
        }
        "ui_click" => {
            let Some(target) = params.get("target").and_then(Value::as_str) else {
                return Some(Err(
                    UserError::invalid_input("missing `target`").with_field("target")
                ));
            };
            let move_ms = match duration_param(
                params,
                &["move_ms", "duration_ms"],
                300,
                MAX_UI_DURATION_MS,
            ) {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            let hold_ms = match duration_param(params, &["hold_ms"], 80, MAX_HOLD_MS) {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
            cursor.visible = true;
            choreographer.push(UiTask::Click {
                target: target.to_string(),
                move_ms,
                hold_ms,
            });
            Some(Ok(
                json!({ "queued": true, "pending": choreographer.pending() }),
            ))
        }
        "ui_type" => {
            let Some(text) = params.get("text").and_then(Value::as_str) else {
                return Some(Err(
                    UserError::invalid_input("missing `text`").with_field("text")
                ));
            };
            let cps = params
                .get("cps")
                .and_then(Value::as_f64)
                .map(|value| value as f32)
                .filter(|value| value.is_finite() && *value > 0.0 && *value <= 1000.0)
                .unwrap_or(20.0);
            cursor.visible = true;
            if let Some(target) = params.get("target").and_then(Value::as_str) {
                choreographer.push(UiTask::Click {
                    target: target.to_string(),
                    move_ms: 240,
                    hold_ms: 60,
                });
            }
            choreographer.push(UiTask::Type {
                text: text.to_string(),
                cps,
            });
            Some(Ok(
                json!({ "queued": true, "pending": choreographer.pending() }),
            ))
        }
        "ui_scroll" => {
            let dy = params
                .get("dy")
                .or_else(|| params.get("delta_y"))
                .and_then(Value::as_f64)
                .map(|value| value as f32)
                .ok_or_else(|| UserError::invalid_input("missing `dy`").with_field("dy"));
            let dy = match dy {
                Ok(value) if value.is_finite() && value != 0.0 => value,
                Ok(_) => {
                    return Some(Err(
                        UserError::invalid_input("`dy` must be non-zero").with_field("dy")
                    ))
                }
                Err(error) => return Some(Err(error)),
            };
            let duration_ms =
                match duration_param(params, &["duration_ms"], 400, MAX_UI_DURATION_MS) {
                    Ok(value) => value,
                    Err(error) => return Some(Err(error)),
                };
            if dy.abs() > 1_000_000.0 {
                return Some(Err(UserError::invalid_input(
                    "`dy` must be within +/-1,000,000",
                )
                .with_field("dy")));
            }
            let target = params
                .get("target")
                .and_then(Value::as_str)
                .map(str::to_string);
            cursor.visible = true;
            choreographer.push(UiTask::Scroll {
                target,
                dy,
                duration_ms,
            });
            Some(Ok(
                json!({ "queued": true, "pending": choreographer.pending() }),
            ))
        }
        "ui_theme" => {
            let Some(raw) = params.get("scheme").and_then(Value::as_str) else {
                return Some(Err(
                    UserError::invalid_input("missing `scheme`").with_field("scheme")
                ));
            };
            let scheme = match raw.to_ascii_lowercase().as_str() {
                "dark" => ColorScheme::Dark,
                "light" => ColorScheme::Light,
                _ => {
                    return Some(Err(UserError::invalid_input(format!(
                        "unknown scheme `{raw}` (expected light or dark)"
                    ))
                    .with_field("scheme")))
                }
            };
            choreographer.push(UiTask::Theme { scheme });
            Some(Ok(
                json!({ "queued": true, "pending": choreographer.pending() }),
            ))
        }
        "record_start" => Some(start_live_recording(params, live_recording)),
        "record_stop" => Some(stop_live_recording(live_recording)),
        "capture" => unsupported(),
        _ => None,
    }
}

fn start_live_recording(
    params: &Value,
    slot: &mut Option<LiveRecording>,
) -> Result<Value, UserError> {
    if slot.is_some() {
        return Err(UserError::new(
            "recording/active",
            "a recording is already in progress",
        ));
    }
    let Some(out) = params.get("out").and_then(Value::as_str) else {
        return Err(UserError::invalid_input("missing `out`").with_field("out"));
    };
    let fps = params.get("fps").and_then(Value::as_u64).unwrap_or(60);
    if !(1..=240).contains(&fps) {
        return Err(UserError::invalid_input("`fps` must be between 1 and 240").with_field("fps"));
    }
    let size = params.get("size").and_then(Value::as_array);
    let (width, height) = match size {
        Some(values) if values.len() == 2 => {
            let width = values[0]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .filter(|value| *value > 0 && *value <= 8192)
                .ok_or_else(|| {
                    UserError::invalid_input("invalid `size` width (1..=8192)").with_field("size")
                })?;
            let height = values[1]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .filter(|value| *value > 0 && *value <= 8192)
                .ok_or_else(|| {
                    UserError::invalid_input("invalid `size` height (1..=8192)").with_field("size")
                })?;
            (width, height)
        }
        Some(_) => {
            return Err(
                UserError::invalid_input("`size` must be [width, height]").with_field("size")
            )
        }
        None => (1920, 1080),
    };
    let output = validate_record_path(Path::new(out))
        .map_err(|error| UserError::invalid_input(error).with_field("out"))?;
    let recorder = FrameRecorder::new(&RecordOptions {
        output: output.clone(),
        width,
        height,
        fps: fps as u32,
        prefer_png: false,
    })
    .map_err(|error| UserError::new("recording/io", error))?;
    let painter = WgpuRenderer::new()
        .map_err(|error| UserError::new("recording/paint", error.to_string()))?;
    *slot = Some(LiveRecording {
        recorder,
        painter,
        width,
        height,
        fps: fps as u32,
        accum: 1.0 / fps as f32,
        pending_frames: 0,
    });
    Ok(json!({
        "recording": true,
        "out": output.to_string_lossy(),
        "size": [width, height],
        "fps": fps,
    }))
}

fn stop_live_recording(slot: &mut Option<LiveRecording>) -> Result<Value, UserError> {
    let Some(recording) = slot.take() else {
        return Err(UserError::new(
            "recording/not-active",
            "no recording is in progress",
        ));
    };
    let result = recording
        .recorder
        .finish()
        .map_err(|error| UserError::new("recording/io", error))?;
    Ok(json!({
        "recording": false,
        "out": result.output.to_string_lossy(),
        "frames": result.frames,
        "width": result.width,
        "height": result.height,
        "fps": result.fps,
        "png_sequence": result.png_sequence,
    }))
}

fn locate_command(params: &Value, host: &ControlHost<'_>) -> Result<Value, UserError> {
    let node_id = if let Some(id) = params.get("id").and_then(Value::as_str) {
        Some(id.to_string())
    } else if let Some(role_raw) = params.get("role").and_then(Value::as_str) {
        let role = Role::parse(role_raw).ok_or_else(|| {
            UserError::invalid_input(format!("unknown role `{role_raw}`")).with_field("role")
        })?;
        let label = params.get("label").and_then(Value::as_str);
        host.renderer()
            .tree
            .flatten()
            .into_iter()
            .find(|(node, _)| {
                node.role == role && label.is_none_or(|label| node.label.contains(label))
            })
            .map(|(node, _)| node.id.clone())
    } else if let Some(label) = params.get("label").and_then(Value::as_str) {
        host.renderer()
            .tree
            .flatten()
            .into_iter()
            .find(|(node, _)| node.label.contains(label))
            .map(|(node, _)| node.id.clone())
    } else {
        None
    }
    .ok_or_else(|| UserError::invalid_input("missing `id` or `role`/`label`"))?;
    let bounds = host.locate(&node_id).ok_or_else(|| {
        UserError::new(
            "locate/not-found",
            format!("node `{node_id}` was not found"),
        )
    })?;
    Ok(bounds_to_json(&node_id, &bounds))
}

// ---------------------------------------------------------------------------
// Demo scripts + deterministic offscreen recording
// ---------------------------------------------------------------------------

const MAX_UI_DURATION_MS: u32 = 120_000;
const MAX_HOLD_MS: u32 = 5_000;

fn duration_param(params: &Value, keys: &[&str], default: u32, max: u32) -> Result<u32, UserError> {
    let Some(value) = keys.iter().find_map(|key| params.get(*key)) else {
        return Ok(default);
    };
    let raw = value.as_u64().ok_or_else(|| {
        UserError::invalid_input(format!("`{}` must be an integer", keys[0])).with_field(keys[0])
    })?;
    if raw > u64::from(max) {
        return Err(
            UserError::invalid_input(format!("`{}` must be at most {max}", keys[0]))
                .with_field(keys[0]),
        );
    }
    Ok(raw as u32)
}

fn validated_duration(ms: u32, max: u32, field: &str) -> Result<u32, String> {
    if ms > max {
        return Err(format!("`{field}` must be at most {max}"));
    }
    Ok(ms)
}

fn default_move_ms() -> u32 {
    300
}
fn default_hold_ms() -> u32 {
    80
}
fn default_cps() -> f32 {
    20.0
}
fn default_scroll_ms() -> u32 {
    400
}

/// Declarative demo script played against an offscreen deterministic renderer
/// or enqueued on a live native window.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoScript {
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub fps: Option<u32>,
    #[serde(default)]
    pub out: Option<String>,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub steps: Vec<DemoStep>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum DemoStep {
    Wait {
        ms: u32,
    },
    Move {
        target: String,
        #[serde(default = "default_move_ms")]
        duration_ms: u32,
    },
    Click {
        target: String,
        #[serde(default = "default_move_ms")]
        move_ms: u32,
        #[serde(default = "default_hold_ms")]
        hold_ms: u32,
    },
    Type {
        #[serde(default)]
        target: Option<String>,
        text: String,
        #[serde(default = "default_cps")]
        cps: f32,
    },
    Scroll {
        #[serde(default)]
        target: Option<String>,
        dy: f32,
        #[serde(default = "default_scroll_ms")]
        duration_ms: u32,
    },
    Theme {
        scheme: String,
    },
    Act {
        node: String,
        action: String,
        #[serde(default)]
        arg: Option<String>,
    },
    Invoke {
        intent: String,
        #[serde(default)]
        input: Value,
    },
}

impl DemoScript {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let text = fs::read_to_string(path.as_ref()).map_err(|error| {
            format!(
                "cannot read demo script {}: {error}",
                path.as_ref().display()
            )
        })?;
        serde_json::from_str(&text)
            .map_err(|error| format!("invalid demo script {}: {error}", path.as_ref().display()))
    }

    pub fn initial_scheme(&self) -> ColorScheme {
        match self
            .theme
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("dark") => ColorScheme::Dark,
            _ => ColorScheme::Light,
        }
    }

    pub fn into_tasks(&self) -> Result<Vec<UiTask>, String> {
        let mut tasks = Vec::new();
        for step in &self.steps {
            match step {
                DemoStep::Wait { ms } => tasks.push(UiTask::Wait {
                    ms: validated_duration(*ms, MAX_UI_DURATION_MS, "ms")?,
                }),
                DemoStep::Move {
                    target,
                    duration_ms,
                } => tasks.push(UiTask::Move {
                    target: target.clone(),
                    duration_ms: validated_duration(
                        *duration_ms,
                        MAX_UI_DURATION_MS,
                        "duration_ms",
                    )?,
                }),
                DemoStep::Click {
                    target,
                    move_ms,
                    hold_ms,
                } => tasks.push(UiTask::Click {
                    target: target.clone(),
                    move_ms: validated_duration(*move_ms, MAX_UI_DURATION_MS, "move_ms")?,
                    hold_ms: validated_duration(*hold_ms, MAX_HOLD_MS, "hold_ms")?,
                }),
                DemoStep::Type { target, text, cps } => {
                    if !cps.is_finite() || *cps <= 0.0 || *cps > 1000.0 {
                        return Err("`cps` must be between 0 and 1000".to_string());
                    }
                    if let Some(target) = target {
                        tasks.push(UiTask::Click {
                            target: target.clone(),
                            move_ms: 240,
                            hold_ms: 60,
                        });
                    }
                    tasks.push(UiTask::Type {
                        text: text.clone(),
                        cps: *cps,
                    });
                }
                DemoStep::Scroll {
                    target,
                    dy,
                    duration_ms,
                } => {
                    if !dy.is_finite() || dy.abs() > 1_000_000.0 {
                        return Err("`dy` must be finite and within +/-1,000,000".to_string());
                    }
                    tasks.push(UiTask::Scroll {
                        target: target.clone(),
                        dy: *dy,
                        duration_ms: validated_duration(
                            *duration_ms,
                            MAX_UI_DURATION_MS,
                            "duration_ms",
                        )?,
                    });
                }
                DemoStep::Theme { scheme } => {
                    let scheme = match scheme.to_ascii_lowercase().as_str() {
                        "dark" => ColorScheme::Dark,
                        "light" => ColorScheme::Light,
                        other => return Err(format!("unknown demo theme `{other}`")),
                    };
                    tasks.push(UiTask::Theme { scheme });
                }
                DemoStep::Act { node, action, arg } => tasks.push(UiTask::Act {
                    node: node.clone(),
                    action: action.clone(),
                    arg: arg.clone(),
                }),
                DemoStep::Invoke { intent, input } => tasks.push(UiTask::Invoke {
                    intent: intent.clone(),
                    input: input.clone(),
                }),
            }
        }
        Ok(tasks)
    }
}

/// Overrides/fallbacks for an offscreen demo recording.
#[derive(Clone, Debug, Default)]
pub struct DemoRecordOptions {
    pub output: Option<PathBuf>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub prefer_png: bool,
}

/// Plays a script offscreen with a fixed timestep and records every frame.
pub fn run_demo_script<A: App>(
    mut host: SessionHost<A>,
    script: &DemoScript,
    initial_scheme: ColorScheme,
    options: &DemoRecordOptions,
) -> Result<RecordOutput, String> {
    let width = options.width.or(script.width).unwrap_or(1920);
    let height = options.height.or(script.height).unwrap_or(1080);
    let fps = options.fps.or(script.fps).unwrap_or(60);
    let output = options
        .output
        .clone()
        .or_else(|| script.out.as_ref().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("target/demo.mp4"));
    let output = validate_record_path(&output)?;
    let tasks = script.into_tasks()?;
    let scheme = match script
        .theme
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("dark") => ColorScheme::Dark,
        Some("light") => ColorScheme::Light,
        None => initial_scheme,
        Some(other) => return Err(format!("unknown demo theme `{other}`")),
    };
    let viewport = Size::new(width as f32, height as f32);
    let mut renderer =
        NativeRenderer::new(host.session().tree().clone(), &Theme::zinc(), scheme, 1.0);
    renderer.set_interactive_motion(true);
    renderer.set_reduced_motion(false);
    let mut layout = renderer.layout(viewport);
    let mut painter = WgpuRenderer::new().map_err(|error| error.to_string())?;
    let mut recorder = FrameRecorder::new(&RecordOptions {
        output,
        width,
        height,
        fps,
        prefer_png: options.prefer_png,
    })?;
    host.set_cursor_visible(true);
    host.cursor_mut()
        .set_position(Point::new(width as f32 * 0.78, height as f32 * 0.56));
    host.choreographer_mut().extend(tasks);
    let dt = 1.0 / fps as f32;
    let mut frames = 0usize;
    let max_frames = fps as usize * 120;
    loop {
        {
            let mut control_host =
                ControlHost::new(&mut renderer, &mut layout, None, viewport, 1.0);
            host.tick(dt, &mut control_host);
        }
        renderer.advance_motion(dt);
        let (built_layout, mut scene) = renderer.build_scene(viewport, 1.0);
        layout = built_layout;
        host.decorate(&mut scene, &layout, &renderer.theme);
        let image = painter
            .render_to_image(&scene, &mut renderer.text_engine, 1.0)
            .map_err(|error: crate::paint::PaintError| error.to_string())?;
        recorder.write_frame(&image)?;
        frames += 1;
        if frames >= max_frames {
            let _ = recorder.finish();
            return Err("demo recording exceeded 120 seconds".to_string());
        }
        if host.is_idle() && !renderer.motion_active() {
            break;
        }
    }
    let mut result = recorder.finish()?;
    result.frames = frames;
    Ok(result)
}

/// Plays a script already queued on a live `SessionHost`/window. Returns the
/// number of tasks enqueued.
pub fn enqueue_demo_script<A: App>(
    host: &mut SessionHost<A>,
    script: &DemoScript,
) -> Result<usize, String> {
    let tasks = script.into_tasks()?;
    let count = tasks.len();
    host.set_cursor_visible(true);
    host.choreographer_mut().extend(tasks);
    Ok(count)
}

/// Formats a located node bounds response as JSON (useful to embedders).
pub fn bounds_json(node_id: &str, bounds: &NodeBounds) -> Value {
    bounds_to_json(node_id, bounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Size;
    use trel_core::{Node, Role, SemanticTree};

    fn run_choreographer(
        tasks: Vec<UiTask>,
        target: Point,
        cursor: &mut VirtualCursor,
    ) -> Vec<UiEvent> {
        let mut choreographer = Choreographer::new();
        choreographer.extend(tasks);
        let mut events = Vec::new();
        let mut resolve = |_: &str| Some(target);
        let mut guard = 0;
        while !choreographer.is_idle() && guard < 2000 {
            guard += 1;
            let mut step = choreographer.advance(16.0, cursor, &mut resolve);
            events.append(&mut step);
            cursor.advance(0.016);
        }
        events
    }

    #[test]
    fn choreographer_clicks_with_cursor_motion_and_ripple() {
        let mut cursor = VirtualCursor::new();
        cursor.set_position(Point::new(0.0, 0.0));
        let events = run_choreographer(
            vec![UiTask::Click {
                target: "button".into(),
                move_ms: 80,
                hold_ms: 48,
            }],
            Point::new(20.0, 30.0),
            &mut cursor,
        );
        assert!(events
            .iter()
            .any(|event| matches!(event, UiEvent::PointerMove(_))));
        assert!(events
            .iter()
            .any(|event| matches!(event, UiEvent::PointerDown(_))));
        assert!(events
            .iter()
            .any(|event| matches!(event, UiEvent::PointerUp(_))));
        assert_eq!(cursor.position, Point::new(20.0, 30.0));
        assert!(!cursor.pressed);
        assert!(cursor.is_active(), "click should start a ripple");
    }

    #[test]
    fn choreographer_types_at_requested_cps_and_scrolls_total_delta() {
        let mut cursor = VirtualCursor::new();
        let events = run_choreographer(
            vec![
                UiTask::Type {
                    text: "abc".into(),
                    cps: 1000.0,
                },
                UiTask::Scroll {
                    target: Some("scroll".into()),
                    dy: 120.0,
                    duration_ms: 96,
                },
            ],
            Point::new(5.0, 6.0),
            &mut cursor,
        );
        let chars: Vec<char> = events
            .iter()
            .filter_map(|event| match event {
                UiEvent::KeyChar(ch) => Some(*ch),
                _ => None,
            })
            .collect();
        assert_eq!(chars, vec!['a', 'b', 'c']);
        let total: f32 = events
            .iter()
            .filter_map(|event| match event {
                UiEvent::Scroll { delta_y, .. } => Some(*delta_y),
                _ => None,
            })
            .sum();
        assert!((total - 120.0).abs() < 0.01, "total scroll delta {total}");
    }

    #[test]
    fn demo_script_parses_steps_and_rejects_unknown_fields() {
        let script: DemoScript = serde_json::from_str(
            r#"{
                "app": "erp",
                "width": 1280,
                "height": 720,
                "steps": [
                    {"cmd": "click", "target": "erp/nav/purchasing"},
                    {"cmd": "type", "target": "erp/orders/search", "text": "PO"},
                    {"cmd": "scroll", "dy": 200},
                    {"cmd": "theme", "scheme": "dark"},
                    {"cmd": "act", "node": "erp/nav/invoices", "action": "click"}
                ]
            }"#,
        )
        .expect("parse script");
        assert_eq!(script.initial_scheme(), ColorScheme::Light);
        let tasks = script.into_tasks().expect("tasks");
        assert_eq!(tasks.len(), 6);
        let invalid = serde_json::from_str::<DemoScript>(
            r#"{"steps": [{"cmd": "click", "target": "x", "bogus": 1}]}"#,
        );
        assert!(invalid.is_err());
    }

    #[test]
    fn virtual_cursor_decorates_scene_above_editing_layers() {
        let mut cursor = VirtualCursor::new();
        cursor.set_visible(true);
        cursor.set_position(Point::new(40.0, 30.0));
        cursor.start_ripple(Point::new(40.0, 30.0));
        let mut scene = Scene {
            size: Size::new(200.0, 150.0),
            background: Color::WHITE,
            commands: Vec::new(),
        };
        cursor.decorate(&mut scene);
        assert_eq!(scene.commands.len(), 2);
        assert!(scene
            .commands
            .iter()
            .all(|command| command.z_index() >= 2990));
    }

    #[test]
    fn locate_node_reports_painted_bounds_and_center() {
        let tree = SemanticTree::new(
            Node::new("root", Role::Window, "Demo").child(
                Node::new("button", Role::Button, "Save").style(
                    trel_core::NodeStyle::new()
                        .with_width(trel_core::Dimension::px(120.0))
                        .with_height(trel_core::Dimension::px(40.0)),
                ),
            ),
        );
        let renderer = NativeRenderer::new(tree, &Theme::zinc(), ColorScheme::Light, 1.0);
        let mut engine = crate::layout::LayoutEngine::new();
        let mut text = crate::text::TextEngine::new();
        let layout = engine.layout(
            &renderer.tree,
            &renderer.theme,
            &mut text,
            Size::new(320.0, 200.0),
        );
        let bounds = renderer.locate_node(&layout, "button").expect("locate");
        assert!(bounds.visible);
        assert!(!bounds.occluded);
        assert!(bounds.center.x > 0.0 && bounds.center.y > 0.0);
        assert!((bounds.center.x - bounds.rect.center().x).abs() < 0.01);
    }
}
