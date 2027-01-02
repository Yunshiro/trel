//! System notifications through `UNUserNotificationCenter`.
//!
//! [`show_notification`] validates title/body/identifier, requests alert and
//! sound authorization once on a best-effort basis, builds an immediate
//! `UNNotificationRequest` (nil trigger) and submits it to the current
//! notification center. The call returns once the request has been handed to
//! the system; delivery and authorization outcomes are asynchronous.
//!
//! UserNotifications aborts the process outside an application bundle, so
//! the implementation checks `NSBundle.mainBundle.bundleIdentifier` first and
//! returns [`crate::ErrorKind::Unavailable`] for unbundled processes. Real
//! banners also require a signed/bundled host with a notification
//! entitlement/profile.
//!
//! ## Click activation
//!
//! [`install_notification_delegate`] explicitly opts in to installing this
//! crate's `UNUserNotificationCenterDelegate` implementation on the current
//! notification center. It is opt-in because a host (for example an AppKit app, for
//! example) may own the center delegate itself; installing replaces the
//! current delegate and retains ours for the process lifetime (clear it with
//! [`uninstall_notification_delegate`]). A click response is parsed into a
//! bounded [`NotificationActivation`] queue (oldest dropped past
//! [`MAX_QUEUED_NOTIFICATION_ACTIVATIONS`]) and, when installed, forwarded to
//! the callback registered with [`set_notification_activation_callback`].
//! Hosts poll with [`try_recv_notification_activation`] or
//! [`drain_notification_activations`].
//!
//! On non-macOS targets valid input returns
//! [`crate::ErrorKind::Unsupported`]; activation parsing and the local queue
//! still work for portable host logic.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::error::PlatformError;

/// Maximum notification title length in Unicode scalar values.
pub const MAX_NOTIFICATION_TITLE_LEN: usize = 128;
/// Maximum notification body length in Unicode scalar values.
pub const MAX_NOTIFICATION_BODY_LEN: usize = 1024;
/// Maximum notification identifier length in Unicode scalar values.
pub const MAX_NOTIFICATION_IDENTIFIER_LEN: usize = 128;
/// Maximum number of queued click activations retained.
pub const MAX_QUEUED_NOTIFICATION_ACTIVATIONS: usize = 32;

static NEXT_IDENTIFIER: AtomicU64 = AtomicU64::new(0);

/// Generates a process-unique request identifier for notifications posted
/// without an explicit identifier.
pub fn default_notification_identifier() -> String {
    let counter = NEXT_IDENTIFIER.fetch_add(1, Ordering::Relaxed);
    format!("trel-notification-{}-{counter}", std::process::id())
}

fn validate_text(
    operation: &'static str,
    field: &'static str,
    value: &str,
    max_len: usize,
) -> Result<(), PlatformError> {
    if value.trim().is_empty() {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must not be empty"),
        ));
    }
    if value.chars().count() > max_len {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must be at most {max_len} characters"),
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must not contain control characters"),
        ));
    }
    Ok(())
}

/// Validates notification inputs without touching the notification center.
pub fn validate_notification(
    title: &str,
    body: &str,
    identifier: Option<&str>,
) -> Result<(), PlatformError> {
    validate_text(
        "show_notification",
        "title",
        title,
        MAX_NOTIFICATION_TITLE_LEN,
    )?;
    validate_text("show_notification", "body", body, MAX_NOTIFICATION_BODY_LEN)?;
    if let Some(identifier) = identifier {
        validate_text(
            "show_notification",
            "identifier",
            identifier,
            MAX_NOTIFICATION_IDENTIFIER_LEN,
        )?;
    }
    Ok(())
}

/// A notification click/action response decoded from a
/// `UNNotificationResponse`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationActivation {
    /// Request identifier that was posted with the notification.
    pub identifier: String,
    /// Notification title when the content carried one.
    pub title: Option<String>,
    /// Notification body when the content carried one.
    pub body: Option<String>,
    /// Action identifier when the user picked a custom action; `None` for the
    /// default click.
    pub action_identifier: Option<String>,
}

