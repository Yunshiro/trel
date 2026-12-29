//! Optional keyboard shortcut registry for host-defined commands.
//!
//! The registry is pure data (no GPUI dependency) so shortcut parsing,
//! normalization and dispatch can be unit-tested deterministically. Hosts can
//! install a registry on [`crate::TrelView`] and handle [`ShortcutEvent`]s
//! before the renderer's built-in focus/editing shortcuts.
//!
//! Matching order is deterministic: exact modifier match, first registered
//! binding wins. Shortcut events are dispatched before built-in key handling so
//! hosts can bind commands like `Ctrl+Shift+P`; avoid binding keys already used
//! by text editing (for example plain `a` or `backspace`) unless intended.

use std::collections::HashSet;
use std::rc::Rc;

/// Host callback invoked when a registered shortcut is pressed.
pub type ShortcutCallback = Rc<dyn Fn(ShortcutEvent)>;

/// Modifier flags for a shortcut chord.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ShortcutModifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
    /// macOS Command / Windows-Linux Super key (`platform` modifier in GPUI).
    pub platform: bool,
}

impl ShortcutModifiers {
    pub fn control() -> Self {
        Self {
            control: true,
            ..Default::default()
        }
    }

    pub fn shift() -> Self {
        Self {
            shift: true,
            ..Default::default()
        }
    }

    pub fn alt() -> Self {
        Self {
            alt: true,
            ..Default::default()
        }
    }

    pub fn platform() -> Self {
        Self {
            platform: true,
            ..Default::default()
        }
    }

    pub fn with_control(mut self) -> Self {
        self.control = true;
        self
    }

    pub fn with_shift(mut self) -> Self {
        self.shift = true;
        self
    }

    pub fn with_alt(mut self) -> Self {
        self.alt = true;
        self
    }

    pub fn with_platform(mut self) -> Self {
        self.platform = true;
        self
    }
}

/// A normalized key chord (lowercase key name + exact modifiers).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub key: String,
    pub modifiers: ShortcutModifiers,
}

impl Shortcut {
    /// Creates a shortcut from a key name and modifier flags.
    pub fn new(key: impl Into<String>, modifiers: ShortcutModifiers) -> Self {
        Self {
            key: normalize_key(&key.into()),
            modifiers,
        }
    }

    /// Parses strings such as `Ctrl+Shift+P`, `Cmd+K`, `F5` or `ctrl+,`.
    /// Returns `None` for empty chords or unknown modifier names.
    pub fn parse(input: &str) -> Option<Self> {
        let parts: Vec<&str> = input
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        // A trailing "+" key (for example "ctrl++") is not supported because
        // splitting loses the literal plus; document this limitation.
        let (key, modifier_parts) = parts.split_last()?;
        let mut modifiers = ShortcutModifiers::default();
        for modifier in modifier_parts {
            match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.control = true,
                "shift" => modifiers.shift = true,
                "alt" | "option" | "opt" => modifiers.alt = true,
                "cmd" | "command" | "super" | "meta" | "platform" | "win" => {
                    modifiers.platform = true
                }
                _ => return None,
            }
        }
        if key.len() > 32 {
            return None;
        }
        Some(Self::new(*key, modifiers))
    }

    /// Canonical display form like `ctrl+shift+p`.
    pub fn canonical(&self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.control {
            parts.push("ctrl");
        }
        if self.modifiers.alt {
            parts.push("alt");
        }
        if self.modifiers.shift {
            parts.push("shift");
        }
        if self.modifiers.platform {
            parts.push("platform");
        }
        parts.push(self.key.as_str());
        parts.join("+")
    }

    /// Matches a raw GPUI-style key event (key name + modifier flags).
    pub fn matches(&self, key: &str, modifiers: ShortcutModifiers) -> bool {
        self.key == normalize_key(key) && self.modifiers == modifiers
    }
}

fn normalize_key(key: &str) -> String {
    let key = key.trim().to_ascii_lowercase();
    match key.as_str() {
        "return" => "enter".to_string(),
        "esc" => "escape".to_string(),
        "del" => "delete".to_string(),
        "space" | "spacebar" => " ".to_string(),
        _ => key,
    }
}

/// One registered shortcut binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyBinding {
    pub shortcut: Shortcut,
    pub action_id: String,
}

/// Emitted when a registered shortcut is pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutEvent {
    pub action_id: String,
    pub shortcut: String,
}

/// Ordered registry of host shortcuts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutRegistry {
    bindings: Vec<KeyBinding>,
}

