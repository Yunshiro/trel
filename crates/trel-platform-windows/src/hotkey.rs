//! Global hotkeys: portable specification parsing plus Win32 registration.
//!
//! [`Hotkey::parse`] accepts human-readable specifications such as
//! `Ctrl+Shift+Space` or `Win+Alt+F12`. On Windows [`HotkeyManager`] owns
//! `RegisterHotKey`/`UnregisterHotKey` registrations and decodes `WM_HOTKEY`.
//! On other targets parsing and rendering work normally while manager
//! operations return [`crate::ErrorKind::Unsupported`].

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};
#[cfg(windows)]
use std::collections::{HashMap, VecDeque};
use std::fmt;

/// Keyboard modifier flags for a global hotkey.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    /// No modifiers.
    pub const NONE: Self = Self(0);
    /// Ctrl / Control.
    pub const CONTROL: Self = Self(0b0001);
    /// Alt.
    pub const ALT: Self = Self(0b0010);
    /// Shift.
    pub const SHIFT: Self = Self(0b0100);
    /// Windows key.
    pub const WINDOWS: Self = Self(0b1000);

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
    virtual_key: u32,
    name: &'static str,
    aliases: &'static [&'static str],
}

const NAMED_KEYS: &[NamedKey] = &[
    NamedKey {
        virtual_key: 0x20,
        name: "Space",
        aliases: &["SPACEBAR"],
    },
    NamedKey {
        virtual_key: 0x0D,
        name: "Enter",
        aliases: &["RETURN"],
    },
    NamedKey {
        virtual_key: 0x09,
        name: "Tab",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x1B,
        name: "Escape",
        aliases: &["ESC"],
    },
    NamedKey {
        virtual_key: 0x08,
        name: "Backspace",
        aliases: &["BACK"],
    },
    NamedKey {
        virtual_key: 0x2E,
        name: "Delete",
        aliases: &["DEL"],
    },
    NamedKey {
        virtual_key: 0x2D,
        name: "Insert",
        aliases: &["INS"],
    },
    NamedKey {
        virtual_key: 0x24,
        name: "Home",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x23,
        name: "End",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x21,
        name: "PageUp",
        aliases: &["PGUP", "PRIOR"],
    },
    NamedKey {
        virtual_key: 0x22,
        name: "PageDown",
        aliases: &["PGDN", "PGDOWN", "NEXT"],
    },
    NamedKey {
        virtual_key: 0x26,
        name: "Up",
        aliases: &["ARROWUP"],
    },
    NamedKey {
        virtual_key: 0x28,
        name: "Down",
        aliases: &["ARROWDOWN"],
    },
    NamedKey {
        virtual_key: 0x25,
        name: "Left",
        aliases: &["ARROWLEFT"],
    },
    NamedKey {
        virtual_key: 0x27,
        name: "Right",
        aliases: &["ARROWRIGHT"],
    },
    NamedKey {
        virtual_key: 0x13,
        name: "Pause",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x2C,
        name: "PrintScreen",
        aliases: &["PRTSC", "SNAPSHOT"],
    },
    NamedKey {
        virtual_key: 0x14,
        name: "CapsLock",
        aliases: &["CAPITAL"],
    },
    NamedKey {
        virtual_key: 0x90,
        name: "NumLock",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x91,
        name: "ScrollLock",
        aliases: &["SCROLL"],
    },
    NamedKey {
        virtual_key: 0xBB,
        name: "Plus",
        aliases: &["OEM_PLUS"],
    },
    NamedKey {
        virtual_key: 0xBD,
        name: "Minus",
        aliases: &["OEM_MINUS"],
    },
    NamedKey {
        virtual_key: 0xBC,
        name: "Comma",
        aliases: &["OEM_COMMA"],
    },
    NamedKey {
        virtual_key: 0xBE,
        name: "Period",
        aliases: &["OEM_PERIOD"],
    },
    NamedKey {
        virtual_key: 0xBF,
        name: "Slash",
        aliases: &["OEM_2"],
    },
    NamedKey {
        virtual_key: 0xDC,
        name: "Backslash",
        aliases: &["OEM_5"],
    },
    NamedKey {
        virtual_key: 0xBA,
        name: "Semicolon",
        aliases: &["OEM_1"],
    },
    NamedKey {
        virtual_key: 0xDE,
        name: "Quote",
        aliases: &["OEM_7"],
    },
    NamedKey {
        virtual_key: 0xC0,
        name: "Backtick",
        aliases: &["GRAVE", "OEM_3"],
    },
    NamedKey {
        virtual_key: 0xDB,
        name: "BracketLeft",
        aliases: &["LBRACKET", "OEM_4"],
    },
    NamedKey {
        virtual_key: 0xDD,
        name: "BracketRight",
        aliases: &["RBRACKET", "OEM_6"],
    },
    NamedKey {
        virtual_key: 0x6A,
        name: "Multiply",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x6B,
        name: "Add",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x6D,
        name: "Subtract",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x6E,
        name: "Decimal",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x6F,
        name: "Divide",
        aliases: &[],
    },
    NamedKey {
        virtual_key: 0x5D,
        name: "Apps",
        aliases: &["MENU"],
    },
];

