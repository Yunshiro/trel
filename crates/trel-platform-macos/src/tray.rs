//! Menu bar status item (system tray) support.
//!
//! [`Tray`] wraps an AppKit `NSStatusItem` created through
//! `NSStatusBar.systemStatusBar` with a title, optional tooltip, optional
//! icon (a local image file or an SF Symbol name), visibility control and an
//! [`NSMenu`](objc2_app_kit::NSMenu) of action items and separators.
//!
//! Menu item clicks are routed through a shared Objective-C target object to
//! a bounded per-tray event queue read with [`Tray::try_recv_event`] or
//! [`Tray::drain_events`]. An optional callback can be installed with
//! [`Tray::set_event_callback`] and runs on the AppKit main thread in
//! addition to queueing the event. Nothing is printed by the crate.
//!
//! Configuration and menu inputs are validated before any thread check or
//! AppKit call. Creating and mutating a tray requires the main thread; calls
//! from other threads return [`crate::ErrorKind::Unavailable`]. Dropping a
//! tray removes its status item from the system status bar (on the main
//! thread; drop trays on the main thread) and [`Tray::remove`] does so
//! explicitly. On non-macOS targets validation runs normally and platform
//! operations return [`crate::ErrorKind::Unsupported`].

use std::path::PathBuf;

use crate::error::PlatformError;

/// Maximum tray title length in Unicode scalar values.
pub const MAX_TRAY_TITLE_LEN: usize = 128;
/// Maximum tray tooltip length in Unicode scalar values.
pub const MAX_TRAY_TOOLTIP_LEN: usize = 256;
/// Maximum tray menu entry count (items plus separators).
pub const MAX_TRAY_MENU_ITEMS: usize = 64;
/// Maximum tray menu item id length in Unicode scalar values.
pub const MAX_TRAY_ID_LEN: usize = 64;
/// Maximum tray menu item label length in Unicode scalar values.
pub const MAX_TRAY_LABEL_LEN: usize = 128;
/// Maximum icon path or system symbol length in Unicode scalar values.
pub const MAX_TRAY_ICON_LEN: usize = 1024;
/// Maximum number of queued tray click events retained per tray.
pub const MAX_QUEUED_TRAY_EVENTS: usize = 32;

/// Icon shown in the menu bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayIcon {
    /// Path to a local image file loaded with `NSImage initWithContentsOfFile:`.
    File(PathBuf),
    /// SF Symbol name passed to `NSImage imageWithSystemSymbolName:`.
    SystemSymbol(String),
}

impl TrayIcon {
    fn validate(&self) -> Result<(), PlatformError> {
        match self {
            TrayIcon::File(path) => {
                let Some(path) = path.to_str() else {
                    return Err(PlatformError::invalid_input(
                        "tray",
                        "icon path must be valid UTF-8",
                    ));
                };
                validate_text("tray", "icon path", path, MAX_TRAY_ICON_LEN)
            }
            TrayIcon::SystemSymbol(symbol) => {
                validate_text("tray", "system symbol", symbol, MAX_TRAY_ID_LEN)
            }
        }
    }
}

/// A clickable tray menu action item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenuItem {
    /// Stable non-empty identifier reported in [`TrayEvent::id`].
    pub id: String,
    /// Visible menu label.
    pub label: String,
    /// Whether the item can be selected.
    pub enabled: bool,
    /// Whether the item shows a check mark.
    pub checked: bool,
}

impl TrayMenuItem {
    /// Creates an enabled, unchecked menu item.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
            checked: false,
        }
    }

    /// Sets whether the item is enabled.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Sets whether the item shows a check mark.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

/// One entry in a tray menu: an action item or a separator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayMenuEntry {
    /// A clickable action item.
    Item(TrayMenuItem),
    /// A non-clickable separator line.
    Separator,
}

impl TrayMenuEntry {
    /// Creates an action item entry.
    pub fn item(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Item(TrayMenuItem::new(id, label))
    }

    /// Creates a separator entry.
    pub const fn separator() -> Self {
        Self::Separator
    }
}

