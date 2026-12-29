//! Dock reopen (`applicationShouldHandleReopen:hasVisibleWindows:`) bridge.
//!
//! GPUI 0.3 installs its own `NSApplicationDelegate` subclass
//! (`GPUIApplicationDelegate`) and exposes reassign callbacks through
//! `App::on_reopen`. Replacing that delegate from this crate would break
//! GPUI's menus, lifecycle and activation handling, so [`install_reopen_observer`]
//! instead dynamically subclasses whatever delegate is currently installed,
//! adds an `applicationShouldHandleReopen:hasVisibleWindows:` override that
//! queues a [`ReopenEvent`] and forwards to the original implementation via
//! the superclass method IMP. Both this crate's queue and the host delegate
//! (GPUI's `on_reopen`, for example) continue to work.
//!
//! Hosts poll the queue with [`try_recv_reopen_event`] or
//! [`drain_reopen_events`]. A custom delegate can also call
//! [`handle_application_reopen`] directly. Installation must run on the main
//! thread after the application delegate exists (for example inside GPUI's
//! launch callback); it is idempotent and [`uninstall_reopen_observer`]
//! restores the original delegate class.
//!
//! On non-macOS targets the portable queue still works; the AppKit installer
//! and uninstaller return [`crate::ErrorKind::Unsupported`].

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use crate::error::PlatformError;

/// Maximum number of queued reopen events retained (oldest dropped first).
pub const MAX_QUEUED_REOPEN_EVENTS: usize = 16;
/// Class-name prefix used by the dynamically generated delegate subclass.
pub const REOPEN_SUBCLASS_PREFIX: &str = "TrelReopenObserver_";

/// A Dock reopen request delivered to the application delegate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReopenEvent {
    /// Value of the `hasVisibleWindows` argument passed by AppKit.
    pub has_visible_windows: bool,
}

impl ReopenEvent {
    /// Creates a reopen event.
    pub const fn new(has_visible_windows: bool) -> Self {
        Self {
            has_visible_windows,
        }
    }

    /// Returns `true` when the host should restore/create a window.
    pub const fn should_reopen_window(self) -> bool {
        !self.has_visible_windows
    }
}

fn reopen_queue() -> &'static Mutex<VecDeque<ReopenEvent>> {
    static QUEUE: OnceLock<Mutex<VecDeque<ReopenEvent>>> = OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn push_reopen_event(event: ReopenEvent) {
    let mut queue = match reopen_queue().lock() {
        Ok(queue) => queue,
        Err(poisoned) => poisoned.into_inner(),
    };
    if queue.len() >= MAX_QUEUED_REOPEN_EVENTS {
        queue.pop_front();
    }
    queue.push_back(event);
}

/// Concrete entry point for `applicationShouldHandleReopen:hasVisibleWindows:`.
///
/// Queues a bounded [`ReopenEvent`] for host polling. The installed observer
/// calls this automatically before forwarding to the original delegate; a
/// host with its own delegate hook may call it directly instead.
pub fn handle_application_reopen(has_visible_windows: bool) -> Result<(), PlatformError> {
    push_reopen_event(ReopenEvent::new(has_visible_windows));
    Ok(())
}

/// Removes and returns the oldest queued reopen event.
pub fn try_recv_reopen_event() -> Option<ReopenEvent> {
    let mut queue = match reopen_queue().lock() {
        Ok(queue) => queue,
        Err(poisoned) => poisoned.into_inner(),
    };
    queue.pop_front()
}

/// Removes and returns all queued reopen events in arrival order.
pub fn drain_reopen_events() -> Vec<ReopenEvent> {
    let mut queue = match reopen_queue().lock() {
        Ok(queue) => queue,
        Err(poisoned) => poisoned.into_inner(),
    };
    queue.drain(..).collect()
}

/// Installs the dynamic subclass observer on the current `NSApplication`
/// delegate, preserving and forwarding to the existing implementation.
///
/// Must be called on the main thread after a delegate is installed (GPUI
/// installs `GPUIApplicationDelegate` before the launch callback runs).
/// Returns [`crate::ErrorKind::Unavailable`] off the main thread or when no
/// delegate exists, and [`crate::ErrorKind::Unsupported`] off macOS. Calling
/// it more than once is a no-op.
pub fn install_reopen_observer() -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        mac::install()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("install_reopen_observer"))
    }
}

