//! Global hotkeys: portable specification parsing plus Carbon registration.
//!
//! [`Hotkey::parse`] accepts human-readable specifications such as
//! `Ctrl+Shift+Space` or `Cmd+Alt+F12`. Modifier aliases cover
//! `Ctrl`/`Control`, `Alt`/`Option`, `Shift`, and
//! `Cmd`/`Command`/`Platform`/`Super`/`Meta`/`Win`/`Windows` (rendered as
//! `Cmd`). Key names include letters, digits, F1–F24, `Numpad0`–`Numpad9`
//! and common navigation/editing keys (`Space`, `Enter`/`Return`,
//! `Esc`/`Escape`, `Tab`, arrows, `PageUp`/`PageDown`, `Home`/`End`, `Delete`,
//! `Backspace`, punctuation). Kinds are macOS Carbon virtual key codes.
//!
//! On macOS [`HotkeyManager`] installs a Carbon application event handler and
//! registers hotkeys with `RegisterEventHotKey` / `UnregisterEventHotKey`.
//! Presses are decoded from `kEventHotKeyPressed` and queued by a shared
//! handler; the host's AppKit/Carbon run loop must dispatch events for the
//! queue to fill. [`HotkeyManager::poll_events`] does not pump the run loop
//! itself. Registration requires the main thread and returns
//! [`crate::ErrorKind::Unavailable`] elsewhere. F21–F24 have no standard
//! Carbon virtual key codes and return [`crate::ErrorKind::Unsupported`] at
//! registration time (parsing and rendering still round-trip).
//!
//! On non-macOS targets parsing works normally while manager operations
//! return [`crate::ErrorKind::Unsupported`].

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};
#[cfg(target_os = "macos")]
use std::collections::{HashMap, VecDeque};
use std::fmt;
#[cfg(target_os = "macos")]
use std::sync::{Arc, Mutex};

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
    /// Command (Platform) modifier.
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

    #[cfg(target_os = "macos")]
    fn carbon_modifiers(self) -> u32 {
        const CMD_KEY: u32 = 0x0100;
        const SHIFT_KEY: u32 = 0x0200;
        const OPTION_KEY: u32 = 0x0800;
        const CONTROL_KEY: u32 = 0x1000;

        let mut flags = 0;
        if self.contains(Modifiers::CONTROL) {
            flags |= CONTROL_KEY;
        }
        if self.contains(Modifiers::ALT) {
            flags |= OPTION_KEY;
        }
        if self.contains(Modifiers::SHIFT) {
            flags |= SHIFT_KEY;
        }
        if self.contains(Modifiers::PLATFORM) {
            flags |= CMD_KEY;
        }
        flags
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

const LETTER_KEYS: [u8; 26] = [
    0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F, 0x23,
    0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06,
];
const DIGIT_KEYS: [u8; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
const NUMPAD_KEYS: [u8; 10] = [0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5B, 0x5C];
const FUNCTION_KEYS: [u8; 20] = [
    0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A,
    0x40, 0x4F, 0x50, 0x5A,
];
const SYNTHETIC_F21_KEY: u32 = 0x90;
const SYNTHETIC_F24_KEY: u32 = SYNTHETIC_F21_KEY + 3;

const NAMED_KEYS: &[NamedKey] = &[
    NamedKey {
        key_code: 0x31,
        name: "Space",
        aliases: &["SPACEBAR"],
    },
    NamedKey {
        key_code: 0x24,
        name: "Enter",
        aliases: &["RETURN"],
    },
    NamedKey {
        key_code: 0x30,
        name: "Tab",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x35,
        name: "Escape",
        aliases: &["ESC"],
    },
    NamedKey {
        key_code: 0x33,
        name: "Backspace",
        aliases: &["BACK"],
    },
    NamedKey {
        key_code: 0x75,
        name: "Delete",
        aliases: &["DEL", "FORWARDDELETE"],
    },
    NamedKey {
        key_code: 0x73,
        name: "Home",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x77,
        name: "End",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x74,
        name: "PageUp",
        aliases: &["PGUP", "PRIOR"],
    },
    NamedKey {
        key_code: 0x79,
        name: "PageDown",
        aliases: &["PGDN", "PGDOWN", "NEXT"],
    },
    NamedKey {
        key_code: 0x7E,
        name: "Up",
        aliases: &["ARROWUP"],
    },
    NamedKey {
        key_code: 0x7D,
        name: "Down",
        aliases: &["ARROWDOWN"],
    },
    NamedKey {
        key_code: 0x7B,
        name: "Left",
        aliases: &["ARROWLEFT"],
    },
    NamedKey {
        key_code: 0x7C,
        name: "Right",
        aliases: &["ARROWRIGHT"],
    },
    NamedKey {
        key_code: 0x39,
        name: "CapsLock",
        aliases: &["CAPITAL"],
    },
    NamedKey {
        key_code: 0x72,
        name: "Help",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x18,
        name: "Plus",
        aliases: &["EQUAL", "EQUALS"],
    },
    NamedKey {
        key_code: 0x1B,
        name: "Minus",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x2B,
        name: "Comma",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x2F,
        name: "Period",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x2C,
        name: "Slash",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x2A,
        name: "Backslash",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x29,
        name: "Semicolon",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x27,
        name: "Quote",
        aliases: &[],
    },
    NamedKey {
        key_code: 0x32,
        name: "Backtick",
        aliases: &["GRAVE"],
    },
    NamedKey {
        key_code: 0x21,
        name: "BracketLeft",
        aliases: &["LBRACKET"],
    },
    NamedKey {
        key_code: 0x1E,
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
            return Some(u32::from(LETTER_KEYS[usize::from(byte - b'A')]));
        }
        if byte.is_ascii_digit() {
            return Some(u32::from(DIGIT_KEYS[usize::from(byte - b'0')]));
        }
    }
    if let Some(rest) = token.strip_prefix('F') {
        if let Ok(number) = rest.parse::<u8>() {
            if (1..=20).contains(&number) {
                return Some(u32::from(FUNCTION_KEYS[usize::from(number - 1)]));
            }
            if (21..=24).contains(&number) {
                return Some(SYNTHETIC_F21_KEY + u32::from(number - 21));
            }
        }
    }
    if let Some(rest) = token.strip_prefix("NUMPAD") {
        if rest.len() == 1 {
            if let Some(digit) = rest.as_bytes().first().filter(|b| b.is_ascii_digit()) {
                return Some(u32::from(NUMPAD_KEYS[usize::from(*digit - b'0')]));
            }
        }
    }
    NAMED_KEYS
        .iter()
        .find(|def| def.name.eq_ignore_ascii_case(token) || def.aliases.contains(&token))
        .map(|def| def.key_code)
}

fn key_name(key_code: u32) -> String {
    if let Ok(byte) = u8::try_from(key_code) {
        if let Some(index) = LETTER_KEYS.iter().position(|&code| code == byte) {
            return char::from(b'A' + index as u8).to_string();
        }
        if let Some(index) = DIGIT_KEYS.iter().position(|&code| code == byte) {
            return char::from(b'0' + index as u8).to_string();
        }
        if let Some(index) = NUMPAD_KEYS.iter().position(|&code| code == byte) {
            return format!("Numpad{index}");
        }
        if let Some(index) = FUNCTION_KEYS.iter().position(|&code| code == byte) {
            return format!("F{}", index + 1);
        }
    }
    if (SYNTHETIC_F21_KEY..=SYNTHETIC_F24_KEY).contains(&key_code) {
        return format!("F{}", 21 + (key_code - SYNTHETIC_F21_KEY));
    }
    NAMED_KEYS
        .iter()
        .find(|def| def.key_code == key_code)
        .map(|def| def.name.to_string())
        .unwrap_or_else(|| format!("Key_{key_code:02X}"))
}

/// A parsed global hotkey: a modifier set plus a macOS Carbon virtual key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hotkey {
    modifiers: Modifiers,
    key_code: u32,
}