/// Configuration for a new [`Tray`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayConfig {
    /// Status item title (for example a short label or glyph).
    pub title: String,
    /// Optional hover tooltip.
    pub tooltip: Option<String>,
    /// Optional menu bar icon (file path or SF Symbol).
    pub icon: Option<TrayIcon>,
    /// Initial visibility. A hidden tray still exists until removed/dropped.
    pub visible: bool,
    /// Menu entries shown when the status item is clicked.
    pub menu: Vec<TrayMenuEntry>,
}

impl TrayConfig {
    /// Creates a visible tray configuration with an empty menu.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            tooltip: None,
            icon: None,
            visible: true,
            menu: Vec::new(),
        }
    }

    /// Sets the hover tooltip.
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Sets the tray icon.
    pub fn icon(mut self, icon: TrayIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Sets the initial visibility.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Replaces the menu entries.
    pub fn menu(mut self, menu: Vec<TrayMenuEntry>) -> Self {
        self.menu = menu;
        self
    }
}

/// A tray menu item click, reported with the item's stable id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayEvent {
    /// Identifier of the clicked [`TrayMenuItem`].
    pub id: String,
}

impl TrayEvent {
    /// Returns the clicked item identifier.
    pub fn id(&self) -> &str {
        &self.id
    }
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

/// Validates tray menu entries without touching AppKit.
pub fn validate_tray_menu(menu: &[TrayMenuEntry]) -> Result<(), PlatformError> {
    if menu.len() > MAX_TRAY_MENU_ITEMS {
        return Err(PlatformError::invalid_input(
            "tray_menu",
            format!("tray menu must have at most {MAX_TRAY_MENU_ITEMS} entries"),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for entry in menu {
        if let TrayMenuEntry::Item(item) = entry {
            validate_text("tray_menu", "item id", &item.id, MAX_TRAY_ID_LEN)?;
            validate_text("tray_menu", "item label", &item.label, MAX_TRAY_LABEL_LEN)?;
            if !seen.insert(item.id.as_str()) {
                return Err(PlatformError::invalid_input(
                    "tray_menu",
                    format!("duplicate tray menu item id `{}`", item.id),
                ));
            }
        }
    }
    Ok(())
}

/// Validates a tray configuration without touching AppKit.
pub fn validate_tray_config(config: &TrayConfig) -> Result<(), PlatformError> {
    validate_text("tray", "title", &config.title, MAX_TRAY_TITLE_LEN)?;
    if let Some(tooltip) = &config.tooltip {
        validate_text("tray", "tooltip", tooltip, MAX_TRAY_TOOLTIP_LEN)?;
    }
    if let Some(icon) = &config.icon {
        icon.validate()?;
    }
    validate_tray_menu(&config.menu)
}

/// A menu bar status item attached to the current process.
pub struct Tray {
    #[cfg(target_os = "macos")]
    inner: Option<mac::TrayInner>,
    #[cfg(not(target_os = "macos"))]
    _private: (),
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        #[cfg(target_os = "macos")]
        {
            f.debug_struct("Tray")
                .field("installed", &self.inner.is_some())
                .finish()
        }
        #[cfg(not(target_os = "macos"))]
        {
            f.debug_struct("Tray").finish()
        }
    }
}

impl Tray {
    /// Creates and installs a status item with the given configuration.
    ///
    /// Returns [`crate::ErrorKind::InvalidInput`] for invalid
    /// configuration, [`crate::ErrorKind::Unavailable`] off the main thread
    /// on macOS, and [`crate::ErrorKind::Unsupported`] on other targets.
    pub fn create(config: TrayConfig) -> Result<Self, PlatformError> {
        validate_tray_config(&config)?;
        #[cfg(target_os = "macos")]
        {
            mac::TrayInner::create(&config).map(|inner| Self { inner: Some(inner) })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = config;
            Err(PlatformError::unsupported("tray"))
        }
    }

    /// Updates the status item title.
    pub fn set_title(&mut self, title: &str) -> Result<(), PlatformError> {
        validate_text("tray_set_title", "title", title, MAX_TRAY_TITLE_LEN)?;
        #[cfg(target_os = "macos")]
        {
            self.inner_mut("tray_set_title")?.set_title(title)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = title;
            Err(PlatformError::unsupported("tray_set_title"))
        }
    }

    /// Updates or clears the hover tooltip.
    pub fn set_tooltip(&mut self, tooltip: Option<&str>) -> Result<(), PlatformError> {
        if let Some(tooltip) = tooltip {
            validate_text("tray_set_tooltip", "tooltip", tooltip, MAX_TRAY_TOOLTIP_LEN)?;
        }
        #[cfg(target_os = "macos")]
        {
            self.inner_mut("tray_set_tooltip")?.set_tooltip(tooltip)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = tooltip;
            Err(PlatformError::unsupported("tray_set_tooltip"))
        }
    }

    /// Updates or clears the icon and applies the current title/tooltip so
    /// AppKit lays the status item out consistently.
    pub fn set_icon(&mut self, icon: Option<&TrayIcon>) -> Result<(), PlatformError> {
        if let Some(icon) = icon {
            icon.validate()?;
        }
        #[cfg(target_os = "macos")]
        {
            self.inner_mut("tray_set_icon")?.set_icon(icon)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = icon;
            Err(PlatformError::unsupported("tray_set_icon"))
        }
    }

    /// Shows or hides the status item without removing it.
    pub fn set_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
        #[cfg(target_os = "macos")]
        {
            self.inner_mut("tray_set_visible")?.set_visible(visible)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = visible;
            Err(PlatformError::unsupported("tray_set_visible"))
        }
    }

    /// Returns whether the status item is currently visible.
    pub fn is_visible(&self) -> Result<bool, PlatformError> {
        #[cfg(target_os = "macos")]
        {
            self.inner("tray_is_visible")?.is_visible()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(PlatformError::unsupported("tray_is_visible"))
        }
    }

    /// Replaces the menu shown when the status item is clicked.
    pub fn set_menu(&mut self, menu: &[TrayMenuEntry]) -> Result<(), PlatformError> {
        validate_tray_menu(menu)?;
        #[cfg(target_os = "macos")]
        {
            self.inner_mut("tray_set_menu")?.set_menu(menu)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = menu;
            Err(PlatformError::unsupported("tray_set_menu"))
        }
    }

    /// Removes the status item explicitly. Dropping a `Tray` does the same.
    pub fn remove(self) -> Result<(), PlatformError> {
        #[cfg(target_os = "macos")]
        {
            crate::require_main_thread("tray_remove")?;
            let mut this = self;
            if let Some(mut inner) = this.inner.take() {
                inner.remove();
            }
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(PlatformError::unsupported("tray_remove"))
        }
    }

    /// Installs a callback invoked (in addition to queueing) on menu item
    /// clicks. The callback runs on the AppKit main thread.
    pub fn set_event_callback<F>(&mut self, callback: F) -> Result<(), PlatformError>
    where
        F: Fn(&TrayEvent) + Send + Sync + 'static,
    {
        #[cfg(target_os = "macos")]
        {
            self.inner_mut("tray_set_callback")?
                .set_callback(Some(std::sync::Arc::new(callback)))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = callback;
            Err(PlatformError::unsupported("tray_set_callback"))
        }
    }

    /// Removes any installed click callback.
    pub fn clear_event_callback(&mut self) -> Result<(), PlatformError> {
        #[cfg(target_os = "macos")]
        {
            self.inner_mut("tray_set_callback")?.set_callback(None)
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err(PlatformError::unsupported("tray_set_callback"))
        }
    }

    /// Removes and returns the oldest queued click event.
    pub fn try_recv_event(&self) -> Option<TrayEvent> {
        #[cfg(target_os = "macos")]
        {
            self.inner.as_ref().and_then(|inner| inner.try_recv_event())
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }

    /// Removes and returns all queued click events in click order.
    pub fn drain_events(&self) -> Vec<TrayEvent> {
        #[cfg(target_os = "macos")]
        {
            self.inner
                .as_ref()
                .map(|inner| inner.drain_events())
                .unwrap_or_default()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Vec::new()
        }
    }

    #[cfg(target_os = "macos")]
    fn inner(&self, operation: &'static str) -> Result<&mac::TrayInner, PlatformError> {
        self.inner.as_ref().ok_or_else(|| {
            PlatformError::unavailable(operation, "the tray status item has been removed")
        })
    }

    #[cfg(target_os = "macos")]
    fn inner_mut(&mut self, operation: &'static str) -> Result<&mut mac::TrayInner, PlatformError> {
        self.inner.as_mut().ok_or_else(|| {
            PlatformError::unavailable(operation, "the tray status item has been removed")
        })
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
    use objc2::{
        define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
    };
    use objc2_app_kit::{
        NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem, NSStatusBar,
        NSStatusItem, NSVariableStatusItemLength,
    };
    use objc2_foundation::NSString;

    pub(super) type TrayCallback = Arc<dyn Fn(&TrayEvent) + Send + Sync>;

    pub(super) struct TrayShared {
        pub(super) ids: Vec<String>,
        pub(super) queue: VecDeque<TrayEvent>,
        pub(super) callback: Option<TrayCallback>,
    }

    struct TrayTargetIvars {
        shared: Arc<Mutex<TrayShared>>,
    }

    define_class!(
        // SAFETY: `NSObject` has no subclassing requirements and
        // `TrayMenuTarget` does not implement `Drop`.
        #[unsafe(super(NSObject))]
        #[name = "TrelTrayMenuTarget"]
        #[ivars = TrayTargetIvars]
        struct TrayMenuTarget;

        impl TrayMenuTarget {
            #[unsafe(method(trayItemClicked:))]
            fn tray_item_clicked(&self, sender: &NSMenuItem) {
                emit_for_tag(&self.ivars().shared, sender.tag());
            }
        }

        unsafe impl NSObjectProtocol for TrayMenuTarget {}
    );

    impl TrayMenuTarget {
        fn new(shared: Arc<Mutex<TrayShared>>) -> Retained<Self> {
            let this = Self::alloc().set_ivars(TrayTargetIvars { shared });
            // SAFETY: `NSObject`'s `init` is its designated initializer.
            unsafe { msg_send![super(this), init] }
        }
    }

    /// Queues the click for the item at `tag` and invokes any callback.
    ///
    /// Returns the emitted event, or `None` when `tag` does not identify a
    /// menu action item (for example a separator or a stale menu item).
    pub(super) fn emit_for_tag(shared: &Arc<Mutex<TrayShared>>, tag: isize) -> Option<TrayEvent> {
        let tag = usize::try_from(tag).ok()?;
        let (event, callback) = {
            let mut guard = match shared.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            let id = guard.ids.get(tag)?.clone();
            let event = TrayEvent { id };
            if guard.queue.len() >= MAX_QUEUED_TRAY_EVENTS {
                guard.queue.pop_front();
            }
            guard.queue.push_back(event.clone());
            (event.clone(), guard.callback.clone())
        };
        if let Some(callback) = callback {
            callback(&event);
        }
        Some(event)
    }

    pub(super) struct TrayInner {
        item: Option<Retained<NSStatusItem>>,
        menu: Option<Retained<NSMenu>>,
        target: Retained<TrayMenuTarget>,
        shared: Arc<Mutex<TrayShared>>,
    }

    impl TrayInner {
        pub(super) fn create(config: &TrayConfig) -> Result<Self, PlatformError> {
            let mtm = crate::require_main_thread("tray")?;
            let item =
                NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
            let shared = Arc::new(Mutex::new(TrayShared {
                ids: menu_item_ids(&config.menu),
                queue: VecDeque::new(),
                callback: None,
            }));
            let target = TrayMenuTarget::new(shared.clone());
            let menu = build_menu(&config.menu, &target, mtm);
            item.setMenu(Some(&menu));
            let mut inner = Self {
                item: Some(item),
                menu: Some(menu),
                target,
                shared,
            };
            inner.apply_title(&config.title)?;
            inner.apply_tooltip(config.tooltip.as_deref())?;
            inner.apply_icon(config.icon.as_ref())?;
            inner.set_visible(config.visible)?;
            Ok(inner)
        }

        pub(super) fn set_title(&mut self, title: &str) -> Result<(), PlatformError> {
            let _mtm = crate::require_main_thread("tray_set_title")?;
            self.apply_title(title)
        }

        fn apply_title(&mut self, title: &str) -> Result<(), PlatformError> {
            let mtm = crate::require_main_thread("tray_set_title")?;
            let Some(item) = &self.item else {
                return Err(PlatformError::unavailable(
                    "tray_set_title",
                    "the tray status item has been removed",
                ));
            };
            if let Some(button) = item.button(mtm) {
                button.setTitle(&NSString::from_str(title));
            }
            Ok(())
        }

        pub(super) fn set_tooltip(&mut self, tooltip: Option<&str>) -> Result<(), PlatformError> {
            let _mtm = crate::require_main_thread("tray_set_tooltip")?;
            self.apply_tooltip(tooltip)
        }

        fn apply_tooltip(&mut self, tooltip: Option<&str>) -> Result<(), PlatformError> {
            let mtm = crate::require_main_thread("tray_set_tooltip")?;
            let Some(item) = &self.item else {
                return Err(PlatformError::unavailable(
                    "tray_set_tooltip",
                    "the tray status item has been removed",
                ));
            };
            if let Some(button) = item.button(mtm) {
                match tooltip {
                    Some(tooltip) => button.setToolTip(Some(&NSString::from_str(tooltip))),
                    None => button.setToolTip(None),
                }
            }
            Ok(())
        }

        pub(super) fn set_icon(&mut self, icon: Option<&TrayIcon>) -> Result<(), PlatformError> {
            let _mtm = crate::require_main_thread("tray_set_icon")?;
            self.apply_icon(icon)
        }

        fn apply_icon(&mut self, icon: Option<&TrayIcon>) -> Result<(), PlatformError> {
            let mtm = crate::require_main_thread("tray_set_icon")?;
            let Some(item) = &self.item else {
                return Err(PlatformError::unavailable(
                    "tray_set_icon",
                    "the tray status item has been removed",
                ));
            };
            let image = match icon {
                None => None,
                Some(TrayIcon::File(path)) => {
                    if !path.is_file() {
                        return Err(PlatformError::not_found(
                            "tray_icon",
                            format!("tray icon file `{}` does not exist", path.display()),
                        ));
                    }
                    let path = NSString::from_str(&path.to_string_lossy());
                    NSImage::initWithContentsOfFile(NSImage::alloc(), &path)
                }
                Some(TrayIcon::SystemSymbol(symbol)) => {
                    let description = NSString::from_str("Tray icon");
                    NSImage::imageWithSystemSymbolName_accessibilityDescription(
                        &NSString::from_str(symbol),
                        Some(&description),
                    )
                }
            };
            if icon.is_some() && image.is_none() {
                return Err(PlatformError::invalid_input(
                    "tray_icon",
                    "tray icon could not be loaded (missing file or unknown system symbol)",
                ));
            }
            if let Some(button) = item.button(mtm) {
                button.setImage(image.as_deref());
            }
            Ok(())
        }

        pub(super) fn set_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
            let _mtm = crate::require_main_thread("tray_set_visible")?;
            let Some(item) = &self.item else {
                return Err(PlatformError::unavailable(
                    "tray_set_visible",
                    "the tray status item has been removed",
                ));
            };
            item.setVisible(visible);
            Ok(())
        }

        pub(super) fn is_visible(&self) -> Result<bool, PlatformError> {
            let _mtm = crate::require_main_thread("tray_is_visible")?;
            let Some(item) = &self.item else {
                return Err(PlatformError::unavailable(
                    "tray_is_visible",
                    "the tray status item has been removed",
                ));
            };
            Ok(item.isVisible())
        }

        pub(super) fn set_menu(&mut self, menu: &[TrayMenuEntry]) -> Result<(), PlatformError> {
            let mtm = crate::require_main_thread("tray_set_menu")?;
            let Some(item) = &self.item else {
                return Err(PlatformError::unavailable(
                    "tray_set_menu",
                    "the tray status item has been removed",
                ));
            };
            let ids = menu_item_ids(menu);
            {
                let mut guard = match self.shared.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                guard.ids = ids;
            }
            let new_menu = build_menu(menu, &self.target, mtm);
            item.setMenu(Some(&new_menu));
            self.menu = Some(new_menu);
            Ok(())
        }

        pub(super) fn set_callback(
            &mut self,
            callback: Option<TrayCallback>,
        ) -> Result<(), PlatformError> {
            let mut guard = match self.shared.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.callback = callback;
            Ok(())
        }

        pub(super) fn try_recv_event(&self) -> Option<TrayEvent> {
            let mut guard = match self.shared.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.queue.pop_front()
        }

        pub(super) fn drain_events(&self) -> Vec<TrayEvent> {
            let mut guard = match self.shared.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.queue.drain(..).collect()
        }

        pub(super) fn remove(&mut self) {
            if let Some(item) = self.item.take() {
                item.setMenu(None);
                NSStatusBar::systemStatusBar().removeStatusItem(&item);
            }
            self.menu = None;
        }
    }

    impl Drop for TrayInner {
        fn drop(&mut self) {
            // AppKit calls must run on the main thread. A tray created on the
            // main thread is expected to be dropped there as well; if it is
            // dropped from another thread we release the references without
            // calling into AppKit.
            if self.item.is_some() && MainThreadMarker::new().is_some() {
                self.remove();
            }
        }
    }

    fn menu_item_ids(menu: &[TrayMenuEntry]) -> Vec<String> {
        menu.iter()
            .filter_map(|entry| match entry {
                TrayMenuEntry::Item(item) => Some(item.id.clone()),
                TrayMenuEntry::Separator => None,
            })
            .collect()
    }

    fn build_menu(
        entries: &[TrayMenuEntry],
        target: &TrayMenuTarget,
        mtm: MainThreadMarker,
    ) -> Retained<NSMenu> {
        let menu = NSMenu::new(mtm);
        let mut tag: isize = 0;
        let target_object = target as *const TrayMenuTarget as *const AnyObject;
        for entry in entries {
            match entry {
                TrayMenuEntry::Separator => {
                    let item = NSMenuItem::separatorItem(mtm);
                    menu.addItem(&item);
                }
                TrayMenuEntry::Item(def) => {
                    // SAFETY: `NSMenuItem` is created on the main thread;
                    // the selector matches `TrayMenuTarget::tray_item_clicked`.
                    let item = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            NSMenuItem::alloc(mtm),
                            &NSString::from_str(&def.label),
                            Some(sel!(trayItemClicked:)),
                            &NSString::from_str(""),
                        )
                    };
                    item.setEnabled(def.enabled);
                    item.setState(if def.checked {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });
                    item.setTag(tag);
                    // SAFETY: `target` is an `NSObject` subclass and stays
                    // alive as long as the menu is owned by `TrayInner`.
                    unsafe {
                        item.setTarget(Some(&*target_object));
                    }
                    menu.addItem(&item);
                    tag += 1;
                }
            }
        }
        menu
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn valid_config() -> TrayConfig {
        TrayConfig::new("T")
            .tooltip("Trel host")
            .icon(TrayIcon::SystemSymbol("star".to_string()))
            .menu(vec![
                TrayMenuEntry::Item(TrayMenuItem::new("show", "Show").checked(true)),
                TrayMenuEntry::Item(TrayMenuItem::new("quit", "Quit").enabled(false)),
                TrayMenuEntry::separator(),
            ])
    }

    #[test]
    fn validates_config_and_menu() {
        validate_tray_config(&valid_config()).expect("valid tray config");
        validate_tray_menu(&[]).expect("empty menu is valid");
        validate_tray_menu(&[TrayMenuEntry::separator()]).expect("separator-only menu is valid");

        for title in ["", "   ", "bad\ntitle", "bad\0title"] {
            let config = TrayConfig::new(title);
            assert_eq!(
                validate_tray_config(&config).unwrap_err().kind(),
                &ErrorKind::InvalidInput,
                "title {title:?}"
            );
        }
        let long_title = "t".repeat(MAX_TRAY_TITLE_LEN + 1);
        assert_eq!(
            validate_tray_config(&TrayConfig::new(&long_title))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );

        for tooltip in ["", "   ", "bad\ntip"] {
            let config = TrayConfig::new("T").tooltip(tooltip);
            assert_eq!(
                validate_tray_config(&config).unwrap_err().kind(),
                &ErrorKind::InvalidInput,
                "tooltip {tooltip:?}"
            );
        }
        let long_tooltip = "a".repeat(MAX_TRAY_TOOLTIP_LEN + 1);
        assert_eq!(
            validate_tray_config(&TrayConfig::new("T").tooltip(&long_tooltip))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );

        for icon in [
            TrayIcon::File(PathBuf::new()),
            TrayIcon::File(PathBuf::from("bad\npath")),
            TrayIcon::SystemSymbol(String::new()),
            TrayIcon::SystemSymbol("bad\0symbol".to_string()),
        ] {
            let config = TrayConfig::new("T").icon(icon.clone());
            assert_eq!(
                validate_tray_config(&config).unwrap_err().kind(),
                &ErrorKind::InvalidInput,
                "icon {icon:?}"
            );
        }
        let long_path = "p".repeat(MAX_TRAY_ICON_LEN + 1);
        assert_eq!(
            validate_tray_config(
                &TrayConfig::new("T").icon(TrayIcon::File(PathBuf::from(long_path)))
            )
            .unwrap_err()
            .kind(),
            &ErrorKind::InvalidInput
        );

        for (id, label) in [
            ("", "Label"),
            ("   ", "Label"),
            ("bad\nid", "Label"),
            ("ok", ""),
            ("ok", "   "),
            ("ok", "bad\tlabel"),
        ] {
            let menu = vec![TrayMenuEntry::item(id, label)];
            assert_eq!(
                validate_tray_menu(&menu).unwrap_err().kind(),
                &ErrorKind::InvalidInput,
                "id {id:?} label {label:?}"
            );
        }
        let long_id = "i".repeat(MAX_TRAY_ID_LEN + 1);
        let long_label = "l".repeat(MAX_TRAY_LABEL_LEN + 1);
        assert_eq!(
            validate_tray_menu(&[TrayMenuEntry::item(&long_id, "ok")])
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            validate_tray_menu(&[TrayMenuEntry::item("ok", &long_label)])
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );

        let duplicates = vec![
            TrayMenuEntry::item("same", "One"),
            TrayMenuEntry::item("same", "Two"),
        ];
        assert_eq!(
            validate_tray_menu(&duplicates).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );

        let too_many = vec![TrayMenuEntry::separator(); MAX_TRAY_MENU_ITEMS + 1];
        assert_eq!(
            validate_tray_menu(&too_many).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn operations_are_unsupported_off_macos() {
        let error = Tray::create(valid_config()).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = Tray::create(TrayConfig::new("")).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn non_main_thread_creation_is_unavailable_after_validation() {
        // Test threads are not the process main thread, so creation fails
        // with Unavailable without touching AppKit.
        let error = Tray::create(valid_config()).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unavailable);
        assert!(error.operation() == "tray");

        let error = Tray::create(TrayConfig::new("")).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn click_queue_is_bounded_and_callback_runs() {
        use std::collections::VecDeque;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};

        let callback_count = Arc::new(AtomicUsize::new(0));
        let callback_counter = callback_count.clone();
        let shared = Arc::new(Mutex::new(mac::TrayShared {
            ids: vec!["show".to_string(), "quit".to_string()],
            queue: VecDeque::new(),
            callback: Some(Arc::new(move |event: &TrayEvent| {
                if event.id() == "show" {
                    callback_counter.fetch_add(1, Ordering::SeqCst);
                }
            })),
        }));

        // Unknown/negative tags are ignored (separators and stale menus).
        assert!(mac::emit_for_tag(&shared, -1).is_none());
        assert!(mac::emit_for_tag(&shared, 9).is_none());
        assert_eq!(shared.lock().unwrap().queue.len(), 0);

        let first = mac::emit_for_tag(&shared, 0).expect("click event");
        assert_eq!(first.id(), "show");
        assert_eq!(callback_count.load(Ordering::SeqCst), 1);

        for _ in 0..(MAX_QUEUED_TRAY_EVENTS + 5) {
            let _ = mac::emit_for_tag(&shared, 1);
        }
        let guard = shared.lock().unwrap();
        assert_eq!(guard.queue.len(), MAX_QUEUED_TRAY_EVENTS);
        // The show event and oldest quit clicks were dropped; the retained
        // window is the newest MAX_QUEUED_TRAY_EVENTS quit clicks.
        assert_eq!(guard.queue.front().unwrap().id(), "quit");
        assert_eq!(guard.queue.back().unwrap().id(), "quit");
        drop(guard);
        assert_eq!(callback_count.load(Ordering::SeqCst), 1);
    }
}
