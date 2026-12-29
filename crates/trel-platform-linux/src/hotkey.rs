//! Global hotkeys: portable specification parsing plus Linux manager boundary.
//!
//! [`Hotkey::parse`] accepts human-readable specifications such as
//! `Ctrl+Shift+Space` or `Super+Alt+F12`. Modifier aliases match the macOS
//! crate: `Ctrl`/`Control`, `Alt`/`Option`/`Opt`, `Shift`, and
//! `Cmd`/`Command`/`Platform`/`Super`/`Meta`/`Win`/`Windows` (all mapped to
//! [`Modifiers::PLATFORM`] and rendered as `Cmd` for cross-platform spec
//! parity; on Linux this is the Super/Meta modifier). Key names include
//! letters, digits, `F1`–`F24`, `Numpad0`–`Numpad9` and common
//! navigation/editing/punctuation keys (`Space`, `Enter`/`Return`,
//! `Esc`/`Escape`, `Tab`, arrows, `PageUp`/`PageDown`, `Home`/`End`, `Delete`,
//! `Backspace`, punctuation). Parsing allows modifier-less keys (for example
//! `F11` or `Return`) exactly like the macOS parser; validation rejects empty
//! specs, unknown tokens, duplicate modifiers, multiple keys and empty `+`
//! tokens.
//!
//! Keys are identified by X11 keysyms (for example `Space` is `0x20`, `A` is
//! `0x61`, `F1` is `0xFFBE`, `Return` is `0xFF0D`) on every target so parsed
//! values round-trip identically. [`Hotkey::virtual_key`] / [`Hotkey::key_code`]
//! return that keysym.
//!
//! ## Linux manager boundary
//!
//! This crate does **not** implement a Linux global hotkey backend. There is
//! no portable Wayland global-shortcut API, and a correct X11 implementation
//! needs `XGrabKey`/`XSelectInput` against the root window plus an event loop
//! (a native `libX11` dependency or `dlopen` shim), which would either add a
//! link dependency or risk an untested unsafe backend. Rather than pretend to
//! register hotkeys, [`HotkeyManager::new`] validates the owner handle and
//! returns [`crate::ErrorKind::Unsupported`] with a boundary explanation, and
//! [`backend_status`] reports `available: false`. Hosts should register
//! shortcuts through the desktop environment (for example GNOME/KDE custom
//! shortcuts or the XDG desktop portal `GlobalShortcuts` interface) or wire
//! their own X11/Wayland integration. On non-Linux targets parsing works the
//! same way and manager operations return [`crate::ErrorKind::Unsupported`].

use crate::command::BackendStatus;
use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};
use std::fmt;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const LINUX_HOTKEY_BOUNDARY: &str = "Linux global hotkeys are not implemented in this crate (no X11 XGrabKey or Wayland portal backend); register shortcuts through the desktop environment or a host backend";

/// Keyboard modifier flags for a global hotkey.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    /// No modifiers.
    pub const NONE: Self = Self(0);
    /// Ctrl / Control.
    pub const CONTROL: Self = Self(0b0001);
    /// Alt / Option.
    pub const ALT: Self = Self(0b0010);
    /// Shift.
    pub const SHIFT: Self = Self(0b0100);
    /// Platform modifier (Super/Meta on Linux; rendered as `Cmd` for
    /// cross-platform spec parity).
    pub const PLATFORM: Self = Self(0b1000);
    /// Alias for [`Modifiers::PLATFORM`].
    pub const COMMAND: Self = Self::PLATFORM;
    /// Alias for [`Modifiers::PLATFORM`] (Windows naming compatibility).
    pub const WINDOWS: Self = Self::PLATFORM;

    /// Returns the raw bit mask.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Builds modifiers from a bit mask, dropping unknown bits.
    pub const fn from_bits_truncate(bits: u8) -> Self {
        Self(bits & 0b1111)
    }

    /// Returns `true` when all bits in `other` are present.
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns `true` when no modifier is set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns the union of two modifier sets.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