fn modifier_from_token(token: &str) -> Option<Modifiers> {
    match token {
        "CTRL" | "CONTROL" => Some(Modifiers::CONTROL),
        "ALT" => Some(Modifiers::ALT),
        "SHIFT" => Some(Modifiers::SHIFT),
        "WIN" | "WINDOWS" | "SUPER" | "META" => Some(Modifiers::WINDOWS),
        _ => None,
    }
}

fn key_from_token(token: &str) -> Option<u32> {
    if token.len() == 1 {
        let bytes = token.as_bytes();
        let byte = bytes[0];
        if byte.is_ascii_uppercase() {
            return Some(byte as u32);
        }
        if byte.is_ascii_digit() {
            return Some(byte as u32);
        }
    }
    if let Some(rest) = token.strip_prefix('F') {
        if let Ok(number) = rest.parse::<u8>() {
            if (1..=24).contains(&number) {
                return Some(0x70 + u32::from(number - 1));
            }
        }
    }
    if let Some(rest) = token.strip_prefix("NUMPAD") {
        if rest.len() == 1 {
            if let Some(digit) = rest.as_bytes().first().filter(|b| b.is_ascii_digit()) {
                return Some(0x60 + u32::from(*digit - b'0'));
            }
        }
    }
    NAMED_KEYS
        .iter()
        .find(|def| def.name.eq_ignore_ascii_case(token) || def.aliases.contains(&token))
        .map(|def| def.virtual_key)
}

fn key_name(virtual_key: u32) -> String {
    if (0x41..=0x5A).contains(&virtual_key) {
        return char::from_u32(virtual_key)
            .map(String::from)
            .unwrap_or_else(|| format!("VK_{virtual_key:02X}"));
    }
    if (0x30..=0x39).contains(&virtual_key) {
        return char::from_u32(virtual_key)
            .map(String::from)
            .unwrap_or_else(|| format!("VK_{virtual_key:02X}"));
    }
    if (0x70..=0x87).contains(&virtual_key) {
        return format!("F{}", virtual_key - 0x70 + 1);
    }
    if (0x60..=0x69).contains(&virtual_key) {
        return format!("Numpad{}", virtual_key - 0x60);
    }
    NAMED_KEYS
        .iter()
        .find(|def| def.virtual_key == virtual_key)
        .map(|def| def.name.to_string())
        .unwrap_or_else(|| format!("VK_{virtual_key:02X}"))
}

/// A parsed global hotkey: a modifier set plus a Windows virtual-key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hotkey {
    modifiers: Modifiers,
    virtual_key: u32,
}