impl Hotkey {
    /// Parses a hotkey specification such as `Ctrl+Shift+Space` or
    /// `Cmd+Option+K`.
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

    /// Creates a hotkey from parsed modifiers and a Carbon virtual key code
    /// (`0x00`–`0xFF`; note `0x00` is the `A` key on macOS).
    pub fn from_parts(modifiers: Modifiers, key_code: u32) -> Result<Self, PlatformError> {
        if key_code > 0xFF {
            return Err(PlatformError::invalid_input(
                "hotkey",
                format!("key code {key_code} is out of range (expected 0..=255)"),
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

    /// Returns the macOS Carbon virtual key code.
    pub const fn virtual_key(self) -> u32 {
        self.key_code
    }

    /// Returns the macOS Carbon virtual key code.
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

/// A successfully registered hotkey and its manager-assigned id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeyEvent {
    /// Manager-assigned id (the Carbon `EventHotKeyID.id`).
    pub id: u32,
    /// The hotkey that was pressed.
    pub hotkey: Hotkey,
}

#[cfg(target_os = "macos")]
type EventQueue = Arc<Mutex<VecDeque<HotkeyEvent>>>;

/// Manages global hotkey registrations on the application event target.
#[derive(Debug)]
pub struct HotkeyManager {
    #[cfg(target_os = "macos")]
    _owner: WindowHandle,
    #[cfg(target_os = "macos")]
    registrations: HashMap<u32, Hotkey>,
    #[cfg(target_os = "macos")]
    hotkey_refs: HashMap<u32, usize>,
    #[cfg(target_os = "macos")]
    events: EventQueue,
    #[cfg(not(target_os = "macos"))]
    _private: (),
}

/// Lowest application-assigned hotkey id.
pub const HOTKEY_ID_MIN: u32 = 1;
/// Highest application-assigned hotkey id (inclusive).
pub const HOTKEY_ID_MAX: u32 = 0xBFFF;

impl HotkeyManager {
    /// Creates a manager that registers hotkeys against `owner`.
    ///
    /// Carbon hotkeys are global to the application event target, so `owner`
    /// is validated and retained for API symmetry; registration itself
    /// requires the main thread.
    pub fn new(owner: WindowHandle) -> Result<Self, PlatformError> {
        validate_window("hotkey_manager", owner)?;
        #[cfg(target_os = "macos")]
        {
            Ok(Self {
                _owner: owner,
                registrations: HashMap::new(),
                hotkey_refs: HashMap::new(),
                events: Arc::new(Mutex::new(VecDeque::new())),
            })
        }
        #[cfg(not(target_os = "macos"))]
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
        #[cfg(target_os = "macos")]
        {
            if (SYNTHETIC_F21_KEY..=SYNTHETIC_F24_KEY).contains(&hotkey.key_code) {
                return Err(PlatformError::new(
                    crate::error::ErrorKind::Unsupported,
                    "register_hotkey",
                    "Carbon defines virtual key codes only for F1-F20",
                ));
            }
            let _mtm = objc2::MainThreadMarker::new().ok_or_else(|| {
                PlatformError::unavailable(
                    "register_hotkey",
                    "Carbon hotkey registration must run on the main thread",
                )
            })?;

            let (id, target) = {
                let mut state = carbon::global().lock().map_err(|_| {
                    PlatformError::unavailable(
                        "register_hotkey",
                        "global hotkey registry lock was poisoned",
                    )
                })?;
                carbon::ensure_handler(&mut state)?;
                let id = carbon::allocate_id(&mut state)?;
                (id, unsafe { carbon::GetApplicationEventTarget() })
            };

            let hotkey_id = carbon::EventHotKeyID {
                signature: carbon::HOTKEY_SIGNATURE,
                id,
            };
            let mut raw_ref: *mut core::ffi::c_void = std::ptr::null_mut();
            let status = unsafe {
                carbon::RegisterEventHotKey(
                    hotkey.key_code,
                    hotkey.modifiers.carbon_modifiers(),
                    hotkey_id,
                    target,
                    0,
                    &mut raw_ref,
                )
            };
            if status != 0 || raw_ref.is_null() {
                return Err(PlatformError::os_status(
                    "register_hotkey",
                    if status != 0 { status } else { -50 },
                ));
            }

            let mut state = carbon::global().lock().map_err(|_| {
                PlatformError::unavailable(
                    "register_hotkey",
                    "global hotkey registry lock was poisoned",
                )
            })?;
            self.registrations.insert(id, hotkey);
            self.hotkey_refs.insert(id, raw_ref as usize);
            state.entries.insert(id, (hotkey, self.events.clone()));
            Ok(id)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = hotkey;
            Err(PlatformError::unsupported("register_hotkey"))
        }
    }

    /// Unregisters a previously registered id.
    pub fn unregister(&mut self, id: u32) -> Result<(), PlatformError> {
        #[cfg(target_os = "macos")]
        {
            let _mtm = objc2::MainThreadMarker::new().ok_or_else(|| {
                PlatformError::unavailable(
                    "unregister_hotkey",
                    "Carbon hotkey unregistration must run on the main thread",
                )
            })?;
            let Some(&raw_ref) = self.hotkey_refs.get(&id) else {
                return Err(PlatformError::not_found(
                    "unregister_hotkey",
                    format!("hotkey id {id} is not registered"),
                ));
            };
            let status =
                unsafe { carbon::UnregisterEventHotKey(raw_ref as *mut core::ffi::c_void) };
            if status != 0 {
                return Err(PlatformError::os_status("unregister_hotkey", status));
            }
            self.hotkey_refs.remove(&id);
            self.registrations.remove(&id);
            if let Ok(mut state) = carbon::global().lock() {
                state.entries.remove(&id);
            }
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = id;
            Err(PlatformError::unsupported("unregister_hotkey"))
        }
    }

    /// Peeks pending hotkey events.
    ///
    /// Carbon delivers hotkeys through the application event handler when the
    /// host run loop dispatches events; this method never pumps the run loop.
    pub fn poll_events(&mut self) {
        #[cfg(target_os = "macos")]
        {
            // Events are enqueued directly by the shared Carbon handler.
        }
    }

    /// Drains all queued hotkey events.
    pub fn drain_events(&mut self) -> Vec<HotkeyEvent> {
        #[cfg(target_os = "macos")]
        {
            self.poll_events();
            self.events
                .lock()
                .map(|mut queue| queue.drain(..).collect())
                .unwrap_or_default()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Vec::new()
        }
    }

    /// Returns the oldest queued event, if any.
    pub fn poll_event(&mut self) -> Option<HotkeyEvent> {
        #[cfg(target_os = "macos")]
        {
            self.poll_events();
            self.events
                .lock()
                .ok()
                .and_then(|mut queue| queue.pop_front())
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }

    /// Returns the number of active registrations.
    pub fn len(&self) -> usize {
        #[cfg(target_os = "macos")]
        {
            self.registrations.len()
        }
        #[cfg(not(target_os = "macos"))]
        {
            0
        }
    }

    /// Returns `true` when no hotkeys are registered.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(target_os = "macos")]
impl Drop for HotkeyManager {
    fn drop(&mut self) {
        for (id, raw_ref) in self.hotkey_refs.drain() {
            unsafe {
                carbon::UnregisterEventHotKey(raw_ref as *mut core::ffi::c_void);
            }
            if let Ok(mut state) = carbon::global().lock() {
                state.entries.remove(&id);
            }
        }
        self.registrations.clear();
    }
}

#[cfg(target_os = "macos")]
mod carbon {
    use super::*;
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};

    pub(super) type OSStatus = i32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct EventHotKeyID {
        pub signature: u32,
        pub id: u32,
    }

    #[repr(C)]
    struct EventTypeSpec {
        event_class: u32,
        event_kind: u32,
    }

    const fn fourcc(bytes: [u8; 4]) -> u32 {
        u32::from_be_bytes(bytes)
    }

    pub(super) const HOTKEY_SIGNATURE: u32 = fourcc(*b"TREL");
    const EVENT_CLASS_KEYBOARD: u32 = fourcc(*b"keyb");
    const EVENT_HOTKEY_PRESSED: u32 = 5;
    const EVENT_PARAM_DIRECT_OBJECT: u32 = fourcc(*b"----");
    const TYPE_EVENT_HOTKEY_ID: u32 = fourcc(*b"hkid");

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        pub(super) fn GetApplicationEventTarget() -> *mut c_void;
        fn InstallEventHandler(
            target: *mut c_void,
            handler: Option<
                unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> OSStatus,
            >,
            num_types: isize,
            types: *const EventTypeSpec,
            user_data: *mut c_void,
            out_ref: *mut *mut c_void,
        ) -> OSStatus;
        fn GetEventParameter(
            event: *mut c_void,
            name: u32,
            desired_type: u32,
            actual_type: *mut u32,
            max_size: usize,
            actual_size: *mut usize,
            data: *mut c_void,
        ) -> OSStatus;
        pub(super) fn RegisterEventHotKey(
            key_code: u32,
            modifiers: u32,
            hotkey_id: EventHotKeyID,
            target: *mut c_void,
            options: u32,
            out_ref: *mut *mut c_void,
        ) -> OSStatus;
        pub(super) fn UnregisterEventHotKey(hotkey_ref: *mut c_void) -> OSStatus;
    }

    pub(super) struct GlobalState {
        handler_installed: bool,
        pub(super) entries: HashMap<u32, (Hotkey, EventQueue)>,
        next_id: u32,
    }

    pub(super) fn global() -> &'static Mutex<GlobalState> {
        static GLOBAL: OnceLock<Mutex<GlobalState>> = OnceLock::new();
        GLOBAL.get_or_init(|| {
            Mutex::new(GlobalState {
                handler_installed: false,
                entries: HashMap::new(),
                next_id: HOTKEY_ID_MIN,
            })
        })
    }

    pub(super) fn ensure_handler(state: &mut GlobalState) -> Result<(), PlatformError> {
        if state.handler_installed {
            return Ok(());
        }
        let spec = EventTypeSpec {
            event_class: EVENT_CLASS_KEYBOARD,
            event_kind: EVENT_HOTKEY_PRESSED,
        };
        let mut handler: *mut c_void = std::ptr::null_mut();
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                Some(hotkey_event_handler),
                1,
                &spec,
                std::ptr::null_mut(),
                &mut handler,
            )
        };
        if status != 0 {
            return Err(PlatformError::os_status("register_hotkey", status));
        }
        state.handler_installed = true;
        Ok(())
    }

    pub(super) fn allocate_id(state: &mut GlobalState) -> Result<u32, PlatformError> {
        for _ in 0..=(HOTKEY_ID_MAX - HOTKEY_ID_MIN) {
            let candidate = state.next_id;
            state.next_id = if candidate >= HOTKEY_ID_MAX {
                HOTKEY_ID_MIN
            } else {
                candidate + 1
            };
            if !state.entries.contains_key(&candidate) {
                return Ok(candidate);
            }
        }
        Err(PlatformError::new(
            crate::error::ErrorKind::Unavailable,
            "register_hotkey",
            "no free hotkey id in the application range",
        ))
    }

    unsafe extern "C" fn hotkey_event_handler(
        _call_ref: *mut c_void,
        event: *mut c_void,
        _user_data: *mut c_void,
    ) -> OSStatus {
        let mut hotkey_id = EventHotKeyID {
            signature: 0,
            id: 0,
        };
        let status = unsafe {
            GetEventParameter(
                event,
                EVENT_PARAM_DIRECT_OBJECT,
                TYPE_EVENT_HOTKEY_ID,
                std::ptr::null_mut(),
                std::mem::size_of::<EventHotKeyID>(),
                std::ptr::null_mut(),
                (&mut hotkey_id as *mut EventHotKeyID).cast(),
            )
        };
        if status == 0 && hotkey_id.signature == HOTKEY_SIGNATURE {
            if let Ok(state) = global().lock() {
                if let Some((hotkey, queue)) = state.entries.get(&hotkey_id.id) {
                    if let Ok(mut queue) = queue.lock() {
                        queue.push_back(HotkeyEvent {
                            id: hotkey_id.id,
                            hotkey: *hotkey,
                        });
                    }
                }
            }
        }
        0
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
        assert_eq!(hotkey.virtual_key(), 0x31);
        assert_eq!(hotkey.key_code(), 0x31);
        assert_eq!(hotkey.to_spec(), "Ctrl+Shift+Space");
        assert_eq!(hotkey.to_string(), "Ctrl+Shift+Space");

        let hotkey = Hotkey::parse(" alt + f4 ").unwrap();
        assert_eq!(hotkey.modifiers(), Modifiers::ALT);
        assert_eq!(hotkey.virtual_key(), 0x76);
        assert_eq!(hotkey.to_spec(), "Alt+F4");

        let hotkey = Hotkey::parse("Cmd+Shift+Plus").unwrap();
        assert_eq!(hotkey.modifiers(), Modifiers::PLATFORM | Modifiers::SHIFT);
        assert_eq!(hotkey.virtual_key(), 0x18);
        assert_eq!(hotkey.to_spec(), "Shift+Cmd+Plus");

        assert_eq!(Hotkey::parse("Platform+A").unwrap().to_spec(), "Cmd+A");
        assert_eq!(Hotkey::parse("Command+A").unwrap().virtual_key(), 0x00);
        assert_eq!(Hotkey::parse("Meta+A").unwrap().virtual_key(), 0x00);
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
        assert_eq!(Hotkey::parse("F1").unwrap().virtual_key(), 0x7A);
        assert_eq!(Hotkey::parse("F20").unwrap().virtual_key(), 0x5A);
        assert_eq!(Hotkey::parse("6").unwrap().virtual_key(), 0x16);
        assert_eq!(Hotkey::parse("A").unwrap().virtual_key(), 0x00);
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
    fn from_parts_validates_key_code() {
        assert!(Hotkey::from_parts(Modifiers::CONTROL, 0x100).is_err());
        assert_eq!(
            Hotkey::from_parts(Modifiers::ALT, 0x31).unwrap().to_spec(),
            "Alt+Space"
        );
        assert_eq!(
            Hotkey::from_parts(Modifiers::PLATFORM, 0)
                .unwrap()
                .to_spec(),
            "Cmd+A"
        );
    }

    #[test]
    fn manager_rejects_null_window() {
        let error = HotkeyManager::new(WindowHandle::from_raw(0)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn manager_reports_unsupported_off_macos() {
        let error = HotkeyManager::new(WindowHandle::from_raw(1)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn register_requires_main_thread_or_supported_key() {
        let mut manager = HotkeyManager::new(WindowHandle::from_raw(1)).expect("manager creation");
        // F21-F24 have no Carbon virtual key codes.
        let error = manager.register("Ctrl+F24").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        // Test threads are not the process main thread, so registration
        // returns a structured Unavailable instead of touching Carbon.
        let error = manager.register("Ctrl+Alt+Shift+F1").unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unavailable);
        assert!(manager.is_empty());
        assert_eq!(manager.len(), 0);
        assert!(manager.poll_event().is_none());
        assert!(manager.drain_events().is_empty());
        manager.poll_events();
    }
}