impl ShortcutRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a binding. Returns `false` when the physical chord is already
    /// bound (first registration wins) or the action id is empty.
    pub fn bind(&mut self, shortcut: Shortcut, action_id: impl Into<String>) -> bool {
        let action_id = action_id.into();
        if action_id.trim().is_empty() {
            return false;
        }
        if self
            .bindings
            .iter()
            .any(|binding| binding.shortcut == shortcut)
        {
            return false;
        }
        self.bindings.push(KeyBinding {
            shortcut,
            action_id,
        });
        true
    }

    /// Removes a binding by action id, returning how many were removed.
    pub fn unbind_action(&mut self, action_id: &str) -> usize {
        let before = self.bindings.len();
        self.bindings
            .retain(|binding| binding.action_id != action_id);
        before - self.bindings.len()
    }

    pub fn bindings(&self) -> &[KeyBinding] {
        &self.bindings
    }

    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    pub fn contains_action(&self, action_id: &str) -> bool {
        self.bindings
            .iter()
            .any(|binding| binding.action_id == action_id)
    }

    /// Looks up the action bound to a key + modifier combination.
    pub fn lookup(&self, key: &str, modifiers: ShortcutModifiers) -> Option<&KeyBinding> {
        self.bindings
            .iter()
            .find(|binding| binding.shortcut.matches(key, modifiers))
    }

    /// Dispatches a key press into a [`ShortcutEvent`] if bound.
    pub fn dispatch(&self, key: &str, modifiers: ShortcutModifiers) -> Option<ShortcutEvent> {
        let binding = self.lookup(key, modifiers)?;
        Some(ShortcutEvent {
            action_id: binding.action_id.clone(),
            shortcut: binding.shortcut.canonical(),
        })
    }

    /// Returns action ids whose shortcuts would collide with `shortcut`.
    pub fn conflicts(&self, shortcut: &Shortcut, ignoring_action: Option<&str>) -> Vec<String> {
        self.bindings
            .iter()
            .filter(|binding| {
                binding.shortcut == *shortcut
                    && ignoring_action
                        .map(|action| binding.action_id != action)
                        .unwrap_or(true)
            })
            .map(|binding| binding.action_id.clone())
            .collect()
    }

    /// Validates a list of bindings and returns duplicate chords.
    pub fn duplicate_shortcuts(bindings: &[KeyBinding]) -> HashSet<String> {
        let mut seen = HashSet::new();
        let mut duplicates = HashSet::new();
        for binding in bindings {
            let chord = binding.shortcut.canonical();
            if !seen.insert(chord.clone()) {
                duplicates.insert(chord);
            }
        }
        duplicates
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_canonicalizes_and_matches_shortcuts() {
        let shortcut = Shortcut::parse("Ctrl+Shift+P").expect("valid");
        assert_eq!(shortcut.key, "p");
        assert!(shortcut.modifiers.control && shortcut.modifiers.shift);
        assert_eq!(shortcut.canonical(), "ctrl+shift+p");
        assert!(shortcut.matches("P", ShortcutModifiers::control().with_shift()));
        assert!(!shortcut.matches("p", ShortcutModifiers::control()));
        assert_eq!(Shortcut::parse("cmd+return").unwrap().key, "enter");
        assert_eq!(Shortcut::parse("esc").unwrap().key, "escape");
        assert!(Shortcut::parse("ctrl+wat+p").is_none());
        assert!(Shortcut::parse("").is_none());
    }

    #[test]
    fn registry_binds_first_wins_and_dispatches() {
        let mut registry = ShortcutRegistry::new();
        let chord = Shortcut::parse("ctrl+k").unwrap();
        assert!(registry.bind(chord.clone(), "palette.open"));
        assert!(!registry.bind(chord.clone(), "duplicate"));
        assert!(!registry.bind(Shortcut::parse("F5").unwrap(), ""));
        assert_eq!(registry.len(), 1);
        let event = registry
            .dispatch("k", ShortcutModifiers::control())
            .expect("dispatch");
        assert_eq!(event.action_id, "palette.open");
        assert_eq!(event.shortcut, "ctrl+k");
        assert_eq!(registry.conflicts(&chord, None), vec!["palette.open"]);
        assert!(registry.conflicts(&chord, Some("palette.open")).is_empty());
        assert!(registry.contains_action("palette.open"));
        assert_eq!(registry.unbind_action("palette.open"), 1);
        assert!(registry.is_empty());
        assert!(registry
            .dispatch("k", ShortcutModifiers::control())
            .is_none());
    }

    #[test]
    fn duplicate_binding_detection() {
        let a = KeyBinding {
            shortcut: Shortcut::parse("ctrl+s").unwrap(),
            action_id: "a".into(),
        };
        let b = KeyBinding {
            shortcut: Shortcut::parse("control+s").unwrap(),
            action_id: "b".into(),
        };
        assert_eq!(ShortcutRegistry::duplicate_shortcuts(&[a, b]).len(), 1);
    }
}