fn normalize_optional_text(value: Option<&str>, max_len: usize) -> Option<String> {
    let value = value?;
    if value.trim().is_empty() {
        return None;
    }
    if value.chars().count() <= max_len {
        Some(value.to_string())
    } else {
        Some(value.chars().take(max_len).collect())
    }
}

/// Validates an activation event (identifier and action identifier must be
/// non-empty, bounded and free of control characters; title/body must fit the
/// notification size caps).
pub fn validate_notification_activation(
    event: &NotificationActivation,
) -> Result<(), PlatformError> {
    validate_text(
        "notification_activation",
        "identifier",
        &event.identifier,
        MAX_NOTIFICATION_IDENTIFIER_LEN,
    )?;
    if let Some(action) = &event.action_identifier {
        validate_text(
            "notification_activation",
            "action identifier",
            action,
            MAX_NOTIFICATION_IDENTIFIER_LEN,
        )?;
    }
    if let Some(title) = &event.title {
        if title.chars().count() > MAX_NOTIFICATION_TITLE_LEN {
            return Err(PlatformError::invalid_input(
                "notification_activation",
                format!("title must be at most {MAX_NOTIFICATION_TITLE_LEN} characters"),
            ));
        }
    }
    if let Some(body) = &event.body {
        if body.chars().count() > MAX_NOTIFICATION_BODY_LEN {
            return Err(PlatformError::invalid_input(
                "notification_activation",
                format!("body must be at most {MAX_NOTIFICATION_BODY_LEN} characters"),
            ));
        }
    }
    Ok(())
}

impl NotificationActivation {
    /// Builds a validated activation from raw notification response fields.
    ///
    /// The identifier must be non-empty, at most
    /// [`MAX_NOTIFICATION_IDENTIFIER_LEN`] characters and free of control
    /// characters. Empty/whitespace titles and bodies become `None`; longer
    /// title/body values are truncated to their respective caps so a system
    /// response can always be queued without unbounded memory use.
    pub fn from_parts(
        identifier: &str,
        title: Option<&str>,
        body: Option<&str>,
        action_identifier: Option<&str>,
    ) -> Result<Self, PlatformError> {
        let event = Self {
            identifier: identifier.to_string(),
            title: normalize_optional_text(title, MAX_NOTIFICATION_TITLE_LEN),
            body: normalize_optional_text(body, MAX_NOTIFICATION_BODY_LEN),
            action_identifier: action_identifier.map(str::to_string),
        };
        validate_notification_activation(&event)?;
        Ok(event)
    }

    /// Returns `true` when the event is a default click rather than a custom
    /// action.
    pub fn is_default_action(&self) -> bool {
        self.action_identifier.is_none()
    }
}

type ActivationCallback = Arc<dyn Fn(&NotificationActivation) + Send + Sync>;

fn activation_queue() -> &'static Mutex<VecDeque<NotificationActivation>> {
    static QUEUE: OnceLock<Mutex<VecDeque<NotificationActivation>>> = OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn activation_callback() -> &'static Mutex<Option<ActivationCallback>> {
    static CALLBACK: OnceLock<Mutex<Option<ActivationCallback>>> = OnceLock::new();
    CALLBACK.get_or_init(|| Mutex::new(None))
}