struct NamedKey {
    key_code: u32,
    name: &'static str,
    aliases: &'static [&'static str],
}

const XK_ROMAN_A: u32 = 0x61;
const XK_SPACE: u32 = 0x20;
const XK_0: u32 = 0x30;
const XK_KP_0: u32 = 0xFFB0;
const XK_F1: u32 = 0xFFBE;
const XK_F24: u32 = 0xFFD5;

const NAMED_KEYS: &[NamedKey] = &[
    NamedKey {
        key_code: XK_SPACE,
        name: "Space",
        aliases: &["SPACEBAR"],
    },
    NamedKey {
        key_code: 0xFF0D,
        name: "Enter",
        aliases: &["RETURN"],
    },
    NamedKey {
        key_code: 0xFF09,
        name: "Tab",
        aliases: &[],
    },
    NamedKey {
        key_code: 0xFF1B,
        name: "Escape",
        aliases: &["ESC"],
    },
    NamedKey {
        key_code: 0xFF08,
        name: "Backspace",
        aliases: &["BACK"],
    },
    NamedKey {
        key_code: 0xFFFF,
        name: "Delete",
        aliases: &["DEL", "FORWARDDELETE"],
    },
    NamedKey {
        key_code: 0xFF50,
        name: "Home",
        aliases: &[],
    },
    NamedKey {
        key_code: 0xFF57,
        name: "End",
        aliases: &[],
    },
    NamedKey {
        key_code: 0xFF55,
        name: "PageUp",
        aliases: &["PGUP", "PRIOR"],
    },
    NamedKey {
        key_code: 0xFF56,
        name: "PageDown",
        aliases: &["PGDN", "PGDOWN", "NEXT"],
    },
    NamedKey {
        key_code: 0xFF52,
        name: "Up",
        aliases: &["ARROWUP"],
    },
    NamedKey {
        key_code: 0xFF54,
        name: "Down",
        aliases: &["ARROWDOWN"],
    },
    NamedKey {
        key_code: 0xFF51,
        name: "Left",
        aliases: &["ARROWLEFT"],
    },
    NamedKey {
        key_code: 0xFF53,
        name: "Right",
        aliases: &["ARROWRIGHT"],
    },
    NamedKey {
        key_code: 0xFFE5,
        name: "CapsLock",
        aliases: &["CAPITAL"],
    },
    NamedKey {
        key_code: 0xFF6A,
        name: "Help",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x2B,
        name: "Plus",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x2D,
        name: "Minus",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x3D,
        name: "Equal",
        aliases: &["EQUALS"],
    },
    NamedKey {
        key_code: 0x2C,
        name: "Comma",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x2E,
        name: "Period",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x2F,
        name: "Slash",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x5C,
        name: "Backslash",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x3B,
        name: "Semicolon",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x27,
        name: "Quote",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x60,
        name: "Backtick",
        aliases: &["GRAVE"],
    },
    NamedKey {
        key_code: 0x5B,
        name: "BracketLeft",
        aliases: &["LBRACKET"],
    },
    NamedKey {
        key_code: 0x5D,
        name: "BracketRight",
        aliases: &["RBRACKET"],
    },
];

fn modifier_from_token(token: &str) -> Option<Modifiers> {
    match token {
        "CTRL" | "CONTROL" => Some(Modifiers::CONTROL),
        "ALT" | "OPTION" | "OPT" => Some(Modifiers::ALT),
        "SHIFT" => Some(Modifiers::SHIFT),
        "CMD" | "COMMAND" | "PLATFORM" | "SUPER" | "META" | "WIN" | "WINDOWS" => {
            Some(Modifiers::PLATFORM)
        }
        _ => None,
    }
}

