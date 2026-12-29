//! Opt-in Windows OLE file-drop bridge for the native GPUI renderer.
//!
//! GPUI 0.3 does not expose the native HWND directly from `gpui::Window`
//! without `raw_window_handle`; hosts can obtain it (for example through
//! `HasWindowHandle`) and register [`OleFileDropTarget`] for the window's
//! `isize` handle. The OLE callback runs on the UI thread and only records
//! dropped paths in a thread-safe [`OleDropQueue`]; the host drains them on
//! its event loop and forwards them to [`crate::TrelView::handle_external_files`]
//! (which routes `accept`-filtered paths to enabled `Upload` nodes and invokes
//! `on_files_dropped`).
//!
//! On non-Windows targets this module still compiles; registration returns the
//! platform crate's structured `Unsupported` error while pure conversion
//! helpers remain testable everywhere.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use trel_platform_windows::{
    ErrorKind, FileDropEvent, FileDropTarget, PlatformError, WindowHandle,
};

/// Result of attempting to attach the renderer-owned OLE drop target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OleDropStatus {
    /// `RenderOptions::ole_drop` was not enabled.
    Disabled,
    /// Enabled and waiting for a window handle/open frame.
    Pending,
    /// No native HWND could be obtained from the GPUI window.
    NoWindowHandle,
    /// The renderer registered and owns an `IDropTarget` on the window.
    Registered,
    /// The window already has an OLE drop target (GPUI 0.3 registers its own
    /// `IDropTarget` on every real Windows window); dropped files continue to
    /// arrive through GPUI's `on_drop`/`ExternalPaths` path.
    AlreadyRegistered,
    /// The platform does not implement OLE drop targets on this target.
    Unsupported,
    /// Registration failed with a structured Win32/COM error.
    Failed,
}

impl OleDropStatus {
    /// Whether the renderer owns a registered OLE target and can drain paths.
    pub fn is_registered(self) -> bool {
        matches!(self, Self::Registered)
    }
}

/// Maps an OLE registration failure to a renderer diagnostic status.
///
/// `DRAGDROP_E_ALREADYREGISTERED` (`0x80040101`) means the window already has
/// an `IDropTarget` (GPUI 0.3 registers one for its own `ExternalPaths` drop
/// support), which is not fatal for the renderer.
pub fn classify_registration_error(error: &PlatformError) -> OleDropStatus {
    match error.kind() {
        ErrorKind::Unsupported => OleDropStatus::Unsupported,
        ErrorKind::HResult(code) if *code == 0x8004_0101u32 as i32 => {
            OleDropStatus::AlreadyRegistered
        }
        _ => OleDropStatus::Failed,
    }
}

/// Extracts the paths carried by an OLE drop event, if any.
pub fn event_paths(event: &FileDropEvent) -> &[PathBuf] {
    match event {
        FileDropEvent::Enter { paths, .. } | FileDropEvent::Drop { paths, .. } => paths,
        FileDropEvent::Over { .. } | FileDropEvent::Leave => &[],
    }
}

/// Extracts paths only for a committed drop (`FileDropEvent::Drop`).
pub fn dropped_paths(event: &FileDropEvent) -> Option<&[PathBuf]> {
    match event {
        FileDropEvent::Drop { paths, .. } => Some(paths),
        _ => None,
    }
}

/// Returns the pointer coordinates carried by an OLE drop event, if any.
pub fn event_position(event: &FileDropEvent) -> Option<(i32, i32)> {
    match event {
        FileDropEvent::Enter { x, y, .. }
        | FileDropEvent::Over { x, y }
        | FileDropEvent::Drop { x, y, .. } => Some((*x, *y)),
        FileDropEvent::Leave => None,
    }
}

/// Thread-safe queue receiving OLE drop paths from the UI-thread callback.
#[derive(Clone, Debug, Default)]
pub struct OleDropQueue {
    pending: Arc<Mutex<Vec<PathBuf>>>,
}

impl OleDropQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records dropped paths from `event` (only committed drops enqueue paths).
    /// Returns the number of newly queued paths.
    pub fn push_event(&self, event: &FileDropEvent) -> usize {
        let Some(paths) = dropped_paths(event) else {
            return 0;
        };
        let mut guard = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        guard.extend(paths.iter().cloned());
        if guard.len() > 1024 {
            let drain = guard.len() - 1024;
            guard.drain(0..drain);
        }
        paths.len()
    }

    /// Drains all queued paths in arrival order.
    pub fn drain(&self) -> Vec<PathBuf> {
        let mut guard = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }

    /// Number of currently queued paths.
    pub fn pending_len(&self) -> usize {
        self.pending.lock().map(|g| g.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.pending_len() == 0
    }
}

/// Registered OLE file-drop target plus its pending-path queue.
///
/// Dropping this guard revokes the OLE registration (RAII via
/// `trel_platform_windows::FileDropTarget`).
pub struct OleFileDropTarget {
    _target: FileDropTarget,
    queue: OleDropQueue,
}