#[cfg(any(target_os = "macos", test))]
fn push_activation(event: NotificationActivation) {
    {
        let mut queue = match activation_queue().lock() {
            Ok(queue) => queue,
            Err(poisoned) => poisoned.into_inner(),
        };
        if queue.len() >= MAX_QUEUED_NOTIFICATION_ACTIVATIONS {
            queue.pop_front();
        }
        queue.push_back(event.clone());
    }
    let callback = match activation_callback().lock() {
        Ok(callback) => callback.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    if let Some(callback) = callback {
        callback(&event);
    }
}

/// Installs a callback invoked for every queued activation (in addition to
/// queueing it). The callback runs on the thread that delivers the response,
/// which for AppKit/UserNotifications may not be the main thread; hosts
/// should bounce to their foreground executor.
pub fn set_notification_activation_callback<F>(callback: F)
where
    F: Fn(&NotificationActivation) + Send + Sync + 'static,
{
    let mut slot = match activation_callback().lock() {
        Ok(slot) => slot,
        Err(poisoned) => poisoned.into_inner(),
    };
    *slot = Some(Arc::new(callback));
}

/// Removes any callback installed with
/// [`set_notification_activation_callback`].
pub fn clear_notification_activation_callback() {
    let mut slot = match activation_callback().lock() {
        Ok(slot) => slot,
        Err(poisoned) => poisoned.into_inner(),
    };
    *slot = None;
}

/// Removes and returns the oldest queued click activation.
pub fn try_recv_notification_activation() -> Option<NotificationActivation> {
    let mut queue = match activation_queue().lock() {
        Ok(queue) => queue,
        Err(poisoned) => poisoned.into_inner(),
    };
    queue.pop_front()
}

/// Removes and returns all queued click activations in arrival order.
pub fn drain_notification_activations() -> Vec<NotificationActivation> {
    let mut queue = match activation_queue().lock() {
        Ok(queue) => queue,
        Err(poisoned) => poisoned.into_inner(),
    };
    queue.drain(..).collect()
}

#[cfg(target_os = "macos")]
fn is_bundled() -> bool {
    use objc2_foundation::NSBundle;

    NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// Opt-in installation of this crate's `UNUserNotificationCenterDelegate`.
///
/// Replaces any existing center delegate and retains the new one on the main
/// thread for the process lifetime. Because a host (for example an AppKit app)
/// may own the center delegate, installation is explicit; call this from the
/// main thread after the app bundle is available. Returns
/// [`crate::ErrorKind::Unavailable`] outside an application bundle (before
/// touching UserNotifications, which aborts unbundled processes) or off the
/// main thread, and [`crate::ErrorKind::Unsupported`] off macOS.
pub fn install_notification_delegate() -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        macos_delegate::install()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("install_notification_delegate"))
    }
}

/// Clears this crate's notification delegate and drops the retained instance.
///
/// Leaves a delegate that the host installed itself untouched. Returns
/// [`crate::ErrorKind::Unsupported`] off macOS.
pub fn uninstall_notification_delegate() -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        macos_delegate::uninstall()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported(
            "uninstall_notification_delegate",
        ))
    }
}

