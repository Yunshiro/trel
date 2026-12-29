//! Portable tray menu model.
//!
//! The model is plain data so menus can be built and validated on every
//! platform; [`crate::tray::TrayIcon::show_menu`] turns it into a native Win32
//! popup menu on Windows.

use crate::error::PlatformError;

/// One entry in a [`TrayMenu`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    /// A horizontal separator line.
    Separator,
    /// A selectable command with a caller-defined non-zero id.
    Action {
        /// Command id reported by `show_menu` when this item is chosen.
        id: u32,
        /// Menu label. Win32 mnemonic rules apply (`&File` shows `File` with an
        /// underlined `F`; `&&` renders a literal ampersand).
        label: String,
        /// Whether the item can be selected.
        enabled: bool,
        /// Whether a check mark is displayed.
        checked: bool,
    },
}

impl MenuItem {
    /// Creates an enabled, unchecked action item.
    pub fn action(id: u32, label: impl Into<String>) -> Self {
        Self::Action {
            id,
            label: label.into(),
            enabled: true,
            checked: false,
        }
    }

    /// Creates a separator.
    pub fn separator() -> Self {
        Self::Separator
    }

    /// Marks an action item as disabled.
    pub fn disabled(mut self) -> Self {
        if let Self::Action { enabled, .. } = &mut self {
            *enabled = false;
        }
        self
    }

    /// Sets whether an action item is enabled.
    pub fn enabled(mut self, enabled: bool) -> Self {
        if let Self::Action { enabled: slot, .. } = &mut self {
            *slot = enabled;
        }
        self
    }

    /// Marks an action item as checked.
    pub fn checked(mut self) -> Self {
        if let Self::Action { checked, .. } = &mut self {
            *checked = true;
        }
        self
    }

    /// Sets whether an action item is checked.
    pub fn with_checked(mut self, checked: bool) -> Self {
        if let Self::Action { checked: slot, .. } = &mut self {
            *slot = checked;
        }
        self
    }
}

/// A tray context menu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayMenu {
    /// Menu entries in display order.
    pub items: Vec<MenuItem>,
}

impl TrayMenu {
    /// Creates an empty menu.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends an enabled, unchecked action item.
    pub fn action(mut self, id: u32, label: impl Into<String>) -> Self {
        self.items.push(MenuItem::action(id, label));
        self
    }

    /// Appends a separator.
    pub fn separator(mut self) -> Self {
        self.items.push(MenuItem::Separator);
        self
    }

    /// Appends an arbitrary [`MenuItem`].
    pub fn item(mut self, item: MenuItem) -> Self {
        self.items.push(item);
        self
    }

    /// Returns the number of entries including separators.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns `true` when the menu has no entries.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Looks up an action item by command id.
    pub fn find(&self, id: u32) -> Option<&MenuItem> {
        self.items
            .iter()
            .find(|item| matches!(item, MenuItem::Action { id: item_id, .. } if *item_id == id))
    }

    /// Validates the menu before it is handed to Win32: ids must be non-zero
    /// (zero means "cancelled" for `TrackPopupMenuEx`), fit in 16 bits
    /// (`TPM_RETURNCMD` returns a Win32 `BOOL`) and be unique among action
    /// items. Separators are always allowed.
    pub fn validate(&self) -> Result<(), PlatformError> {
        let mut seen = Vec::with_capacity(self.items.len());
        for item in &self.items {
            if let MenuItem::Action { id, .. } = item {
                if *id == 0 {
                    return Err(PlatformError::invalid_input(
                        "tray_menu",
                        "menu item ids must be non-zero (0 is reserved for cancel)",
                    ));
                }
                if *id > u32::from(u16::MAX) {
                    return Err(PlatformError::invalid_input(
                        "tray_menu",
                        "menu item ids must fit in 16 bits",
                    ));
                }
                if seen.contains(id) {
                    return Err(PlatformError::invalid_input(
                        "tray_menu",
                        format!("duplicate menu item id {id}"),
                    ));
                }
                seen.push(*id);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn builder_keeps_order_and_flags() {
        let menu = TrayMenu::new()
            .action(1, "Open")
            .item(MenuItem::action(2, "Paused").checked().disabled())
            .separator()
            .action(3, "Quit");
        assert_eq!(menu.len(), 4);
        assert!(!menu.is_empty());
        assert_eq!(
            menu.items[1],
            MenuItem::Action {
                id: 2,
                label: "Paused".into(),
                enabled: false,
                checked: true,
            }
        );
        assert!(matches!(menu.items[2], MenuItem::Separator));
        assert!(menu.find(3).is_some());
        assert!(menu.find(99).is_none());
        menu.validate().expect("valid menu");
    }

    #[test]
    fn validation_rejects_zero_and_duplicate_ids() {
        let zero = TrayMenu::new().action(0, "Bad");
        assert_eq!(
            zero.validate().unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );

        let duplicate = TrayMenu::new().action(7, "One").action(7, "Two");
        assert_eq!(
            duplicate.validate().unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );

        let too_large = TrayMenu::new().action(0x1_0000, "Huge");
        assert_eq!(
            too_large.validate().unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );

        // Separators do not participate in id validation.
        let separators = TrayMenu::new().separator().separator();
        separators.validate().expect("only separators is valid");
    }

    #[test]
    fn enabled_and_checked_setters_apply_to_actions_only() {
        let item = MenuItem::action(4, "Toggle")
            .enabled(false)
            .with_checked(true);
        assert_eq!(
            item,
            MenuItem::Action {
                id: 4,
                label: "Toggle".into(),
                enabled: false,
                checked: true,
            }
        );
        assert_eq!(MenuItem::separator().disabled(), MenuItem::Separator);
    }
}