/// Restores the original delegate class if this crate's observer subclass is
/// installed. Returns `Ok(())` when no observer is installed.
pub fn uninstall_reopen_observer() -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        mac::uninstall()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("uninstall_reopen_observer"))
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::ffi::CString;

    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
    use objc2_app_kit::NSApplication;

    type ReopenImp =
        for<'a> unsafe extern "C-unwind" fn(&'a AnyObject, Sel, *mut AnyObject, Bool) -> Bool;

    extern "C-unwind" fn reopen_observer(
        this: &AnyObject,
        selector: Sel,
        sender: *mut AnyObject,
        has_visible_windows: Bool,
    ) -> Bool {
        let _ = handle_application_reopen(has_visible_windows.as_bool());
        let class = this.class();
        if let Some(superclass) = class.superclass() {
            if let Some(method) = superclass.instance_method(selector) {
                let implementation = method.implementation();
                // SAFETY: the method is an `NSApplicationDelegate` reopen
                // callback with the signature AppKit invokes; we only forward
                // the arguments we were given.
                let forward: ReopenImp = unsafe { std::mem::transmute(implementation) };
                return unsafe { forward(this, selector, sender, has_visible_windows) };
            }
        }
        Bool::YES
    }

    fn is_observer_class(class: &AnyClass) -> bool {
        class
            .name()
            .to_str()
            .is_ok_and(|name| name.starts_with(REOPEN_SUBCLASS_PREFIX))
    }

    pub(super) fn install() -> Result<(), PlatformError> {
        let mtm = crate::require_main_thread("install_reopen_observer")?;
        let app = NSApplication::sharedApplication(mtm);
        let delegate = app.delegate().ok_or_else(|| {
            PlatformError::unavailable(
                "install_reopen_observer",
                "NSApplication has no delegate to extend; install after the app delegate exists",
            )
        })?;
        let delegate_object: &AnyObject = delegate.as_ref();
        let superclass = delegate_object.class();
        if is_observer_class(superclass) {
            return Ok(());
        }

        let class_name = format!(
            "{REOPEN_SUBCLASS_PREFIX}{:x}",
            superclass as *const AnyClass as usize
        );
        let class_name = CString::new(class_name).map_err(|_| {
            PlatformError::unavailable(
                "install_reopen_observer",
                "generated observer class name contains an interior NUL",
            )
        })?;
        let subclass = match AnyClass::get(&class_name) {
            Some(existing) => existing,
            None => {
                let mut builder = ClassBuilder::new(&class_name, superclass).ok_or_else(|| {
                    PlatformError::unavailable(
                        "install_reopen_observer",
                        "failed to allocate the reopen observer subclass",
                    )
                })?;
                // SAFETY: the selector and signature match
                // `NSApplicationDelegate`'s
                // `applicationShouldHandleReopen:hasVisibleWindows:` method.
                unsafe {
                    builder.add_method(
                        objc2::sel!(applicationShouldHandleReopen:hasVisibleWindows:),
                        reopen_observer
                            as extern "C-unwind" fn(_, Sel, *mut AnyObject, Bool) -> Bool,
                    );
                }
                builder.register()
            }
        };

        // SAFETY: `subclass` is a subclass of `superclass` with no added
        // instance variables (same instance size) and only overrides a
        // compatible method which forwards to the superclass implementation.
        let previous = unsafe { AnyObject::set_class(delegate_object, subclass) };
        if !std::ptr::eq(previous, superclass) {
            // Another observer raced with us; restore and retry on the next
            // call rather than leaving a mismatched subclass attached.
            unsafe {
                AnyObject::set_class(delegate_object, superclass);
            }
            return Err(PlatformError::unavailable(
                "install_reopen_observer",
                "application delegate class changed while installing the observer",
            ));
        }
        Ok(())
    }

    pub(super) fn uninstall() -> Result<(), PlatformError> {
        let mtm = crate::require_main_thread("uninstall_reopen_observer")?;
        let app = NSApplication::sharedApplication(mtm);
        let delegate = app.delegate().ok_or_else(|| {
            PlatformError::unavailable("uninstall_reopen_observer", "NSApplication has no delegate")
        })?;
        let delegate_object: &AnyObject = delegate.as_ref();
        let class = delegate_object.class();
        if !is_observer_class(class) {
            return Ok(());
        }
        let Some(superclass) = class.superclass() else {
            return Ok(());
        };
        // SAFETY: the current class is our dynamic subclass of `superclass`
        // with identical instance layout; restoring it reverses `install`.
        unsafe {
            AnyObject::set_class(delegate_object, superclass);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn reopen_queue_is_bounded_and_preserves_order() {
        // This test is the only one touching the process-wide reopen queue.
        let _ = drain_reopen_events();

        assert_eq!(try_recv_reopen_event(), None, "queue starts empty");
        handle_application_reopen(false).expect("queue reopen");
        handle_application_reopen(true).expect("queue reopen");
        let first = try_recv_reopen_event().expect("first event");
        assert!(!first.has_visible_windows);
        assert!(first.should_reopen_window());
        let second = try_recv_reopen_event().expect("second event");
        assert!(second.has_visible_windows);
        assert!(!second.should_reopen_window());
        assert!(try_recv_reopen_event().is_none());

        for index in 0..(MAX_QUEUED_REOPEN_EVENTS + 3) {
            handle_application_reopen(index % 2 == 0).expect("queue reopen");
        }
        let drained = drain_reopen_events();
        assert_eq!(drained.len(), MAX_QUEUED_REOPEN_EVENTS);
        // Oldest three events (indices 0..=2) were dropped; index 3 is next.
        assert_eq!(drained.first(), Some(&ReopenEvent::new(false)));
        assert_eq!(drained.last(), Some(&ReopenEvent::new(true)));
        assert!(drain_reopen_events().is_empty());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn observer_operations_are_unsupported_off_macos() {
        assert_eq!(
            install_reopen_observer().unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            uninstall_reopen_observer().unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn observer_requires_main_thread_and_delegate() {
        // Test threads are not the main thread, so the observer reports a
        // structured Unavailable instead of touching AppKit.
        assert_eq!(
            install_reopen_observer().unwrap_err().kind(),
            &ErrorKind::Unavailable
        );
        assert_eq!(
            uninstall_reopen_observer().unwrap_err().kind(),
            &ErrorKind::Unavailable
        );
    }
}