/// Returns `true` when this crate's notification delegate is installed on
/// the current thread (installation is main-thread only).
pub fn is_notification_delegate_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_delegate::installed()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
mod macos_delegate {
    use super::*;
    use std::cell::RefCell;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread};
    use objc2_foundation::{NSObject, NSObjectProtocol};
    use objc2_user_notifications::{
        UNNotification, UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
        UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    define_class!(
        // SAFETY: `NSObject` has no subclassing requirements and
        // `NotificationDelegate` does not implement `Drop`.
        #[unsafe(super(NSObject))]
        #[name = "TrelNotificationDelegate"]
        #[ivars = ()]
        pub(super) struct NotificationDelegate;

        unsafe impl NSObjectProtocol for NotificationDelegate {}

        unsafe impl UNUserNotificationCenterDelegate for NotificationDelegate {
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive_notification_response(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                completion_handler: &block2::DynBlock<dyn Fn()>,
            ) {
                let notification = response.notification();
                let request = notification.request();
                let identifier = request.identifier().to_string();
                let content = request.content();
                let title = content.title().to_string();
                let body = content.body().to_string();
                let action = response.actionIdentifier();
                let action_id = if &*action == unsafe { UNNotificationDefaultActionIdentifier } {
                    None
                } else {
                    Some(action.to_string())
                };
                if let Ok(event) = NotificationActivation::from_parts(
                    &identifier,
                    Some(&title),
                    Some(&body),
                    action_id.as_deref(),
                ) {
                    push_activation(event);
                }
                completion_handler.call(());
            }

            // Without this, macOS suppresses banners while the app is
            // frontmost when our delegate replaces the host's.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present_notification(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                completion_handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                completion_handler.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
            }
        }
    );

    impl NotificationDelegate {
        fn new() -> Retained<Self> {
            let this = Self::alloc().set_ivars(());
            // SAFETY: `NSObject`'s `init` is its designated initializer.
            unsafe { msg_send![super(this), init] }
        }
    }

    thread_local! {
        static INSTALLED: RefCell<Option<Retained<NotificationDelegate>>> =
            const { RefCell::new(None) };
    }

    pub(super) fn install() -> Result<(), PlatformError> {
        if !is_bundled() {
            return Err(PlatformError::unavailable(
                "install_notification_delegate",
                "macOS notifications require an application bundle with a CFBundleIdentifier",
            ));
        }
        let _mtm = crate::require_main_thread("install_notification_delegate")?;
        INSTALLED.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.is_none() {
                let delegate = NotificationDelegate::new();
                let center = UNUserNotificationCenter::currentNotificationCenter();
                center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                *slot = Some(delegate);
            }
        });
        Ok(())
    }

    pub(super) fn uninstall() -> Result<(), PlatformError> {
        if !is_bundled() {
            return Err(PlatformError::unavailable(
                "uninstall_notification_delegate",
                "macOS notifications require an application bundle with a CFBundleIdentifier",
            ));
        }
        let _mtm = crate::require_main_thread("uninstall_notification_delegate")?;
        INSTALLED.with(|slot| {
            let mut slot = slot.borrow_mut();
            if let Some(delegate) = slot.take() {
                let center = UNUserNotificationCenter::currentNotificationCenter();
                let delegate_ptr = (&*delegate as *const NotificationDelegate).cast::<AnyObject>();
                let current = center.delegate();
                let is_ours = current
                    .as_ref()
                    .is_some_and(|current| std::ptr::eq(current.as_ref(), delegate_ptr));
                if is_ours {
                    center.setDelegate(None);
                }
            }
        });
        Ok(())
    }

    pub(super) fn installed() -> bool {
        INSTALLED.with(|slot| slot.borrow().is_some())
    }
}

