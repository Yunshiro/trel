//! Windows UI Automation wiring on top of AccessKit.
//!
//! [`crate::map_semantic_tree`] converts a Trel semantic tree into an
//! [`AccessibilityTree`]. On Windows [`UiaBridge`] wraps
//! `accesskit_windows::Adapter` so the host window can forward
//! `WM_GETOBJECT` and publish tree updates to UI Automation. Other targets
//! compile a stub whose constructor returns [`crate::ErrorKind::Unsupported`].

use crate::accessibility::AccessibilityTree;
use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};
use trel_core::Action as TrelAction;

/// An action requested by a UI Automation client for a semantic node.
#[derive(Clone, Debug, PartialEq)]
pub struct UiaActionRequest {
    /// The semantic `Node.id` targeted by the assistive technology.
    pub node_id: String,
    /// The raw AccessKit action.
    pub action: accesskit::Action,
    /// Optional action payload (for example replacement text or a numeric
    /// value for `SetValue`).
    pub data: Option<accesskit::ActionData>,
}

impl UiaActionRequest {
    /// Maps the AccessKit action to the closest [`trel_core::Action`].
    ///
    /// Actions that need a payload still expose the payload in [`Self::data`];
    /// actions without a Trel equivalent return `None`.
    pub fn trel_action(&self) -> Option<TrelAction> {
        match self.action {
            accesskit::Action::Click => Some(TrelAction::Click),
            accesskit::Action::Focus => Some(TrelAction::Focus),
            accesskit::Action::ScrollIntoView => Some(TrelAction::ScrollIntoView),
            accesskit::Action::SetValue | accesskit::Action::ReplaceSelectedText => {
                Some(TrelAction::SetValue)
            }
            _ => None,
        }
    }
}

/// Host-side bridge between a Trel semantic tree and Windows UI Automation.
#[derive(Debug)]
pub struct UiaBridge {
    #[cfg(windows)]
    adapter: accesskit_windows::Adapter,
    #[cfg(windows)]
    pending: Option<accesskit::TreeUpdate>,
    #[cfg(windows)]
    active: bool,
    #[cfg(windows)]
    id_map: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<u64, String>>>,
    #[cfg(not(windows))]
    _private: (),
}

impl UiaBridge {
    /// Creates a UIA adapter for `window`.
    ///
    /// Must be called before the window handles `WM_GETOBJECT` (for example
    /// right after window creation). `handler` receives assistive-technology
    /// actions on any thread that invokes them; dispatch UI work back to the
    /// UI thread from the callback.
    pub fn new<F>(
        window: WindowHandle,
        focused: bool,
        tree: AccessibilityTree,
        handler: F,
    ) -> Result<Self, PlatformError>
    where
        F: FnMut(UiaActionRequest) + Send + 'static,
    {
        validate_window("uia_bridge", window)?;
        #[cfg(windows)]
        {
            use accesskit::{ActionHandler, ActionRequest};
            use std::collections::HashMap;
            use std::sync::{Arc, Mutex};

            struct BridgeActionHandler {
                id_map: Arc<Mutex<HashMap<u64, String>>>,
                callback: Box<dyn FnMut(UiaActionRequest) + Send>,
            }

            impl ActionHandler for BridgeActionHandler {
                fn do_action(&mut self, request: ActionRequest) {
                    let ActionRequest {
                        action,
                        target_node,
                        data,
                        ..
                    } = request;
                    let node_id = self
                        .id_map
                        .lock()
                        .ok()
                        .and_then(|map| map.get(&target_node.0).cloned());
                    if let Some(node_id) = node_id {
                        (self.callback)(UiaActionRequest {
                            node_id,
                            action,
                            data,
                        });
                    }
                }
            }

            let AccessibilityTree {
                update, id_to_node, ..
            } = tree;
            let id_map = Arc::new(Mutex::new(id_to_node));
            let adapter = accesskit_windows::Adapter::new(
                crate::win::win_hwnd(window),
                focused,
                BridgeActionHandler {
                    id_map: Arc::clone(&id_map),
                    callback: Box::new(handler),
                },
            );
            Ok(Self {
                adapter,
                pending: Some(update),
                active: false,
                id_map,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (focused, tree, handler);
            Err(PlatformError::unsupported("uia_bridge"))
        }
    }

    /// Publishes a new mapped tree. Returns `true` when UIA is already active
    /// and the update was delivered; returns `false` when the update is merely
    /// stored for the initial `WM_GETOBJECT` activation.
    pub fn update(&mut self, tree: AccessibilityTree) -> bool {
        #[cfg(windows)]
        {
            let AccessibilityTree {
                update, id_to_node, ..
            } = tree;
            if let Ok(mut map) = self.id_map.lock() {
                *map = id_to_node;
            }
            if self.active {
                if let Some(events) = self.adapter.update_if_active(|| update) {
                    events.raise();
                }
                true
            } else {
                self.pending = Some(update);
                false
            }
        }
        #[cfg(not(windows))]
        {
            let _ = tree;
            false
        }
    }

    /// Updates the host window focus state known to UIA.
    pub fn update_focus(&mut self, focused: bool) {
        #[cfg(windows)]
        {
            if let Some(events) = self.adapter.update_window_focus_state(focused) {
                events.raise();
            }
        }
        #[cfg(not(windows))]
        {
            let _ = focused;
        }
    }

    /// Handles `WM_GETOBJECT`; returns `None` when the default window procedure
    /// should handle the message, or the `LRESULT` to return.
    pub fn handle_wm_getobject(&mut self, wparam: usize, lparam: isize) -> Option<isize> {
        #[cfg(windows)]
        {
            use accesskit::{ActivationHandler, TreeUpdate};
            use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};

            struct BridgeActivation<'a> {
                pending: &'a mut Option<TreeUpdate>,
                active: &'a mut bool,
            }

            impl ActivationHandler for BridgeActivation<'_> {
                fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
                    let update = self.pending.take();
                    if update.is_some() {
                        *self.active = true;
                    }
                    update
                }
            }

