//! Tray icon model and documented Linux backend boundary.
//!
//! Linux has no cross-desktop tray standard in X11 or Wayland core. The
//! modern mechanism is StatusNotifierItem (SNI) over the D-Bus session bus
//! (`org.kde.StatusNotifierWatcher` / `org.freedesktop.StatusNotifierWatcher`
//! plus a D-Bus object exported by the app); legacy XEmbed `_NET_SYSTEM_TRAY`
//! is X11-only and deprecated, and stock GNOME shows SNI only with an
//! extension. Implementing SNI correctly requires a D-Bus client/server
//! stack (a heavy dependency) or hand-written D-Bus marshalling, and there is
//! no portable command-line tool for arbitrary tray icons. This crate is
//! std-only, so it does **not** ship a broken shell-widget fallback.
//!
//! What is available:
//!
//! - A validated portable model: [`TrayMenuItem`], [`TrayMenu`],
//!   [`TrayIconSpec`] (id, tooltip, opaque icon bytes, menu) with bounded
//!   sizes and control-character checks. Hosts can use it for in-app menus or
//!   pass it to a host-side SNI backend.
//! - [`TrayEvent`] and [`TrayEventQueue`]: a bounded event queue (capacity
//!   clamped to `1..=MAX_QUEUED_TRAY_EVENTS`, oldest dropped first) that
//!   validates menu item ids; future backends and host tests can use it.
//! - [`TrayIcon::new`]: validates nothing further because [`TrayIconSpec`] is
//!   already validated, then returns [`crate::ErrorKind::Unsupported`] with
//!   a boundary explanation on Linux (and on non-Linux targets). The type is
//!   intentionally not constructible until a real SNI backend exists.
//! - [`backend_status`]: reports `available: false` with the boundary detail.
//!
//! There is no fake success, no partial event delivery and no subprocess
//! fallback (`yad`/`zenity` are not standard). Hosts that need a tray on
//! Linux today should render tray-like UI in-app or integrate SNI directly.

use std::collections::VecDeque;

use crate::command::BackendStatus;
use crate::error::PlatformError;

/// Maximum number of items (including separators) in a tray menu.
pub const MAX_TRAY_MENU_ITEMS: usize = 32;
/// Maximum tray menu item id length in Unicode scalar values.
pub const MAX_TRAY_ITEM_ID_LEN: usize = 64;
/// Maximum tray menu label length in Unicode scalar values.
pub const MAX_TRAY_LABEL_LEN: usize = 128;
/// Maximum tray tooltip length in Unicode scalar values.
pub const MAX_TRAY_TOOLTIP_LEN: usize = 256;
/// Maximum opaque tray icon payload size in bytes.
pub const MAX_TRAY_ICON_BYTES: usize = 256 * 1024;
/// Maximum number of events retained by a [`TrayEventQueue`].
pub const MAX_QUEUED_TRAY_EVENTS: usize = 32;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const LINUX_TRAY_BOUNDARY: &str = "Linux tray icons require StatusNotifierItem over D-Bus, which is not implemented in this std-only crate; use an in-app menu/tray or a host-side SNI backend";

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

fn validate_tooltip(operation: &'static str, tooltip: &str) -> Result<(), PlatformError> {
    if tooltip.chars().count() > MAX_TRAY_TOOLTIP_LEN {
        return Err(PlatformError::invalid_input(
            operation,
            format!("tooltip must be at most {MAX_TRAY_TOOLTIP_LEN} characters"),
        ));
    }
    if tooltip.chars().any(char::is_control) {
        return Err(PlatformError::invalid_input(
            operation,
            "tooltip must not contain control characters",
        ));
    }
    Ok(())
}

fn validate_icon(operation: &'static str, icon: &[u8]) -> Result<(), PlatformError> {
    if icon.len() > MAX_TRAY_ICON_BYTES {
        return Err(PlatformError::invalid_input(
            operation,
            format!("icon payload must be at most {MAX_TRAY_ICON_BYTES} bytes"),
        ));
    }
    Ok(())
}