/// Shows an immediate system notification.
///
/// `identifier` groups/replaces pending notifications with the same id; when
/// `None`, [`default_notification_identifier`] is used. Authorization is
/// requested once per process on a best-effort basis; denial is not treated
/// as an error because macOS stores the setting asynchronously.
pub fn show_notification(
    title: &str,
    body: &str,
    identifier: Option<&str>,
) -> Result<(), PlatformError> {
    validate_notification(title, body, identifier)?;
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::AtomicBool;

        use block2::RcBlock;
        use objc2::runtime::Bool;
        use objc2_foundation::{NSBundle, NSError, NSString};
        use objc2_user_notifications::{
            UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
            UNNotificationSound, UNUserNotificationCenter,
        };

        static AUTHORIZATION_REQUESTED: AtomicBool = AtomicBool::new(false);

        // UserNotifications terminates the process when there is no bundle
        // identifier; check first so CLI/test hosts get a structured error.
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Err(PlatformError::unavailable(
                "show_notification",
                "macOS notifications require an application bundle with a CFBundleIdentifier",
            ));
        }

        let center = UNUserNotificationCenter::currentNotificationCenter();
        if !AUTHORIZATION_REQUESTED.swap(true, Ordering::SeqCst) {
            let completion = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
            center.requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &completion,
            );
        }

        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let sound = UNNotificationSound::defaultSound();
        content.setSound(Some(&sound));

        let identifier = identifier.map_or_else(default_notification_identifier, str::to_owned);
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&identifier),
            &content,
            None,
        );
        let completion = RcBlock::new(|_error: *mut NSError| {});
        center.addNotificationRequest_withCompletionHandler(&request, Some(&completion));
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, body, identifier);
        Err(PlatformError::unsupported("show_notification"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn validates_title_body_and_identifier() {
        validate_notification("Build finished", "All checks passed", None).unwrap();
        validate_notification("Title", "Body", Some("build-status")).unwrap();

        for (title, body, id) in [
            ("", "Body", None),
            ("   ", "Body", None),
            ("\tTitle", "Body", None),
            ("Title", "", None),
            ("Title", "   ", None),
            ("Title", "Body\nline", None),
            ("Title", "Body", Some("")),
            ("Title", "Body", Some("   ")),
            ("Title", "Body", Some("bad\nid")),
        ] {
            let error = validate_notification(title, body, id).unwrap_err();
            assert_eq!(
                error.kind(),
                &ErrorKind::InvalidInput,
                "expected invalid input for {title:?}/{body:?}/{id:?}"
            );
        }

        let long_title = "t".repeat(MAX_NOTIFICATION_TITLE_LEN + 1);
        let error = validate_notification(&long_title, "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        let long_body = "b".repeat(MAX_NOTIFICATION_BODY_LEN + 1);
        let error = validate_notification("Title", &long_body, None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        let long_id = "i".repeat(MAX_NOTIFICATION_IDENTIFIER_LEN + 1);
        let error = validate_notification("Title", "Body", Some(&long_id)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        let max_title = "t".repeat(MAX_NOTIFICATION_TITLE_LEN);
        let max_body = "b".repeat(MAX_NOTIFICATION_BODY_LEN);
        validate_notification(&max_title, &max_body, None).unwrap();
    }

    #[test]
    fn default_identifiers_are_unique_and_safe() {
        let first = default_notification_identifier();
        let second = default_notification_identifier();
        assert_ne!(first, second);
        assert!(!first.is_empty());
        assert!(!first.chars().any(char::is_control));
        validate_notification("Title", "Body", Some(&first)).unwrap();
    }

    #[test]
    fn parses_and_sanitizes_notification_activations() {
        let event = NotificationActivation::from_parts(
            "build-42",
            Some("Build finished"),
            Some("All checks passed"),
            None,
        )
        .expect("valid activation");
        assert_eq!(event.identifier, "build-42");
        assert_eq!(event.title.as_deref(), Some("Build finished"));
        assert_eq!(event.body.as_deref(), Some("All checks passed"));
        assert!(event.action_identifier.is_none());
        assert!(event.is_default_action());
        validate_notification_activation(&event).unwrap();

        let action =
            NotificationActivation::from_parts("build-42", Some("  "), Some(""), Some("open"))
                .expect("valid custom action");
        assert!(action.title.is_none());
        assert!(action.body.is_none());
        assert_eq!(action.action_identifier.as_deref(), Some("open"));
        assert!(!action.is_default_action());

        let long_title = "t".repeat(MAX_NOTIFICATION_TITLE_LEN + 10);
        let long_body = "b".repeat(MAX_NOTIFICATION_BODY_LEN + 10);
        let long_action = "a".repeat(MAX_NOTIFICATION_IDENTIFIER_LEN + 1);
        let truncated =
            NotificationActivation::from_parts("id", Some(&long_title), Some(&long_body), None)
                .expect("long content is truncated");
        assert_eq!(
            truncated.title.as_deref().map(str::len),
            Some(MAX_NOTIFICATION_TITLE_LEN)
        );
        assert_eq!(
            truncated.body.as_deref().map(str::len),
            Some(MAX_NOTIFICATION_BODY_LEN)
        );
        validate_notification_activation(&truncated).unwrap();

        for (identifier, action) in [
            ("", None),
            ("   ", None),
            ("bad\nid", None),
            ("bad\0id", None),
            ("id", Some("")),
            ("id", Some("   ")),
            ("id", Some("bad\nid")),
        ] {
            let error =
                NotificationActivation::from_parts(identifier, None, None, action).unwrap_err();
            assert_eq!(
                error.kind(),
                &ErrorKind::InvalidInput,
                "identifier {identifier:?} action {action:?}"
            );
        }
        let long_id = "i".repeat(MAX_NOTIFICATION_IDENTIFIER_LEN + 1);
        assert_eq!(
            NotificationActivation::from_parts(&long_id, None, None, None)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            NotificationActivation::from_parts("id", None, None, Some(&long_action))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[test]
    fn activation_queue_is_bounded_and_forwards_callbacks() {
        // This test is the only one touching the process-wide queue.
        let _ = drain_notification_activations();
        clear_notification_activation_callback();

        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_callback = Arc::clone(&seen);
        set_notification_activation_callback(move |event: &NotificationActivation| {
            seen_callback.lock().unwrap().push(event.identifier.clone());
        });

        for index in 0..(MAX_QUEUED_NOTIFICATION_ACTIVATIONS + 4) {
            let event = NotificationActivation::from_parts(
                &format!("event-{index}"),
                Some("Title"),
                Some("Body"),
                None,
            )
            .unwrap();
            push_activation(event);
        }
        {
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), MAX_QUEUED_NOTIFICATION_ACTIVATIONS + 4);
            assert_eq!(seen.first().map(String::as_str), Some("event-0"));
            assert_eq!(
                seen.last().map(String::as_str),
                Some(format!("event-{}", MAX_QUEUED_NOTIFICATION_ACTIVATIONS + 3).as_str())
            );
        }

        let drained = drain_notification_activations();
        assert_eq!(drained.len(), MAX_QUEUED_NOTIFICATION_ACTIVATIONS);
        assert_eq!(drained.first().unwrap().identifier, "event-4");
        assert_eq!(
            drained.last().unwrap().identifier,
            format!("event-{}", MAX_QUEUED_NOTIFICATION_ACTIVATIONS + 3)
        );
        assert!(try_recv_notification_activation().is_none());

        let event = NotificationActivation::from_parts("single", None, None, None).unwrap();
        push_activation(event);
        assert_eq!(
            try_recv_notification_activation().map(|event| event.identifier),
            Some("single".to_string())
        );
        assert!(drain_notification_activations().is_empty());

        clear_notification_activation_callback();
        let event = NotificationActivation::from_parts("after-clear", None, None, None).unwrap();
        push_activation(event);
        assert_eq!(
            seen.lock().unwrap().len(),
            MAX_QUEUED_NOTIFICATION_ACTIVATIONS + 5
        );
        let _ = drain_notification_activations();
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn reports_unsupported_off_macos() {
        let error = show_notification("Title", "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = show_notification("", "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        assert_eq!(
            install_notification_delegate().unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            uninstall_notification_delegate().unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert!(!is_notification_delegate_installed());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unbundled_host_reports_unavailable_or_delivers() {
        // Validation runs first and never touches UserNotifications.
        let error = show_notification("", "Body", None).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        // Unbundled test binaries must get a structured Unavailable error
        // instead of triggering UserNotifications' process abort. If a host
        // ever runs this test bundled, a submitted request is acceptable too.
        match show_notification("Trel test", "Notification smoke", Some("trel-test")) {
            Ok(()) => {}
            Err(error) => assert_eq!(error.kind(), &ErrorKind::Unavailable),
        }

        // Installing the delegate must likewise never abort an unbundled or
        // non-main-thread test process.
        assert_eq!(
            install_notification_delegate().unwrap_err().kind(),
            &ErrorKind::Unavailable
        );
        assert!(!is_notification_delegate_installed());
    }
}