impl OleFileDropTarget {
    /// Registers an OLE `IDropTarget` on the raw window handle (`HWND` as
    /// `isize`) and queues dropped file paths for the host to drain.
    pub fn register(hwnd: isize) -> Result<Self, PlatformError> {
        let queue = OleDropQueue::new();
        let sink = queue.clone();
        let target = FileDropTarget::register(WindowHandle::from_raw(hwnd), move |event| {
            sink.push_event(&event);
        })?;
        Ok(Self {
            _target: target,
            queue,
        })
    }

    /// Queue shared with the OLE callback.
    pub fn queue(&self) -> OleDropQueue {
        self.queue.clone()
    }

    /// Drains pending dropped paths for forwarding to
    /// [`crate::TrelView::handle_external_files`].
    pub fn drain_paths(&self) -> Vec<PathBuf> {
        self.queue.drain()
    }
}

impl std::fmt::Debug for OleFileDropTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OleFileDropTarget")
            .field("pending", &self.queue.pending_len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_event_conversion_extracts_paths_positions_and_drops() {
        let paths = vec![PathBuf::from("C:/tmp/a.txt"), PathBuf::from("C:/tmp/b.txt")];
        let enter = FileDropEvent::Enter {
            paths: paths.clone(),
            x: 10,
            y: 20,
        };
        assert_eq!(event_paths(&enter), paths.as_slice());
        assert_eq!(event_position(&enter), Some((10, 20)));
        assert_eq!(dropped_paths(&enter), None);

        let over = FileDropEvent::Over { x: 11, y: 21 };
        assert!(event_paths(&over).is_empty());
        assert_eq!(event_position(&over), Some((11, 21)));
        assert_eq!(dropped_paths(&over), None);

        let drop = FileDropEvent::Drop {
            paths: paths.clone(),
            x: 12,
            y: 22,
        };
        assert_eq!(event_paths(&drop), paths.as_slice());
        assert_eq!(dropped_paths(&drop), Some(paths.as_slice()));
        assert_eq!(event_position(&drop), Some((12, 22)));

        assert!(event_paths(&FileDropEvent::Leave).is_empty());
        assert_eq!(event_position(&FileDropEvent::Leave), None);
    }

    #[test]
    fn queue_only_records_committed_drops_and_drains_in_order() {
        let queue = OleDropQueue::new();
        assert!(queue.is_empty());
        let paths = vec![
            PathBuf::from("C:/tmp/one.txt"),
            PathBuf::from("C:/tmp/two.txt"),
        ];
        assert_eq!(
            queue.push_event(&FileDropEvent::Enter {
                paths: paths.clone(),
                x: 0,
                y: 0,
            }),
            0
        );
        assert_eq!(queue.push_event(&FileDropEvent::Over { x: 1, y: 1 }), 0);
        assert!(queue.is_empty());
        assert_eq!(
            queue.push_event(&FileDropEvent::Drop {
                paths: paths.clone(),
                x: 2,
                y: 2,
            }),
            2
        );
        assert_eq!(queue.pending_len(), 2);
        let shared = queue.clone();
        let drained = shared.drain();
        assert_eq!(drained, paths);
        assert!(queue.is_empty());
        // Queue is bounded (oldest entries dropped first).
        let big: Vec<PathBuf> = (0..1100)
            .map(|index| PathBuf::from(format!("C:/tmp/{index}.txt")))
            .collect();
        queue.push_event(&FileDropEvent::Drop {
            paths: big,
            x: 0,
            y: 0,
        });
        assert_eq!(queue.pending_len(), 1024);
        let drained = queue.drain();
        assert_eq!(drained.first().unwrap(), &PathBuf::from("C:/tmp/76.txt"));
        assert_eq!(drained.last().unwrap(), &PathBuf::from("C:/tmp/1099.txt"));
    }

    #[test]
    fn registration_errors_classify_already_registered_and_unsupported() {
        let already = PlatformError::hresult("register", 0x8004_0101u32 as i32);
        assert_eq!(
            classify_registration_error(&already),
            OleDropStatus::AlreadyRegistered
        );
        let unsupported = PlatformError::unsupported("file_drop_target");
        assert_eq!(
            classify_registration_error(&unsupported),
            OleDropStatus::Unsupported
        );
        let failed = PlatformError::win32("register", 5);
        assert_eq!(classify_registration_error(&failed), OleDropStatus::Failed);
        assert!(!OleDropStatus::Failed.is_registered());
        assert!(OleDropStatus::Registered.is_registered());
    }

    #[test]
    fn invalid_window_handle_fails_before_platform_registration() {
        let error = OleFileDropTarget::register(0).unwrap_err();
        assert_eq!(
            error.kind(),
            &trel_platform_windows::ErrorKind::InvalidInput
        );
    }
}