fn key_from_token(token: &str) -> Option<u32> {
    let bytes = token.as_bytes();
    if bytes.len() == 1 {
        let byte = bytes[0];
        if byte.is_ascii_uppercase() {
            return Some(XK_ROMAN_A + u32::from(byte - b'A'));
        }
        if byte.is_ascii_digit() {
            return Some(XK_0 + u32::from(byte - b'0'));
        }
    }
    if let Some(rest) = token.strip_prefix('F') {
        if let Ok(number) = rest.parse::<u8>() {
            if (1..=24).contains(&number) {
                return Some(XK_F1 + u32::from(number - 1));
            }
        }
    }
    if let Some(rest) = token.strip_prefix("NUMPAD") {
        if rest.len() == 1 {
            if let Some(digit) = rest.as_bytes().first().filter(|b| b.is_ascii_digit()) {
                return Some(XK_KP_0 + u32::from(*digit - b'0'));
            }
        }
    }
    NAMED_KEYS
        .iter()
        .find(|def| def.name.eq_ignore_ascii_case(token) || def.aliases.contains(&token))
        .map(|def| def.key_code)
}

fn key_name(key_code: u32) -> String {
    if (XK_ROMAN_A..=XK_ROMAN_A + 25).contains(&key_code) {
        return char::from(b'A' + (key_code - XK_ROMAN_A) as u8).to_string();
    }
    if (u32::from(b'A')..=u32::from(b'Z')).contains(&key_code) {
        return char::from(key_code as u8).to_string();
    }
    if (XK_0..=XK_0 + 9).contains(&key_code) {
        return char::from(b'0' + (key_code - XK_0) as u8).to_string();
    }
    if (XK_KP_0..=XK_KP_0 + 9).contains(&key_code) {
        return format!("Numpad{}", key_code - XK_KP_0);
    }
    if (XK_F1..=XK_F24).contains(&key_code) {
        return format!("F{}", 1 + (key_code - XK_F1));
    }
    NAMED_KEYS
        .iter()
        .find(|def| def.key_code == key_code)
        .map(|def| def.name.to_string())
        .unwrap_or_else(|| {
            if key_code > 0xFFFF {
                format!("Key_{key_code:08X}")
            } else {
                format!("Key_{key_code:04X}")
            }
        })
}

/// A parsed global hotkey: a modifier set plus an X11 keysym key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hotkey {
    modifiers: Modifiers,
    key_code: u32,
}

impl Hotkey {
    /// Parses a hotkey specification such as `Ctrl+Shift+Space` or
    /// `Super+Alt+K`.
    ///
    /// Tokens are separated by `+`, surrounding whitespace is ignored, and
    /// token matching is ASCII case-insensitive. Use `Plus` for the `+` key
    /// itself (for example `Ctrl+Shift+Plus`).
    pub fn parse(spec: &str) -> Result<Self, PlatformError> {
        let spec = spec.trim();
        if spec.is_empty() {
            return Err(PlatformError::invalid_input(
                "hotkey",
                "hotkey specification must not be empty",
            ));
        }
        let mut modifiers = Modifiers::NONE;
        let mut key = None;
        for raw in spec.split('+') {
            let token = raw.trim();
            if token.is_empty() {
                return Err(PlatformError::invalid_input(
                    "hotkey",
                    format!(
                        "empty token in hotkey specification `{spec}` (use `Plus` for the + key)"
                    ),
                ));
            }
            let upper = token.to_ascii_uppercase();
            if let Some(modifier) = modifier_from_token(&upper) {
                if modifiers.contains(modifier) {
                    return Err(PlatformError::invalid_input(
                        "hotkey",
                        format!("duplicate modifier `{token}` in hotkey specification `{spec}`"),
                    ));
                }
                modifiers = modifiers.union(modifier);
            } else if let Some(key_code) = key_from_token(&upper) {
                if key.is_some() {
                    return Err(PlatformError::invalid_input(
                        "hotkey",
                        format!("hotkey specification `{spec}` contains more than one key"),
                    ));
                }
                key = Some(key_code);
            } else {
                return Err(PlatformError::invalid_input(
                    "hotkey",
                    format!("unknown hotkey token `{token}` in `{spec}`"),
                ));
            }
        }
        let key_code = key.ok_or_else(|| {
            PlatformError::invalid_input(
                "hotkey",
                format!("hotkey specification `{spec}` is missing a non-modifier key"),
            )
        })?;
        Ok(Self {
            modifiers,
            key_code,
        })
    }