impl Hotkey {
    /// Parses a hotkey specification such as `Ctrl+Shift+Space`.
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
            } else if let Some(vk) = key_from_token(&upper) {
                if key.is_some() {
                    return Err(PlatformError::invalid_input(
                        "hotkey",
                        format!("hotkey specification `{spec}` contains more than one key"),
                    ));
                }
                key = Some(vk);
            } else {
                return Err(PlatformError::invalid_input(
                    "hotkey",
                    format!("unknown hotkey token `{token}` in `{spec}`"),
                ));
            }
        }
        let virtual_key = key.ok_or_else(|| {
            PlatformError::invalid_input(
                "hotkey",
                format!("hotkey specification `{spec}` is missing a non-modifier key"),
            )
        })?;
        Ok(Self {
            modifiers,
            virtual_key,
        })
    }

    /// Creates a hotkey from parsed modifiers and a non-zero virtual-key code.
    pub fn from_parts(modifiers: Modifiers, virtual_key: u32) -> Result<Self, PlatformError> {
        if virtual_key == 0 || virtual_key > 0xFF {
            return Err(PlatformError::invalid_input(
                "hotkey",
                format!("virtual-key code {virtual_key} is out of range"),
            ));
        }
        Ok(Self {
            modifiers,
            virtual_key,
        })
    }

    /// Returns the modifier set.
    pub const fn modifiers(self) -> Modifiers {
        self.modifiers
    }

    /// Returns the Windows virtual-key code.
    pub const fn virtual_key(self) -> u32 {
        self.virtual_key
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
        if self.modifiers.contains(Modifiers::WINDOWS) {
            parts.push("Win".to_string());
        }
        parts.push(key_name(self.virtual_key));
        parts.join("+")
    }

    #[cfg(windows)]
    fn win_modifiers(self) -> u32 {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
        };
        let mut flags = MOD_NOREPEAT;
        if self.modifiers.contains(Modifiers::CONTROL) {
            flags |= MOD_CONTROL;
        }
        if self.modifiers.contains(Modifiers::ALT) {
            flags |= MOD_ALT;
        }
        if self.modifiers.contains(Modifiers::SHIFT) {
            flags |= MOD_SHIFT;
        }
        if self.modifiers.contains(Modifiers::WINDOWS) {
            flags |= MOD_WIN;
        }
        flags
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_spec())
    }
}

/// A successfully registered hotkey and its manager-assigned id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeyEvent {
    /// Manager-assigned id (the `wParam` of `WM_HOTKEY`).
    pub id: u32,
    /// The hotkey that was pressed.
    pub hotkey: Hotkey,
}

/// Manages global hotkey registrations on a window or thread owner.
#[derive(Debug)]
pub struct HotkeyManager {
    #[cfg(windows)]
    owner: WindowHandle,
    #[cfg(windows)]
    next_id: u32,
    #[cfg(windows)]
    registrations: HashMap<u32, Hotkey>,
    #[cfg(windows)]
    events: VecDeque<HotkeyEvent>,
    #[cfg(not(windows))]
    _private: (),
}

/// Lowest application-assigned hotkey id.
pub const HOTKEY_ID_MIN: u32 = 1;
/// Highest application-assigned hotkey id (inclusive).
pub const HOTKEY_ID_MAX: u32 = 0xBFFF;

impl HotkeyManager {
    /// Creates a manager that registers hotkeys against `owner`.
    pub fn new(owner: WindowHandle) -> Result<Self, PlatformError> {
        validate_window("hotkey_manager", owner)?;
        #[cfg(windows)]
        {
            Ok(Self {
                owner,
                next_id: HOTKEY_ID_MIN,
                registrations: HashMap::new(),
                events: VecDeque::new(),
            })
        }
        #[cfg(not(windows))]
        {
            let _ = owner;
            Err(PlatformError::unsupported("hotkey_manager"))
        }
    }

    /// Parses `spec` and registers it, returning the assigned id.
    pub fn register(&mut self, spec: &str) -> Result<u32, PlatformError> {
        let hotkey = Hotkey::parse(spec)?;
        self.register_hotkey(hotkey)
    }