/// One entry in a [`TrayMenu`]: either an actionable item or a separator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenuItem {
    id: Option<String>,
    label: String,
    enabled: bool,
}

impl TrayMenuItem {
    /// Creates an enabled menu item with a validated `id` and `label`.
    pub fn item(id: impl Into<String>, label: impl Into<String>) -> Result<Self, PlatformError> {
        Self::build(id.into(), label.into(), true)
    }

    /// Creates a disabled (greyed-out) menu item with a validated `id` and
    /// `label`.
    pub fn disabled_item(
        id: impl Into<String>,
        label: impl Into<String>,
    ) -> Result<Self, PlatformError> {
        Self::build(id.into(), label.into(), false)
    }

    /// Creates a menu separator.
    pub fn separator() -> Self {
        Self {
            id: None,
            label: String::new(),
            enabled: false,
        }
    }

    fn build(id: String, label: String, enabled: bool) -> Result<Self, PlatformError> {
        validate_menu_item_parts("tray_menu_item", &id, &label)?;
        Ok(Self {
            id: Some(id),
            label,
            enabled,
        })
    }

    fn validate(&self, operation: &'static str) -> Result<(), PlatformError> {
        match &self.id {
            Some(id) => validate_menu_item_parts(operation, id, &self.label),
            None => {
                if !self.label.is_empty() || self.enabled {
                    return Err(PlatformError::invalid_input(
                        operation,
                        "separator must not carry a label or enabled state",
                    ));
                }
                Ok(())
            }
        }
    }

    /// Returns the item id, or `None` for a separator.
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// Returns the item label (empty for a separator).
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Returns whether the item is enabled (`false` for separators and
    /// disabled items).
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Returns `true` for a separator entry.
    pub fn is_separator(&self) -> bool {
        self.id.is_none()
    }
}

fn validate_menu_item_parts(
    operation: &'static str,
    id: &str,
    label: &str,
) -> Result<(), PlatformError> {
    validate_text(operation, "id", id, MAX_TRAY_ITEM_ID_LEN)?;
    validate_text(operation, "label", label, MAX_TRAY_LABEL_LEN)
}

/// Validated tray menu: bounded item count with unique non-separator ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayMenu {
    items: Vec<TrayMenuItem>,
}

impl TrayMenu {
    /// Creates a validated menu from `items`.
    ///
    /// Rejects more than [`MAX_TRAY_MENU_ITEMS`] entries and duplicate item
    /// ids. An empty menu is allowed.
    pub fn new(items: Vec<TrayMenuItem>) -> Result<Self, PlatformError> {
        if items.len() > MAX_TRAY_MENU_ITEMS {
            return Err(PlatformError::invalid_input(
                "tray_menu",
                format!("tray menu must have at most {MAX_TRAY_MENU_ITEMS} items"),
            ));
        }
        let mut ids: Vec<&str> = Vec::new();
        for item in &items {
            item.validate("tray_menu")?;
            if let Some(id) = item.id() {
                if ids.contains(&id) {
                    return Err(PlatformError::invalid_input(
                        "tray_menu",
                        format!("duplicate tray menu item id `{id}`"),
                    ));
                }
                ids.push(id);
            }
        }
        Ok(Self { items })
    }

    /// Creates an empty menu.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Returns the menu entries in display order.
    pub fn items(&self) -> &[TrayMenuItem] {
        &self.items
    }