    /// Creates a hotkey from modifiers and an X11 keysym key code.
    ///
    /// Accepted values are standard keysyms (`0x0001..=0xFFFF`) and X11
    /// Unicode keysyms (`0x0100_0000..=0x0110_FFFF`).
    pub fn from_parts(modifiers: Modifiers, key_code: u32) -> Result<Self, PlatformError> {
        let valid = (0x0001..=0xFFFF).contains(&key_code)
            || (0x0100_0000..=0x0110_FFFF).contains(&key_code);
        if !valid {
            return Err(PlatformError::invalid_input(
                "hotkey",
                format!(
                    "key code {key_code} is not an X11 keysym (expected 0x0001..=0xFFFF or 0x01000000..=0x0110FFFF)"
                ),
            ));
        }
        Ok(Self {
            modifiers,
            key_code,
        })
    }

    /// Returns the modifier set.
    pub const fn modifiers(self) -> Modifiers {
        self.modifiers
    }

    /// Returns the X11 keysym key code.
    pub const fn virtual_key(self) -> u32 {
        self.key_code
    }

    /// Returns the X11 keysym key code.
    pub const fn key_code(self) -> u32 {
        self.key_code
    }

    /// Renders a canonical specification such as `Ctrl+Shift+Space`.
    pub fn to_spec(self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.contains(Modifiers::CONTROL) {
            parts.push("Ctrl".to_string());
        }
        if self.modifiers.contains(Modifiers::ALT) {
            parts.push("Alt".to_string());
        }
        if self.modifiers.contains(Modifiers::SHIFT) {
            parts.push("Shift".to_string());
        }
        if self.modifiers.contains(Modifiers::PLATFORM) {
            parts.push("Cmd".to_string());
        }
        parts.push(key_name(self.key_code));
        parts.join("+")
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_spec())
    }
}

/// A registered hotkey and its manager-assigned id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeyEvent {
    /// Manager-assigned id (structurally present for host API parity; the
    /// Linux manager is not implemented and never yields events).
    pub id: u32,
    /// The hotkey that was pressed.
    pub hotkey: Hotkey,
}

/// Lowest application-assigned hotkey id (API parity with macOS/Windows).
pub const HOTKEY_ID_MIN: u32 = 1;
/// Highest application-assigned hotkey id (inclusive, API parity).
pub const HOTKEY_ID_MAX: u32 = 0xBFFF;

/// Manages global hotkey registrations.
///
/// The Linux backend is deliberately deferred; [`HotkeyManager::new`] always
/// returns [`crate::ErrorKind::Unsupported`] with a boundary message after
/// validating the owner window handle. See the module docs.
#[derive(Debug)]
pub struct HotkeyManager {
    _private: (),
}