    /// Registers a parsed [`Hotkey`], returning the assigned id.
    pub fn register_hotkey(&mut self, hotkey: Hotkey) -> Result<u32, PlatformError> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
            let id = self.allocate_id()?;
            crate::win::clear_last_error();
            let ok = unsafe {
                RegisterHotKey(
                    crate::win::sys_hwnd(self.owner),
                    id as i32,
                    hotkey.win_modifiers(),
                    hotkey.virtual_key,
                )
            };
            if ok == 0 {
                return Err(PlatformError::win32(
                    "register_hotkey",
                    crate::win::last_error(),
                ));
            }
            self.registrations.insert(id, hotkey);
            Ok(id)
        }
        #[cfg(not(windows))]
        {
            let _ = hotkey;
            Err(PlatformError::unsupported("register_hotkey"))
        }
    }

    #[cfg(windows)]
    fn allocate_id(&mut self) -> Result<u32, PlatformError> {
        for _ in 0..=(HOTKEY_ID_MAX - HOTKEY_ID_MIN) {
            let candidate = self.next_id;
            self.next_id = if candidate >= HOTKEY_ID_MAX {
                HOTKEY_ID_MIN
            } else {
                candidate + 1
            };
            if !self.registrations.contains_key(&candidate) {
                return Ok(candidate);
            }
        }
        Err(PlatformError::new(
            crate::error::ErrorKind::Unavailable,
            "register_hotkey",
            "no free hotkey id in the application range",
        ))
    }

    /// Unregisters a previously registered id.
    pub fn unregister(&mut self, id: u32) -> Result<(), PlatformError> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
            if !self.registrations.contains_key(&id) {
                return Err(PlatformError::new(
                    crate::error::ErrorKind::NotFound,
                    "unregister_hotkey",
                    format!("hotkey id {id} is not registered"),
                ));
            }
            crate::win::clear_last_error();
            let ok = unsafe { UnregisterHotKey(crate::win::sys_hwnd(self.owner), id as i32) };
            if ok == 0 {
                return Err(PlatformError::win32(
                    "unregister_hotkey",
                    crate::win::last_error(),
                ));
            }
            self.registrations.remove(&id);
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = id;
            Err(PlatformError::unsupported("unregister_hotkey"))
        }
    }

    /// Decodes a `WM_HOTKEY` message, enqueueing and returning the event.
    ///
    /// Call this from the owner window's window procedure when using the
    /// callback style, or use [`HotkeyManager::poll_events`] to peek the
    /// thread message queue instead.
    pub fn handle_message(&mut self, msg: u32, wparam: usize) -> Option<HotkeyEvent> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::WM_HOTKEY;
            if msg != WM_HOTKEY {
                return None;
            }
            self.decode_hotkey_wparam(wparam)
        }
        #[cfg(not(windows))]
        {
            let _ = (msg, wparam);
            None
        }
    }

    #[cfg(windows)]
    fn decode_hotkey_wparam(&mut self, wparam: usize) -> Option<HotkeyEvent> {
        let id = u32::try_from(wparam).ok()?;
        let hotkey = *self.registrations.get(&id)?;
        let event = HotkeyEvent { id, hotkey };
        self.events.push_back(event.clone());
        Some(event)
    }

    /// Peeks pending `WM_HOTKEY` messages for the owner and enqueues events.
    pub fn poll_events(&mut self) {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY,
            };
            loop {
                let mut message = MSG::default();
                let has_message = unsafe {
                    PeekMessageW(
                        &mut message,
                        crate::win::sys_hwnd(self.owner),
                        WM_HOTKEY,
                        WM_HOTKEY,
                        PM_REMOVE,
                    )
                };
                if has_message == 0 {
                    break;
                }
                self.decode_hotkey_wparam(message.wParam);
            }
        }
    }

    /// Drains all queued hotkey events, peeking pending messages first.
    pub fn drain_events(&mut self) -> Vec<HotkeyEvent> {
        #[cfg(windows)]
        {
            self.poll_events();
            self.events.drain(..).collect()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    /// Peeks pending messages and returns the oldest queued event.
    pub fn poll_event(&mut self) -> Option<HotkeyEvent> {
        #[cfg(windows)]
        {
            self.poll_events();
            self.events.pop_front()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// Returns the number of active registrations.
    pub fn len(&self) -> usize {
        #[cfg(windows)]
        {
            self.registrations.len()
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    /// Returns `true` when no hotkeys are registered.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(windows)]
impl Drop for HotkeyManager {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
        for id in self.registrations.keys().copied().collect::<Vec<_>>() {
            unsafe {
                UnregisterHotKey(crate::win::sys_hwnd(self.owner), id as i32);
            }
        }
        self.registrations.clear();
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
        assert_eq!(hotkey.to_spec(), "Ctrl+Shift+Space");
        assert_eq!(hotkey.to_string(), "Ctrl+Shift+Space");

        let hotkey = Hotkey::parse(" alt + f4 ").unwrap();
        assert_eq!(hotkey.modifiers(), Modifiers::ALT);
        assert_eq!(hotkey.virtual_key(), 0x73);
        assert_eq!(hotkey.to_spec(), "Alt+F4");

        let hotkey = Hotkey::parse("Win+Shift+Plus").unwrap();
        assert_eq!(hotkey.modifiers(), Modifiers::WINDOWS | Modifiers::SHIFT);
        assert_eq!(hotkey.virtual_key(), 0xBB);
        assert_eq!(hotkey.to_spec(), "Shift+Win+Plus");

        assert_eq!(
            Hotkey::parse("Super+Numpad5").unwrap().to_spec(),
            "Win+Numpad5"
        );
        assert_eq!(
            Hotkey::parse("control+prior").unwrap().to_spec(),
            "Ctrl+PageUp"
        );
        assert_eq!(Hotkey::parse("F24").unwrap().virtual_key(), 0x87);
        assert_eq!(Hotkey::parse("6").unwrap().virtual_key(), 0x36);
        assert_eq!(
            Hotkey::parse("PrintScreen").unwrap().to_spec(),
            "PrintScreen"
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
        assert!(Modifiers::NONE.is_empty());
    }

    #[test]
    fn from_parts_validates_virtual_key() {
        assert!(Hotkey::from_parts(Modifiers::CONTROL, 0).is_err());
        assert!(Hotkey::from_parts(Modifiers::CONTROL, 0x100).is_err());
        assert_eq!(
            Hotkey::from_parts(Modifiers::ALT, 0x41).unwrap().to_spec(),
            "Alt+A"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn manager_reports_unsupported_off_windows() {
        let error = HotkeyManager::new(WindowHandle::from_raw(1)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[cfg(windows)]
    #[test]
    fn registers_and_dispatches_hotkey_smoke() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_HOTKEY};
        let window = crate::win::HiddenTestWindow::new().expect("hidden test window");
        let mut manager = HotkeyManager::new(window.handle()).expect("manager");
        let spec = "Ctrl+Alt+Shift+F24";
        let id = match manager.register(spec) {
            Ok(id) => id,
            Err(err) => panic!("RegisterHotKey failed: {err}"),
        };
        assert_eq!(manager.len(), 1);
        // Duplicate registration must fail with the Win32 error code exposed.
        let duplicate = manager.register(spec).unwrap_err();
        assert!(matches!(duplicate.kind(), ErrorKind::Win32(_)));

        unsafe {
            PostMessageW(window.raw(), WM_HOTKEY, id as usize, 0);
        }
        let event = manager.poll_event().expect("hotkey event");
        assert_eq!(event.id, id);
        assert_eq!(event.hotkey.to_spec(), "Ctrl+Alt+Shift+F24");

        manager.unregister(id).expect("unregister");
        assert!(manager.is_empty());
        let missing = manager.unregister(id).unwrap_err();
        assert_eq!(missing.kind(), &ErrorKind::NotFound);
    }
}