            let Self {
                adapter,
                pending,
                active,
                ..
            } = self;
            let mut activation = BridgeActivation { pending, active };
            let result =
                adapter.handle_wm_getobject(WPARAM(wparam), LPARAM(lparam), &mut activation);
            result.map(|value| {
                let result: LRESULT = value.into();
                result.0
            })
        }
        #[cfg(not(windows))]
        {
            let _ = (wparam, lparam);
            None
        }
    }

    /// Returns `true` after UIA has requested the initial tree.
    pub fn is_active(&self) -> bool {
        #[cfg(windows)]
        {
            self.active
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::map_semantic_tree;
    use crate::error::ErrorKind;
    use trel_core::{Node, Role, SemanticTree};

    fn simple_tree() -> AccessibilityTree {
        map_semantic_tree(&SemanticTree::new(
            Node::new("root", Role::Window, "Demo")
                .child(Node::new("ok", Role::Button, "OK").action(trel_core::Action::Click)),
        ))
    }

    #[test]
    fn maps_uia_actions_back_to_trel_actions() {
        let click = UiaActionRequest {
            node_id: "ok".into(),
            action: accesskit::Action::Click,
            data: None,
        };
        assert_eq!(click.trel_action(), Some(TrelAction::Click));
        assert_eq!(
            UiaActionRequest {
                node_id: "ok".into(),
                action: accesskit::Action::Focus,
                data: None,
            }
            .trel_action(),
            Some(TrelAction::Focus)
        );
        assert_eq!(
            UiaActionRequest {
                node_id: "input".into(),
                action: accesskit::Action::SetValue,
                data: Some(accesskit::ActionData::Value("hi".into())),
            }
            .trel_action(),
            Some(TrelAction::SetValue)
        );
        assert_eq!(
            UiaActionRequest {
                node_id: "ok".into(),
                action: accesskit::Action::ShowContextMenu,
                data: None,
            }
            .trel_action(),
            None
        );
    }

    #[test]
    fn rejects_null_window() {
        let error =
            UiaBridge::new(WindowHandle::from_raw(0), false, simple_tree(), |_| {}).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        let error =
            UiaBridge::new(WindowHandle::from_raw(1), false, simple_tree(), |_| {}).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[cfg(windows)]
    #[test]
    fn uia_bridge_smoke() {
        let window = crate::win::HiddenTestWindow::new().expect("hidden test window");
        let mut bridge =
            UiaBridge::new(window.handle(), false, simple_tree(), |_| {}).expect("UIA adapter");
        assert!(!bridge.is_active());
        let updated = bridge.update(simple_tree());
        assert!(!updated);
        assert!(bridge.handle_wm_getobject(0, 0).is_some());
        assert!(bridge.is_active());
        assert!(bridge.update(simple_tree()));
        bridge.update_focus(false);
        assert!(bridge.handle_wm_getobject(0, -1).is_none());
    }
}