/// Returns a static snapshot of the hotkey backend.
///
/// Always `available: false` in this crate: no X11 `XGrabKey` or Wayland
/// portal backend is implemented. See [`HotkeyManager`].
pub fn backend_status() -> BackendStatus {
    #[cfg(target_os = "linux")]
    {
        BackendStatus {
            available: false,
            backend: "none",
            detail: LINUX_HOTKEY_BOUNDARY,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        BackendStatus {
            available: false,
            backend: "none",
            detail:
                "global hotkey manager is only implemented on Linux and is deferred in this crate",
        }
    }
}

fn manager_unsupported(operation: &'static str) -> PlatformError {
    #[cfg(target_os = "linux")]
    {
        PlatformError::new(
            crate::error::ErrorKind::Unsupported,
            operation,
            LINUX_HOTKEY_BOUNDARY,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        PlatformError::unsupported(operation)
    }
}

impl HotkeyManager {
    /// Validates `owner` and reports that the Linux global hotkey backend is
    /// not implemented.
    ///
    /// The return type mirrors the macOS/Windows manager so hosts can switch
    /// platforms without changing call sites. A null owner is
    /// [`crate::ErrorKind::InvalidInput`]; any non-null owner returns
    /// [`crate::ErrorKind::Unsupported`] with a boundary explanation.
    pub fn new(owner: WindowHandle) -> Result<Self, PlatformError> {
        validate_window("hotkey_manager", owner)?;
        Err(manager_unsupported("hotkey_manager"))
    }

    /// Parses `spec` and registers it, returning the assigned id.
    ///
    /// The Linux backend is not implemented; a [`HotkeyManager`] cannot be
    /// constructed, and this method returns `Unsupported`.
    pub fn register(&mut self, spec: &str) -> Result<u32, PlatformError> {
        let hotkey = Hotkey::parse(spec)?;
        self.register_hotkey(hotkey)
    }

    /// Registers a parsed [`Hotkey`], returning the assigned id.
    ///
    /// The Linux backend is not implemented and returns `Unsupported`.
    pub fn register_hotkey(&mut self, hotkey: Hotkey) -> Result<u32, PlatformError> {
        let _ = hotkey;
        Err(manager_unsupported("register_hotkey"))
    }

    /// Unregisters a previously registered id.
    ///
    /// The Linux backend is not implemented and returns `Unsupported`.
    pub fn unregister(&mut self, id: u32) -> Result<(), PlatformError> {
        let _ = id;
        Err(manager_unsupported("unregister_hotkey"))
    }

    /// Polls pending hotkey events (no-op: the Linux backend is not
    /// implemented and never queues events).
    pub fn poll_events(&mut self) {}

    /// Drains queued hotkey events (always empty: no Linux backend).
    pub fn drain_events(&mut self) -> Vec<HotkeyEvent> {
        Vec::new()
    }

    /// Returns the oldest queued event, if any (always `None`).
    pub fn poll_event(&mut self) -> Option<HotkeyEvent> {
        None
    }

    /// Returns the number of active registrations (always 0).
    pub fn len(&self) -> usize {
        0
    }

    /// Returns `true` when no hotkeys are registered (always true).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn parses_common_specifications() {
        let hotkey = Hotkey::parse("Ctrl+Shift+Space").unwrap();
        assert!(hotkey.modifiers().contains(Modifiers::CONTROL));
        assert!(hotkey.modifiers().contains(Modifiers::SHIFT));
        assert_eq!(hotkey.virtual_key(), 0x20);
        assert_eq!(hotkey.key_code(), 0x20);
        assert_eq!(hotkey.to_spec(), "Ctrl+Shift+Space");
        assert_eq!(hotkey.to_string(), "Ctrl+Shift+Space");

        let hotkey = Hotkey::parse(" alt + f4 ").unwrap();
        assert_eq!(hotkey.modifiers(), Modifiers::ALT);
        assert_eq!(hotkey.virtual_key(), 0xFFC1);
        assert_eq!(hotkey.to_spec(), "Alt+F4");

        let hotkey = Hotkey::parse("Cmd+Shift+Plus").unwrap();
        assert_eq!(hotkey.modifiers(), Modifiers::PLATFORM | Modifiers::SHIFT);
        assert_eq!(hotkey.virtual_key(), 0x2B);
        assert_eq!(hotkey.to_spec(), "Shift+Cmd+Plus");

        assert_eq!(Hotkey::parse("Platform+A").unwrap().to_spec(), "Cmd+A");
        assert_eq!(Hotkey::parse("Command+A").unwrap().virtual_key(), 0x61);
        assert_eq!(Hotkey::parse("Meta+A").unwrap().virtual_key(), 0x61);
        assert_eq!(
            Hotkey::parse("Super+Numpad5").unwrap().to_spec(),
            "Cmd+Numpad5"
        );
        assert_eq!(
            Hotkey::parse("control+prior").unwrap().to_spec(),
            "Ctrl+PageUp"
        );
        assert_eq!(
            Hotkey::parse("Option+Escape").unwrap().to_spec(),
            "Alt+Escape"
        );
        assert_eq!(Hotkey::parse("Return").unwrap().to_spec(), "Enter");
        assert_eq!(Hotkey::parse("Esc").unwrap().to_spec(), "Escape");
        assert_eq!(Hotkey::parse("F24").unwrap().to_spec(), "F24");
        assert_eq!(Hotkey::parse("F1").unwrap().virtual_key(), 0xFFBE);
        assert_eq!(Hotkey::parse("F20").unwrap().virtual_key(), 0xFFD1);
        assert_eq!(Hotkey::parse("F24").unwrap().virtual_key(), 0xFFD5);
        assert_eq!(Hotkey::parse("6").unwrap().virtual_key(), 0x36);
        assert_eq!(Hotkey::parse("A").unwrap().virtual_key(), 0x61);
        assert_eq!(Hotkey::parse("Ctrl+Equal").unwrap().to_spec(), "Ctrl+Equal");
        assert_eq!(
            Hotkey::parse("Ctrl+Equals").unwrap().to_spec(),
            "Ctrl+Equal"
        );
        assert_eq!(
            Hotkey::parse("Ctrl+BracketLeft").unwrap().to_spec(),
            "Ctrl+BracketLeft"
        );
        assert_eq!(
            Hotkey::parse("Ctrl+LBRACKET").unwrap().to_spec(),
            "Ctrl+BracketLeft"
        );
    }

    #[test]
    fn rejects_malformed_specifications() {
        for spec in [
            "",
            "   ",
            "Ctrl+Shift",
            "Ctrl+Shift+Ctrl+A",
            "Ctrl+A+B",
            "Ctrl+DefinitelyNotAKey",
            "Ctrl++",
            "Ctrl+Shift+",
            "+A",
            "F25",
            "Numpad10",
        ] {
            let error = Hotkey::parse(spec).unwrap_err();
            assert_eq!(
                error.kind(),
                &ErrorKind::InvalidInput,
                "expected invalid input for `{spec}`"
            );
        }
    }

    #[test]
    fn modifiers_union_and_bits() {
        let combined = Modifiers::CONTROL | Modifiers::ALT;
        assert!(combined.contains(Modifiers::CONTROL));
        assert!(combined.contains(Modifiers::ALT));
        assert!(!combined.contains(Modifiers::SHIFT));
        assert_eq!(combined.bits(), 0b0011);
        assert_eq!(Modifiers::from_bits_truncate(0xFF).bits(), 0b1111);
        assert_eq!(Modifiers::COMMAND, Modifiers::PLATFORM);
        assert_eq!(Modifiers::WINDOWS, Modifiers::PLATFORM);
        assert!(Modifiers::NONE.is_empty());
    }

    #[test]
    fn from_parts_validates_keysym_range() {
        for invalid in [0, 0xFFFF_0000, 0x0111_0000, 0x0020_0000] {
            assert_eq!(
                Hotkey::from_parts(Modifiers::CONTROL, invalid)
                    .unwrap_err()
                    .kind(),
                &ErrorKind::InvalidInput
            );
        }
        assert_eq!(
            Hotkey::from_parts(Modifiers::ALT, 0x20).unwrap().to_spec(),
            "Alt+Space"
        );
        assert_eq!(
            Hotkey::from_parts(Modifiers::PLATFORM, 0x61)
                .unwrap()
                .to_spec(),
            "Cmd+A"
        );
        assert_eq!(
            Hotkey::from_parts(Modifiers::NONE, 0xFF0D)
                .unwrap()
                .to_spec(),
            "Enter"
        );
        // Unicode keysyms are accepted and render as an opaque code.
        assert_eq!(
            Hotkey::from_parts(Modifiers::NONE, 0x0100_0041)
                .unwrap()
                .to_spec(),
            "Key_01000041"
        );
    }

    #[test]
    fn manager_reports_unsupported_without_pretending() {
        let error = HotkeyManager::new(WindowHandle::from_raw(0)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);

        let error = HotkeyManager::new(WindowHandle::from_raw(1)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        assert!(error.to_string().contains("hotkey_manager"));
        #[cfg(target_os = "linux")]
        assert!(error.message().contains("not implemented"));

        let status = backend_status();
        assert!(!status.available);
        assert!(!status.detail.is_empty());
    }
}