    /// Returns the number of entries (including separators).
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns `true` when the menu has no entries.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Validated description of a tray icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayIconSpec {
    id: String,
    tooltip: String,
    icon: Vec<u8>,
    menu: TrayMenu,
}

impl TrayIconSpec {
    /// Creates a tray icon specification with a validated id and tooltip
    /// (tooltip may be empty) and opaque icon bytes (may be empty; bounded by
    /// [`MAX_TRAY_ICON_BYTES`]). The menu starts empty.
    pub fn new(
        id: impl Into<String>,
        tooltip: impl Into<String>,
        icon: Vec<u8>,
    ) -> Result<Self, PlatformError> {
        let operation = "tray_icon";
        let id = id.into();
        let tooltip = tooltip.into();
        validate_text(operation, "id", &id, MAX_TRAY_ITEM_ID_LEN)?;
        validate_tooltip(operation, &tooltip)?;
        validate_icon(operation, &icon)?;
        Ok(Self {
            id,
            tooltip,
            icon,
            menu: TrayMenu::default(),
        })
    }

    /// Replaces the icon's menu.
    pub fn with_menu(mut self, menu: TrayMenu) -> Self {
        self.menu = menu;
        self
    }

    /// Replaces the tooltip after validating it.
    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Result<Self, PlatformError> {
        let tooltip = tooltip.into();
        validate_tooltip("tray_icon", &tooltip)?;
        self.tooltip = tooltip;
        Ok(self)
    }

    /// Replaces the opaque icon bytes after validating their size.
    pub fn with_icon(mut self, icon: Vec<u8>) -> Result<Self, PlatformError> {
        validate_icon("tray_icon", &icon)?;
        self.icon = icon;
        Ok(self)
    }

    /// Returns the validated icon id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Returns the validated tooltip (possibly empty).
    pub fn tooltip(&self) -> &str {
        &self.tooltip
    }

    /// Returns the opaque icon payload bytes.
    pub fn icon(&self) -> &[u8] {
        &self.icon
    }

    /// Returns the tray menu.
    pub fn menu(&self) -> &TrayMenu {
        &self.menu
    }
}

/// Event delivered by a tray icon backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    /// Primary click.
    Clicked,
    /// Double click.
    DoubleClicked,
    /// Secondary / context-menu click.
    RightClicked,
    /// A menu item was selected; carries the menu item id.
    MenuItemSelected(String),
}

/// Bounded FIFO queue of tray events with untrusted-id validation.
#[derive(Clone, Debug)]
pub struct TrayEventQueue {
    events: VecDeque<TrayEvent>,
    capacity: usize,
}

impl Default for TrayEventQueue {
    fn default() -> Self {
        Self::new(MAX_QUEUED_TRAY_EVENTS)
    }
}

impl TrayEventQueue {
    /// Creates a queue whose capacity is clamped to `1..=MAX_QUEUED_TRAY_EVENTS`.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.clamp(1, MAX_QUEUED_TRAY_EVENTS);
        Self {
            events: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Returns the effective capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Validates and pushes an event. When the queue is full the oldest event
    /// is dropped first. Invalid menu item ids in [`TrayEvent::MenuItemSelected`]
    /// are rejected with [`crate::ErrorKind::InvalidInput`].
    pub fn push(&mut self, event: TrayEvent) -> Result<(), PlatformError> {
        if let TrayEvent::MenuItemSelected(id) = &event {
            validate_text("tray_event", "menu item id", id, MAX_TRAY_ITEM_ID_LEN)?;
        }
        if self.events.len() >= self.capacity {
            self.events.pop_front();
        }
        self.events.push_back(event);
        Ok(())
    }

    /// Removes and returns the oldest queued event.
    pub fn try_pop(&mut self) -> Option<TrayEvent> {
        self.events.pop_front()
    }

    /// Removes and returns all queued events in FIFO order.
    pub fn drain(&mut self) -> Vec<TrayEvent> {
        self.events.drain(..).collect()
    }

    /// Returns the number of queued events.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// Returns `true` when no events are queued.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

/// Returns a static snapshot of the tray backend.
///
/// Always `available: false` in this crate: the StatusNotifierItem/D-Bus
/// backend is deferred. See the module docs for the boundary.
pub fn backend_status() -> BackendStatus {
    #[cfg(target_os = "linux")]
    {
        BackendStatus {
            available: false,
            backend: "none",
            detail: LINUX_TRAY_BOUNDARY,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        BackendStatus {
            available: false,
            backend: "none",
            detail: "tray icons are only implemented on Linux StatusNotifierItem backends and are deferred in this crate",
        }
    }
}

/// Linux tray icon handle.
///
/// The StatusNotifierItem/D-Bus backend is deferred, so [`TrayIcon::new`]
/// always returns [`crate::ErrorKind::Unsupported`] with a boundary
/// explanation after consuming an already-validated [`TrayIconSpec`]. The
/// type exists so hosts can write against the intended API shape without a
/// fake success path.
#[derive(Debug)]
pub struct TrayIcon {
    _private: (),
}

impl TrayIcon {
    /// Attempts to create a tray icon.
    ///
    /// On Linux this returns [`crate::ErrorKind::Unsupported`] with a boundary
    /// explanation because no StatusNotifierItem/D-Bus backend is bundled; on
    /// other targets it returns the portable `Unsupported` error. Input
    /// validation happens when constructing [`TrayIconSpec`]/[`TrayMenu`]/
    /// [`TrayMenuItem`].
    pub fn new(spec: TrayIconSpec) -> Result<Self, PlatformError> {
        let _ = spec;
        #[cfg(target_os = "linux")]
        {
            Err(PlatformError::new(
                crate::error::ErrorKind::Unsupported,
                "tray_icon",
                LINUX_TRAY_BOUNDARY,
            ))
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(PlatformError::unsupported("tray_icon"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn validates_menu_items_and_menu_limits() {
        let enabled = TrayMenuItem::item("show", "Show Window").unwrap();
        assert_eq!(enabled.id(), Some("show"));
        assert_eq!(enabled.label(), "Show Window");
        assert!(enabled.is_enabled());
        assert!(!enabled.is_separator());

        let disabled = TrayMenuItem::disabled_item("quit", "Quit").unwrap();
        assert!(!disabled.is_enabled());
        assert_eq!(disabled.id(), Some("quit"));

        let separator = TrayMenuItem::separator();
        assert!(separator.is_separator());
        assert_eq!(separator.id(), None);
        assert_eq!(separator.label(), "");
        assert!(!separator.is_enabled());

        for (id, label) in [
            ("", "Label"),
            ("   ", "Label"),
            ("id", ""),
            ("id", "   "),
            ("bad\nid", "Label"),
            ("id", "bad\tlabel"),
        ] {
            assert_eq!(
                TrayMenuItem::item(id, label).unwrap_err().kind(),
                &ErrorKind::InvalidInput,
                "id={id:?} label={label:?}"
            );
        }
        let long_id = "i".repeat(MAX_TRAY_ITEM_ID_LEN + 1);
        assert_eq!(
            TrayMenuItem::item(long_id, "Label").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let long_label = "l".repeat(MAX_TRAY_LABEL_LEN + 1);
        assert_eq!(
            TrayMenuItem::item("id", long_label).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );

        let menu = TrayMenu::new(vec![
            enabled,
            separator,
            TrayMenuItem::item("hide", "Hide").unwrap(),
        ])
        .unwrap();
        assert_eq!(menu.len(), 3);
        assert!(!menu.is_empty());
        assert!(TrayMenu::empty().is_empty());

        // Duplicate ids are rejected.
        let duplicate = TrayMenu::new(vec![
            TrayMenuItem::item("same", "One").unwrap(),
            TrayMenuItem::item("same", "Two").unwrap(),
        ])
        .unwrap_err();
        assert_eq!(duplicate.kind(), &ErrorKind::InvalidInput);

        // Too many entries are rejected (including separators).
        let too_many: Vec<_> = (0..=MAX_TRAY_MENU_ITEMS)
            .map(|_| TrayMenuItem::separator())
            .collect();
        assert_eq!(
            TrayMenu::new(too_many).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let max_items: Vec<_> = (0..MAX_TRAY_MENU_ITEMS)
            .map(|index| TrayMenuItem::item(format!("item-{index}"), "Item").unwrap())
            .collect();
        assert_eq!(TrayMenu::new(max_items).unwrap().len(), MAX_TRAY_MENU_ITEMS);
    }

    #[test]
    fn validates_icon_spec_and_tray_boundary() {
        assert_eq!(
            TrayIconSpec::new("", "tip", Vec::new()).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            TrayIconSpec::new("bad\nid", "tip", Vec::new())
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        let long_tooltip = "t".repeat(MAX_TRAY_TOOLTIP_LEN + 1);
        assert_eq!(
            TrayIconSpec::new("id", long_tooltip, Vec::new())
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            TrayIconSpec::new("id", "bad\ntooltip", Vec::new())
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        let oversized_icon = vec![0u8; MAX_TRAY_ICON_BYTES + 1];
        assert_eq!(
            TrayIconSpec::new("id", "tip", oversized_icon)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );

        let spec = TrayIconSpec::new("trel", "Trel", vec![1, 2, 3])
            .unwrap()
            .with_menu(TrayMenu::new(vec![TrayMenuItem::separator()]).unwrap());
        assert_eq!(spec.id(), "trel");
        assert_eq!(spec.tooltip(), "Trel");
        assert_eq!(spec.icon(), &[1, 2, 3]);
        assert_eq!(spec.menu().len(), 1);
        let max_icon = vec![0u8; MAX_TRAY_ICON_BYTES];
        assert!(spec.clone().with_icon(max_icon).is_ok());
        assert!(spec.clone().with_tooltip("").is_ok());
        assert!(spec.clone().with_tooltip("bad\n").is_err());

        // No tray backend is pretended: creation reports Unsupported.
        let error = TrayIcon::new(spec).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        assert_eq!(error.operation(), "tray_icon");
        #[cfg(target_os = "linux")]
        assert!(error.message().contains("StatusNotifierItem"));

        let status = backend_status();
        assert!(!status.available);
        assert!(!status.detail.is_empty());
    }

    #[test]
    fn event_queue_is_validated_and_bounded() {
        let mut queue = TrayEventQueue::new(0);
        assert_eq!(queue.capacity(), 1);
        assert!(queue.is_empty());
        queue.push(TrayEvent::Clicked).unwrap();
        queue.push(TrayEvent::RightClicked).unwrap();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.try_pop(), Some(TrayEvent::RightClicked));
        assert_eq!(queue.try_pop(), None);

        let mut queue = TrayEventQueue::new(MAX_QUEUED_TRAY_EVENTS + 10);
        assert_eq!(queue.capacity(), MAX_QUEUED_TRAY_EVENTS);
        for index in 0..(MAX_QUEUED_TRAY_EVENTS + 3) {
            let event = TrayEvent::MenuItemSelected(format!("item-{index}"));
            queue.push(event).unwrap();
        }
        assert_eq!(queue.len(), MAX_QUEUED_TRAY_EVENTS);
        let drained = queue.drain();
        assert_eq!(drained.len(), MAX_QUEUED_TRAY_EVENTS);
        assert_eq!(
            drained.first(),
            Some(&TrayEvent::MenuItemSelected("item-3".to_string()))
        );
        assert_eq!(
            drained.last(),
            Some(&TrayEvent::MenuItemSelected(format!(
                "item-{}",
                MAX_QUEUED_TRAY_EVENTS + 2
            )))
        );
        assert!(queue.is_empty());

        for bad in ["", "   ", "bad\nid"] {
            let error = queue
                .push(TrayEvent::MenuItemSelected(bad.to_string()))
                .unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        }
        let long = "i".repeat(MAX_TRAY_ITEM_ID_LEN + 1);
        assert_eq!(
            queue
                .push(TrayEvent::MenuItemSelected(long))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert!(queue.is_empty());

        let mut default_queue = TrayEventQueue::default();
        default_queue.push(TrayEvent::DoubleClicked).unwrap();
        assert_eq!(default_queue.try_pop(), Some(TrayEvent::DoubleClicked));
    }
}
