//! IME composition, candidate window and message hooks (IMM32).
//!
//! `set_ime_caret_position` positions both the composition window (at the
//! caret in client coordinates) and the candidate window (excluding the caret
//! line using screen coordinates). Call it whenever the caret moves while a
//! composition is active. `set_ime_composition_window` sets only the
//! composition window. `complete_ime_composition` / `cancel_ime_composition`
//! notify the IME through `ImmNotifyIME` (`CPS_COMPLETE` / `CPS_CANCEL`) and
//! `ime_composition_string` reads the current composition string with
//! `ImmGetCompositionStringW`.
//!
//! [`decode_ime_message`] is a pure helper the host can call from its window
//! procedure to classify `WM_IME_*` messages (composition start/update/end,
//! candidate/selection `WM_IME_NOTIFY` changes, requests and key events).
//! These are low-level IMM32 hooks plus a small, portable [`ImeSession`]
//! composition state machine and a minimal TSF thread/document probe
//! ([`crate::TsfSession`]). Full composition editing, TSF text services /
//! TSF-aware IMEs and candidate UI rendering remain the host's responsibility.

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

/// `GCS_COMPSTR`: composition (preedit) string flag from `WM_IME_COMPOSITION`.
pub const IME_GCS_COMPSTR: u32 = 0x0008;
/// `GCS_CURSORPOS`: composition cursor position flag from `WM_IME_COMPOSITION`.
pub const IME_GCS_CURSORPOS: u32 = 0x0080;
/// `GCS_RESULTSTR`: committed result string flag from `WM_IME_COMPOSITION`.
pub const IME_GCS_RESULTSTR: u32 = 0x0800;
/// `GCS_COMPATTR`: composition attribute flag from `WM_IME_COMPOSITION`.
pub const IME_GCS_COMPATTR: u32 = 0x0010;

// Portable `WM_IME_*` message ids (WinUser.h values). Kept local so message
// decoding works and is tested on non-Windows targets too.
const WM_IME_STARTCOMPOSITION: u32 = 0x010D;
const WM_IME_ENDCOMPOSITION: u32 = 0x010E;
const WM_IME_COMPOSITION: u32 = 0x010F;
const WM_IME_NOTIFY: u32 = 0x0282;
const WM_IME_CONTROL: u32 = 0x0283;
const WM_IME_COMPOSITIONFULL: u32 = 0x0284;
const WM_IME_SELECT: u32 = 0x0285;
const WM_IME_CHAR: u32 = 0x0286;
const WM_IME_REQUEST: u32 = 0x0288;
const WM_IME_KEYDOWN: u32 = 0x0290;
const WM_IME_KEYUP: u32 = 0x0291;

/// Portable classification of a `WM_IME_*` window message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeMessage {
    /// `WM_IME_STARTCOMPOSITION`: a composition session started.
    StartComposition,
    /// `WM_IME_COMPOSITION`: composition/result changed; `flags` is the
    /// `GCS_*` bit mask from `wParam`.
    Composition {
        /// `GCS_COMPSTR` / `GCS_RESULTSTR` / `GCS_CURSORPOS` flags.
        flags: u32,
    },
    /// `WM_IME_ENDCOMPOSITION`: the composition session ended.
    EndComposition,
    /// `WM_IME_NOTIFY`: candidate/selection/UI state changed; `code` is the
    /// low-level `IMN_*` notification code from `wParam`.
    Notify {
        /// `IMN_*` notification code.
        code: u32,
    },
    /// `WM_IME_CONTROL`: host-to-IME control command.
    Control {
        /// `IMC_*` command from `wParam`.
        command: u32,
    },
    /// `WM_IME_COMPOSITIONFULL`: the IME could not fit further input.
    CompositionFull,
    /// `WM_IME_SELECT`: an input language/IME was selected.
    Select,
    /// `WM_IME_CHAR`: an IME-generated character (`wParam` is the code unit).
    Char {
        /// Character code unit from `wParam`.
        code_unit: u32,
    },
    /// `WM_IME_REQUEST`: an IME request (`wParam` is the `IMR_*` id).
    Request {
        /// `IMR_*` request id from `wParam`.
        request: u32,
    },
    /// `WM_IME_KEYDOWN`: an IME-key event (`wParam` is the virtual key).
    KeyDown {
        /// Virtual-key code from `wParam`.
        key: u32,
    },
    /// `WM_IME_KEYUP`: an IME-key release (`wParam` is the virtual key).
    KeyUp {
        /// Virtual-key code from `wParam`.
        key: u32,
    },
}

/// Decodes a `WM_IME_*` message into an [`ImeMessage`].
///
/// Returns `None` for non-IME messages. This is a pure classification helper
/// for host window procedures; it does not call IMM32 or mutate IME state.
pub fn decode_ime_message(message: u32, wparam: usize, _lparam: isize) -> Option<ImeMessage> {
    let wparam = wparam as u32;
    match message {
        WM_IME_STARTCOMPOSITION => Some(ImeMessage::StartComposition),
        WM_IME_COMPOSITION => Some(ImeMessage::Composition { flags: wparam }),
        WM_IME_ENDCOMPOSITION => Some(ImeMessage::EndComposition),
        WM_IME_NOTIFY => Some(ImeMessage::Notify { code: wparam }),
        WM_IME_CONTROL => Some(ImeMessage::Control { command: wparam }),
        WM_IME_COMPOSITIONFULL => Some(ImeMessage::CompositionFull),
        WM_IME_SELECT => Some(ImeMessage::Select),
        WM_IME_CHAR => Some(ImeMessage::Char { code_unit: wparam }),
        WM_IME_REQUEST => Some(ImeMessage::Request { request: wparam }),
        WM_IME_KEYDOWN => Some(ImeMessage::KeyDown { key: wparam }),
        WM_IME_KEYUP => Some(ImeMessage::KeyUp { key: wparam }),
        _ => None,
    }
}

#[cfg(windows)]
fn with_ime_context<T>(
    operation: &'static str,
    window: WindowHandle,
    f: impl FnOnce(windows_sys::Win32::UI::Input::Ime::HIMC) -> Result<T, PlatformError>,
) -> Result<T, PlatformError> {
    use windows_sys::Win32::UI::Input::Ime::{ImmGetContext, ImmReleaseContext};

    let hwnd = crate::win::sys_hwnd(window);
    let himc = unsafe { ImmGetContext(hwnd) };
    if himc.is_null() {
        return Err(PlatformError::new(
            crate::error::ErrorKind::Unavailable,
            operation,
            "no input method context is available for the window",
        ));
    }
    let result = f(himc);
    unsafe {
        ImmReleaseContext(hwnd, himc);
    }
    result
}

/// Caret geometry in physical client pixels derived from logical bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeCaretBounds {
    /// Caret left edge in client coordinates (physical pixels).
    pub client_x: i32,
    /// Caret top edge in client coordinates (physical pixels).
    pub client_y: i32,
    /// Caret line height in physical pixels (at least 1).
    pub line_height: i32,
}

/// Converts logical-pixel caret bounds (for example from GPUI
/// `bounds_for_range`) into IMM32 client coordinates using the window scale
/// factor. All inputs must be finite and `scale_factor` must be positive.
pub fn ime_caret_bounds(
    logical_x: f32,
    logical_y: f32,
    logical_height: f32,
    scale_factor: f32,
) -> Result<ImeCaretBounds, PlatformError> {
    let valid = |value: f32| value.is_finite();
    let total = logical_x + logical_height;
    if !valid(logical_x) || !valid(logical_y) || !valid(logical_height) || !valid(scale_factor) {
        return Err(PlatformError::invalid_input(
            "ime_bounds",
            "caret bounds and scale factor must be finite",
        ));
    }
    if scale_factor <= 0.0 {
        return Err(PlatformError::invalid_input(
            "ime_bounds",
            "scale factor must be positive",
        ));
    }
    if logical_height < 0.0 || !valid(total) {
        return Err(PlatformError::invalid_input(
            "ime_bounds",
            "caret height must not be negative or overflow",
        ));
    }
    let scaled_x = (logical_x * scale_factor).round();
    let scaled_y = (logical_y * scale_factor).round();
    let scaled_height = (logical_height * scale_factor).round().max(1.0);
    if scaled_x < i32::MIN as f32
        || scaled_x > i32::MAX as f32
        || scaled_y < i32::MIN as f32
        || scaled_y > i32::MAX as f32
        || scaled_height > i32::MAX as f32
    {
        return Err(PlatformError::invalid_input(
            "ime_bounds",
            "scaled caret bounds exceed coordinate range",
        ));
    }
    Ok(ImeCaretBounds {
        client_x: scaled_x as i32,
        client_y: scaled_y as i32,
        line_height: scaled_height as i32,
    })
}

/// Adapter from logical caret bounds (GPUI `bounds_for_range`) to the IMM32
/// composition/candidate window position. Validates and converts the bounds
/// with [`ime_caret_bounds`], then calls [`set_ime_caret_position`].
pub fn set_ime_caret_from_bounds(
    window: WindowHandle,
    logical_x: f32,
    logical_y: f32,
    logical_height: f32,
    scale_factor: f32,
) -> Result<ImeCaretBounds, PlatformError> {
    validate_window("ime_position", window)?;
    let caret = ime_caret_bounds(logical_x, logical_y, logical_height, scale_factor)?;
    set_ime_caret_position(window, caret.client_x, caret.client_y, caret.line_height)?;
    Ok(caret)
}

/// Positions only the IME composition window at a caret in client coordinates.
pub fn set_ime_composition_window(
    window: WindowHandle,
    client_x: i32,
    client_y: i32,
) -> Result<(), PlatformError> {
    validate_window("ime_composition", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{POINT, RECT};
        use windows_sys::Win32::UI::Input::Ime::{
            ImmSetCompositionWindow, CFS_POINT, COMPOSITIONFORM,
        };

        with_ime_context("ime_composition", window, |himc| {
            let composition = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: POINT {
                    x: client_x,
                    y: client_y,
                },
                rcArea: RECT::default(),
            };
            if unsafe { ImmSetCompositionWindow(himc, &composition) } == 0 {
                return Err(PlatformError::win32(
                    "ime_composition",
                    crate::win::last_error(),
                ));
            }
            Ok(())
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (client_x, client_y);
        Err(PlatformError::unsupported("ime_composition"))
    }
}

/// Positions the IME composition and candidate windows at a caret in the
/// window's client area.
///
/// `line_height` is the caret line height in physical pixels; it is clamped to
/// at least 1 when building the candidate exclusion rectangle.
pub fn set_ime_caret_position(
    window: WindowHandle,
    client_x: i32,
    client_y: i32,
    line_height: i32,
) -> Result<(), PlatformError> {
    validate_window("ime_position", window)?;
    if line_height < 0 {
        return Err(PlatformError::invalid_input(
            "ime_position",
            "line_height must not be negative",
        ));
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::Input::Ime::{
            ImmSetCandidateWindow, ImmSetCompositionWindow, CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT,
            COMPOSITIONFORM,
        };

        let hwnd = crate::win::sys_hwnd(window);
        with_ime_context("ime_position", window, |himc| {
            let composition = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: POINT {
                    x: client_x,
                    y: client_y,
                },
                rcArea: RECT::default(),
            };
            if unsafe { ImmSetCompositionWindow(himc, &composition) } == 0 {
                return Err(PlatformError::win32(
                    "ime_composition",
                    crate::win::last_error(),
                ));
            }

            let mut screen = POINT {
                x: client_x,
                y: client_y,
            };
            if unsafe { ClientToScreen(hwnd, &mut screen) } == 0 {
                return Err(PlatformError::win32(
                    "ime_position",
                    crate::win::last_error(),
                ));
            }

            let height = line_height.max(1);
            let candidate = CANDIDATEFORM {
                dwIndex: 0,
                dwStyle: CFS_EXCLUDE,
                ptCurrentPos: screen,
                rcArea: RECT {
                    left: screen.x,
                    top: screen.y,
                    right: screen.x + 1,
                    bottom: screen.y + height,
                },
            };
            if unsafe { ImmSetCandidateWindow(himc, &candidate) } == 0 {
                return Err(PlatformError::win32(
                    "ime_candidate",
                    crate::win::last_error(),
                ));
            }
            Ok(())
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (client_x, client_y, line_height);
        Err(PlatformError::unsupported("ime_position"))
    }
}

#[cfg(windows)]
fn notify_composition(
    operation: &'static str,
    window: WindowHandle,
    composition_string: u32,
) -> Result<(), PlatformError> {
    use windows_sys::Win32::UI::Input::Ime::{ImmNotifyIME, NI_COMPOSITIONSTR};

    with_ime_context(operation, window, |himc| {
        if unsafe { ImmNotifyIME(himc, NI_COMPOSITIONSTR, composition_string, 0) } == 0 {
            return Err(PlatformError::win32(operation, crate::win::last_error()));
        }
        Ok(())
    })
}

/// Asks the IME to commit/finalize the current composition (`ImmNotifyIME`
/// with `NI_COMPOSITIONSTR` / `CPS_COMPLETE`).
pub fn complete_ime_composition(window: WindowHandle) -> Result<(), PlatformError> {
    validate_window("ime_complete", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::CPS_COMPLETE;
        notify_composition("ime_complete", window, CPS_COMPLETE)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_complete"))
    }
}

/// Asks the IME to discard/cancel the current composition (`ImmNotifyIME`
/// with `NI_COMPOSITIONSTR` / `CPS_CANCEL`).
pub fn cancel_ime_composition(window: WindowHandle) -> Result<(), PlatformError> {
    validate_window("ime_cancel", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::CPS_CANCEL;
        notify_composition("ime_cancel", window, CPS_CANCEL)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_cancel"))
    }
}

#[cfg(windows)]
fn ime_get_string(
    operation: &'static str,
    window: WindowHandle,
    composition_string: u32,
) -> Result<String, PlatformError> {
    use windows_sys::Win32::UI::Input::Ime::ImmGetCompositionStringW;

    with_ime_context(operation, window, |himc| {
        let bytes =
            unsafe { ImmGetCompositionStringW(himc, composition_string, std::ptr::null_mut(), 0) };
        if bytes < 0 {
            return Err(PlatformError::win32(operation, crate::win::last_error()));
        }
        if bytes == 0 {
            return Ok(String::new());
        }
        let max_units = (bytes as usize).div_ceil(2);
        let mut buffer = vec![0u16; max_units];
        let copied = unsafe {
            ImmGetCompositionStringW(
                himc,
                composition_string,
                buffer.as_mut_ptr() as *mut core::ffi::c_void,
                (buffer.len() * 2) as u32,
            )
        };
        if copied < 0 {
            return Err(PlatformError::win32(operation, crate::win::last_error()));
        }
        buffer.truncate((copied as usize) / 2);
        Ok(String::from_utf16_lossy(&buffer))
    })
}

/// Reads the current IMM32 composition string (`GCS_COMPSTR`).
///
/// Returns an empty string when there is no active composition string, or an
/// error when the window has no IME context or the query fails. TSF-aware
/// hosts should read composition state from their TSF text service instead.
pub fn ime_composition_string(window: WindowHandle) -> Result<String, PlatformError> {
    validate_window("ime_composition_string", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::GCS_COMPSTR;
        ime_get_string("ime_composition_string", window, GCS_COMPSTR)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_composition_string"))
    }
}

/// Reads the committed IMM32 result string (`GCS_RESULTSTR`) for the current
/// `WM_IME_COMPOSITION` result.
pub fn ime_result_string(window: WindowHandle) -> Result<String, PlatformError> {
    validate_window("ime_result_string", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::GCS_RESULTSTR;
        ime_get_string("ime_result_string", window, GCS_RESULTSTR)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_result_string"))
    }
}

/// Calls `ImmNotifyIME` with `NI_COMPOSITIONSTR` and `CPS_CONVERT`.
pub fn convert_ime_composition(window: WindowHandle) -> Result<(), PlatformError> {
    validate_window("ime_convert", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::CPS_CONVERT;
        notify_composition("ime_convert", window, CPS_CONVERT)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_convert"))
    }
}

/// Calls `ImmNotifyIME` with `NI_COMPOSITIONSTR` and `CPS_REVERT`.
pub fn revert_ime_composition(window: WindowHandle) -> Result<(), PlatformError> {
    validate_window("ime_revert", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::CPS_REVERT;
        notify_composition("ime_revert", window, CPS_REVERT)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_revert"))
    }
}

/// Returns whether the IME is currently open for `window` (`ImmGetOpenStatus`).
pub fn ime_is_open(window: WindowHandle) -> Result<bool, PlatformError> {
    validate_window("ime_open_status", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::ImmGetOpenStatus;
        with_ime_context("ime_open_status", window, |himc| {
            Ok(unsafe { ImmGetOpenStatus(himc) } != 0)
        })
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_open_status"))
    }
}

/// Opens or closes the IME for `window` (`ImmSetOpenStatus`).
pub fn set_ime_open_status(window: WindowHandle, open: bool) -> Result<(), PlatformError> {
    validate_window("ime_open_status", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::ImmSetOpenStatus;
        with_ime_context("ime_open_status", window, |himc| {
            let opened = i32::from(open);
            if unsafe { ImmSetOpenStatus(himc, opened) } == 0 {
                return Err(PlatformError::win32(
                    "ime_open_status",
                    crate::win::last_error(),
                ));
            }
            Ok(())
        })
    }
    #[cfg(not(windows))]
    {
        let _ = open;
        Err(PlatformError::unsupported("ime_open_status"))
    }
}

/// Composition font used by `ImmSetCompositionFontW` / `ImmGetCompositionFontW`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImeCompositionFont {
    /// Face name (must fit in `LOGFONTW::lfFaceName`, at most 31 UTF-16 units).
    pub face_name: String,
    /// `LOGFONTW::lfHeight` (negative values use character height).
    pub height: i32,
    /// `LOGFONTW::lfWeight` (0..=1000, e.g. 400 normal / 700 bold).
    pub weight: i32,
    /// Whether the font is italic.
    pub italic: bool,
}

/// Validates composition font parameters before calling IMM32.
pub fn validate_ime_composition_font(font: &ImeCompositionFont) -> Result<(), PlatformError> {
    if !(0..=1000).contains(&font.weight) {
        return Err(PlatformError::invalid_input(
            "ime_font",
            "font weight must be in 0..=1000",
        ));
    }
    if font.face_name.is_empty() {
        return Err(PlatformError::invalid_input(
            "ime_font",
            "face name must not be empty",
        ));
    }
    if font
        .face_name
        .chars()
        .any(|ch| ch == '\0' || ch.is_control())
    {
        return Err(PlatformError::invalid_input(
            "ime_font",
            "face name must not contain NUL or control characters",
        ));
    }
    if font.face_name.encode_utf16().count() > 31 {
        return Err(PlatformError::invalid_input(
            "ime_font",
            "face name must fit in 31 UTF-16 code units",
        ));
    }
    Ok(())
}

/// Applies the composition window font with `ImmSetCompositionFontW`.
pub fn set_ime_composition_font(
    window: WindowHandle,
    font: &ImeCompositionFont,
) -> Result<(), PlatformError> {
    validate_window("ime_font", window)?;
    validate_ime_composition_font(font)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Gdi::{DEFAULT_CHARSET, LOGFONTW};
        use windows_sys::Win32::UI::Input::Ime::ImmSetCompositionFontW;

        let mut raw = LOGFONTW {
            lfHeight: font.height,
            lfWeight: font.weight,
            lfItalic: u8::from(font.italic),
            lfCharSet: DEFAULT_CHARSET,
            ..LOGFONTW::default()
        };
        for (slot, unit) in raw
            .lfFaceName
            .iter_mut()
            .take(31)
            .zip(font.face_name.encode_utf16())
        {
            *slot = unit;
        }
        with_ime_context("ime_font", window, |himc| {
            if unsafe { ImmSetCompositionFontW(himc, &raw) } == 0 {
                return Err(PlatformError::win32("ime_font", crate::win::last_error()));
            }
            Ok(())
        })
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_font"))
    }
}

/// Reads the current composition window font with `ImmGetCompositionFontW`.
pub fn ime_composition_font(window: WindowHandle) -> Result<ImeCompositionFont, PlatformError> {
    validate_window("ime_font", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Gdi::LOGFONTW;
        use windows_sys::Win32::UI::Input::Ime::ImmGetCompositionFontW;

        with_ime_context("ime_font", window, |himc| {
            let mut raw = LOGFONTW::default();
            if unsafe { ImmGetCompositionFontW(himc, &mut raw) } == 0 {
                return Err(PlatformError::win32("ime_font", crate::win::last_error()));
            }
            let units: Vec<u16> = raw
                .lfFaceName
                .iter()
                .copied()
                .take_while(|unit| *unit != 0)
                .collect();
            Ok(ImeCompositionFont {
                face_name: String::from_utf16_lossy(&units),
                height: raw.lfHeight,
                weight: raw.lfWeight,
                italic: raw.lfItalic != 0,
            })
        })
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_font"))
    }
}

/// Parsed `CANDIDATELIST` returned by `ImmGetCandidateListW`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImeCandidateList {
    /// `CANDIDATELIST::dwStyle`.
    pub style: u32,
    /// Zero-based selected candidate index.
    pub selection: u32,
    /// `dwPageStart` of the visible page.
    pub page_start: u32,
    /// `dwPageSize` of the visible page.
    pub page_size: u32,
    /// Candidate strings in list order.
    pub candidates: Vec<String>,
}

const MAX_CANDIDATES: usize = 256;
const MAX_CANDIDATE_LIST_BYTES: usize = 256 * 1024;

/// Parses a raw `CANDIDATELIST` buffer (portable; used by
/// [`ime_candidate_list`] and testable on every target).
pub fn parse_ime_candidate_list(bytes: &[u8]) -> Result<Option<ImeCandidateList>, PlatformError> {
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.len() > MAX_CANDIDATE_LIST_BYTES {
        return Err(PlatformError::invalid_input(
            "ime_candidate_list",
            "candidate list exceeds size limit",
        ));
    }
    if bytes.len() < 24 {
        return Err(PlatformError::invalid_input(
            "ime_candidate_list",
            "candidate list header is truncated",
        ));
    }
    let read_u32 = |offset: usize| -> Result<u32, PlatformError> {
        bytes
            .get(offset..offset + 4)
            .and_then(|slice| slice.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or_else(|| {
                PlatformError::invalid_input("ime_candidate_list", "candidate list is truncated")
            })
    };
    let size = read_u32(0)? as usize;
    let style = read_u32(4)?;
    let count = read_u32(8)?;
    let selection = read_u32(12)?;
    let page_start = read_u32(16)?;
    let page_size = read_u32(20)?;
    if size < 24 || size > bytes.len() {
        return Err(PlatformError::invalid_input(
            "ime_candidate_list",
            "candidate list dwSize is outside the buffer",
        ));
    }
    if count as usize > MAX_CANDIDATES {
        return Err(PlatformError::invalid_input(
            "ime_candidate_list",
            "candidate list count exceeds limit",
        ));
    }
    let offsets_end = 24usize
        .checked_add((count as usize).saturating_mul(4))
        .ok_or_else(|| {
            PlatformError::invalid_input("ime_candidate_list", "candidate list offset overflow")
        })?;
    if offsets_end > size {
        return Err(PlatformError::invalid_input(
            "ime_candidate_list",
            "candidate list offsets exceed dwSize",
        ));
    }
    let mut candidates = Vec::with_capacity(count as usize);
    for index in 0..count as usize {
        let offset = read_u32(24 + index * 4)? as usize;
        if offset < offsets_end || offset >= size {
            return Err(PlatformError::invalid_input(
                "ime_candidate_list",
                "candidate string offset is outside the candidate area",
            ));
        }
        let mut units = Vec::new();
        let mut cursor = offset;
        loop {
            if cursor + 2 > size {
                return Err(PlatformError::invalid_input(
                    "ime_candidate_list",
                    "candidate string is missing its NUL terminator",
                ));
            }
            let unit = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]);
            cursor += 2;
            if unit == 0 {
                break;
            }
            units.push(unit);
        }
        candidates.push(String::from_utf16_lossy(&units));
    }
    Ok(Some(ImeCandidateList {
        style,
        selection,
        page_start,
        page_size,
        candidates,
    }))
}

/// Reads the IMM32 candidate list for `index` with `ImmGetCandidateListW`.
pub fn ime_candidate_list(
    window: WindowHandle,
    index: u32,
) -> Result<Option<ImeCandidateList>, PlatformError> {
    validate_window("ime_candidate_list", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::{ImmGetCandidateListW, CANDIDATELIST};

        with_ime_context("ime_candidate_list", window, |himc| {
            let bytes = unsafe { ImmGetCandidateListW(himc, index, std::ptr::null_mut(), 0) };
            if bytes == 0 {
                return Ok(None);
            }
            if bytes as usize > MAX_CANDIDATE_LIST_BYTES {
                return Err(PlatformError::new(
                    crate::error::ErrorKind::Unavailable,
                    "ime_candidate_list",
                    "candidate list exceeds size limit",
                ));
            }
            let mut buffer = vec![0u8; bytes as usize];
            let copied = unsafe {
                ImmGetCandidateListW(
                    himc,
                    index,
                    buffer.as_mut_ptr() as *mut CANDIDATELIST,
                    bytes,
                )
            };
            if copied == 0 {
                return Err(PlatformError::win32(
                    "ime_candidate_list",
                    crate::win::last_error(),
                ));
            }
            buffer.truncate(copied as usize);
            parse_ime_candidate_list(&buffer)
        })
    }
    #[cfg(not(windows))]
    {
        let _ = index;
        Err(PlatformError::unsupported("ime_candidate_list"))
    }
}

/// Portable composition state machine mirroring the IMM32 message sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeSessionEvent {
    /// `WM_IME_STARTCOMPOSITION` began a preedit session.
    Started,
    /// Preedit text / cursor changed (`WM_IME_COMPOSITION` with `GCS_COMPSTR`).
    Updated {
        preedit: String,
        cursor_utf16: usize,
    },
    /// Result string committed (`WM_IME_COMPOSITION` with `GCS_RESULTSTR`).
    Committed(String),
    /// `WM_IME_ENDCOMPOSITION` ended the composition session.
    Ended,
    /// The host explicitly cancelled/discarded the composition.
    Cancelled,
}

/// Portable IME composition session (preedit, cursor in UTF-16 units and
/// committed results) independent of GPUI or IMM32.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImeSession {
    active: bool,
    preedit: String,
    cursor_utf16: usize,
    committed: Vec<String>,
}

impl ImeSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    /// Cursor position inside [`Self::preedit`] in UTF-16 code units.
    pub fn cursor_utf16(&self) -> usize {
        self.cursor_utf16
    }

    /// Committed result strings not yet drained with [`Self::take_committed`].
    pub fn committed(&self) -> &[String] {
        &self.committed
    }

    /// Drains committed result strings in arrival order.
    pub fn take_committed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.committed)
    }

    /// Starts a new composition, clearing any previous preedit.
    pub fn start(&mut self) -> ImeSessionEvent {
        self.active = true;
        self.preedit.clear();
        self.cursor_utf16 = 0;
        ImeSessionEvent::Started
    }

    /// Updates the preedit string and optionally the UTF-16 cursor position
    /// (clamped to the end of the preedit). Implicitly starts a session when
    /// inactive so hosts that skip `WM_IME_STARTCOMPOSITION` still recover.
    pub fn update(
        &mut self,
        preedit: impl Into<String>,
        cursor_utf16: Option<usize>,
    ) -> ImeSessionEvent {
        self.active = true;
        self.preedit = preedit.into();
        let length = self.preedit.encode_utf16().count();
        self.cursor_utf16 = cursor_utf16.unwrap_or(length).min(length);
        ImeSessionEvent::Updated {
            preedit: self.preedit.clone(),
            cursor_utf16: self.cursor_utf16,
        }
    }

    /// Records a committed result and clears the preedit. The session remains
    /// active until [`Self::end`] (matching `WM_IME_COMPOSITION` followed by
    /// `WM_IME_ENDCOMPOSITION`).
    pub fn commit(&mut self, result: &str) -> ImeSessionEvent {
        self.preedit.clear();
        self.cursor_utf16 = 0;
        self.committed.push(result.to_string());
        ImeSessionEvent::Committed(result.to_string())
    }

    /// Ends the composition session (`WM_IME_ENDCOMPOSITION`).
    pub fn end(&mut self) -> ImeSessionEvent {
        self.active = false;
        self.preedit.clear();
        self.cursor_utf16 = 0;
        ImeSessionEvent::Ended
    }

    /// Discards the current preedit and ends the session.
    pub fn cancel(&mut self) -> ImeSessionEvent {
        self.active = false;
        self.preedit.clear();
        self.cursor_utf16 = 0;
        ImeSessionEvent::Cancelled
    }

    /// Applies strings decoded from `WM_IME_COMPOSITION` flags (preedit with
    /// optional cursor and/or committed result). Returns events in order.
    pub fn apply_composition(
        &mut self,
        preedit: Option<&str>,
        cursor_utf16: Option<usize>,
        result: Option<&str>,
    ) -> Vec<ImeSessionEvent> {
        let mut events = Vec::new();
        if let Some(preedit) = preedit {
            if !self.active {
                events.push(self.start());
            }
            events.push(self.update(preedit, cursor_utf16));
        }
        if let Some(result) = result {
            events.push(self.commit(result));
        }
        events
    }

    /// Handles the start/end message variants from [`decode_ime_message`].
    pub fn handle_message(&mut self, message: ImeMessage) -> Option<ImeSessionEvent> {
        match message {
            ImeMessage::StartComposition => Some(self.start()),
            ImeMessage::EndComposition => Some(self.end()),
            ImeMessage::Composition { .. }
            | ImeMessage::Notify { .. }
            | ImeMessage::Control { .. }
            | ImeMessage::CompositionFull
            | ImeMessage::Select
            | ImeMessage::Char { .. }
            | ImeMessage::Request { .. }
            | ImeMessage::KeyDown { .. }
            | ImeMessage::KeyUp { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn rejects_invalid_input_before_platform_call() {
        assert_eq!(
            set_ime_caret_position(WindowHandle::from_raw(0), 0, 0, 16)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            set_ime_caret_position(WindowHandle::from_raw(1), 0, 0, -1)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            set_ime_composition_window(WindowHandle::from_raw(0), 1, 2)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        for error in [
            complete_ime_composition(WindowHandle::from_raw(0)).unwrap_err(),
            cancel_ime_composition(WindowHandle::from_raw(0)).unwrap_err(),
            ime_composition_string(WindowHandle::from_raw(0)).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn caret_bounds_scale_and_validate_logical_geometry() {
        let caret = ime_caret_bounds(10.0, 20.5, 16.0, 1.5).expect("valid bounds");
        assert_eq!(
            caret,
            ImeCaretBounds {
                client_x: 15,
                client_y: 31,
                line_height: 24,
            }
        );
        // Tiny heights clamp to one physical pixel.
        let thin = ime_caret_bounds(0.0, 0.0, 0.1, 1.0).expect("thin caret");
        assert_eq!(thin.line_height, 1);
        for error in [
            ime_caret_bounds(f32::NAN, 0.0, 16.0, 1.0).unwrap_err(),
            ime_caret_bounds(0.0, f32::INFINITY, 16.0, 1.0).unwrap_err(),
            ime_caret_bounds(0.0, 0.0, -1.0, 1.0).unwrap_err(),
            ime_caret_bounds(0.0, 0.0, 16.0, 0.0).unwrap_err(),
            ime_caret_bounds(0.0, 0.0, 16.0, -2.0).unwrap_err(),
            ime_caret_bounds(0.0, 0.0, 16.0, f32::NAN).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        }
        // Mutation/validation of null window happens before bounds.
        assert_eq!(
            set_ime_caret_from_bounds(WindowHandle::from_raw(0), 0.0, 0.0, 16.0, 1.0)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[test]
    fn decodes_ime_messages_portably() {
        assert_eq!(
            decode_ime_message(WM_IME_STARTCOMPOSITION, 0, 0),
            Some(ImeMessage::StartComposition)
        );
        assert_eq!(
            decode_ime_message(WM_IME_COMPOSITION, 0x0808, 0),
            Some(ImeMessage::Composition { flags: 0x0808 })
        );
        assert_eq!(
            decode_ime_message(WM_IME_ENDCOMPOSITION, 0, 0),
            Some(ImeMessage::EndComposition)
        );
        assert_eq!(
            decode_ime_message(WM_IME_NOTIFY, 0x0006, 0),
            Some(ImeMessage::Notify { code: 0x0006 })
        );
        assert_eq!(
            decode_ime_message(WM_IME_CONTROL, 0x0001, 0),
            Some(ImeMessage::Control { command: 0x0001 })
        );
        assert_eq!(
            decode_ime_message(WM_IME_COMPOSITIONFULL, 0, 0),
            Some(ImeMessage::CompositionFull)
        );
        assert_eq!(
            decode_ime_message(WM_IME_SELECT, 0, 0),
            Some(ImeMessage::Select)
        );
        assert_eq!(
            decode_ime_message(WM_IME_CHAR, 0x4E2D, 0),
            Some(ImeMessage::Char { code_unit: 0x4E2D })
        );
        assert_eq!(
            decode_ime_message(WM_IME_REQUEST, 0x0008, 0),
            Some(ImeMessage::Request { request: 0x0008 })
        );
        assert_eq!(
            decode_ime_message(WM_IME_KEYDOWN, 0x41, 0),
            Some(ImeMessage::KeyDown { key: 0x41 })
        );
        assert_eq!(
            decode_ime_message(WM_IME_KEYUP, 0x41, 0),
            Some(ImeMessage::KeyUp { key: 0x41 })
        );
        assert_eq!(decode_ime_message(0x0100, 0, 0), None);
        assert_eq!(decode_ime_message(0x0000, 0, 0), None);
    }

    #[test]
    fn ime_session_tracks_preedit_cursor_and_commits() {
        let mut session = ImeSession::new();
        assert!(!session.is_active());
        assert_eq!(session.start(), ImeSessionEvent::Started);
        assert!(session.is_active());
        // Cursor is clamped to UTF-16 length (CJK + supplementary emoji).
        let event = session.update("中😀", Some(99));
        assert_eq!(
            event,
            ImeSessionEvent::Updated {
                preedit: "中😀".to_string(),
                cursor_utf16: 3,
            }
        );
        assert_eq!(session.preedit(), "中😀");
        assert_eq!(session.cursor_utf16(), 3);
        assert_eq!(
            session.update("中", Some(1)),
            ImeSessionEvent::Updated {
                preedit: "中".to_string(),
                cursor_utf16: 1,
            }
        );
        assert_eq!(
            session.commit("中文"),
            ImeSessionEvent::Committed("中文".into())
        );
        assert_eq!(session.preedit(), "");
        assert_eq!(session.cursor_utf16(), 0);
        assert!(session.is_active());
        assert_eq!(session.committed(), &["中文".to_string()]);
        assert_eq!(session.end(), ImeSessionEvent::Ended);
        assert!(!session.is_active());
        assert_eq!(session.take_committed(), vec!["中文".to_string()]);
        assert!(session.take_committed().is_empty());

        // Cancel discards preedit without committing anything.
        session.start();
        session.update("あ", Some(0));
        assert_eq!(session.cancel(), ImeSessionEvent::Cancelled);
        assert!(!session.is_active());
        assert_eq!(session.preedit(), "");
        assert!(session.committed().is_empty());
        assert_eq!(
            session.handle_message(ImeMessage::StartComposition),
            Some(ImeSessionEvent::Started)
        );
        assert_eq!(
            session.handle_message(ImeMessage::EndComposition),
            Some(ImeSessionEvent::Ended)
        );
        assert_eq!(
            session.handle_message(ImeMessage::Notify { code: 0x0006 }),
            None
        );
    }

    #[test]
    fn ime_session_applies_composition_strings_and_recovers_from_missing_start() {
        let mut session = ImeSession::new();
        let events = session.apply_composition(Some("n"), Some(1), None);
        assert_eq!(
            events,
            vec![
                ImeSessionEvent::Started,
                ImeSessionEvent::Updated {
                    preedit: "n".to_string(),
                    cursor_utf16: 1,
                },
            ]
        );
        let events = session.apply_composition(None, None, Some("你"));
        assert_eq!(events, vec![ImeSessionEvent::Committed("你".to_string())]);
        assert_eq!(session.take_committed(), vec!["你".to_string()]);
        // Both preedit and result in one message are applied in order.
        let events = session.apply_composition(Some("ni"), Some(2), Some("你"));
        assert_eq!(events.len(), 2);
        assert!(matches!(events[0], ImeSessionEvent::Updated { .. }));
        assert_eq!(events[1], ImeSessionEvent::Committed("你".to_string()));
    }

    #[test]
    fn parses_candidate_lists_and_rejects_malformed_buffers() {
        assert_eq!(parse_ime_candidate_list(&[]).expect("empty"), None);
        let candidates = ["你", "好", "世界"];
        let header_size = 24 + candidates.len() * 4;
        let mut bytes = Vec::new();
        let offsets: Vec<u32> = {
            let mut cursor = header_size as u32;
            let mut out = Vec::new();
            for candidate in candidates {
                out.push(cursor);
                cursor += (candidate.encode_utf16().count() as u32 + 1) * 2;
            }
            out
        };
        let total = {
            let last = *offsets.last().expect("offset");
            let last_len = (candidates[2].encode_utf16().count() as u32 + 1) * 2;
            (last + last_len) as usize
        };
        bytes.extend_from_slice(&(total as u32).to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&(candidates.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&3u32.to_le_bytes());
        for offset in &offsets {
            bytes.extend_from_slice(&offset.to_le_bytes());
        }
        for candidate in candidates {
            for unit in candidate.encode_utf16() {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            bytes.extend_from_slice(&0u16.to_le_bytes());
        }
        let parsed = parse_ime_candidate_list(&bytes)
            .expect("valid candidate list")
            .expect("present");
        assert_eq!(
            parsed,
            ImeCandidateList {
                style: 1,
                selection: 2,
                page_start: 0,
                page_size: 3,
                candidates: vec!["你".to_string(), "好".to_string(), "世界".to_string()],
            }
        );
        // Truncated header, oversized size, bad offsets and unterminated text fail.
        assert_eq!(
            parse_ime_candidate_list(&bytes[..20]).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let mut bad_size = bytes.clone();
        bad_size[0..4].copy_from_slice(&(total as u32 + 4).to_le_bytes());
        assert_eq!(
            parse_ime_candidate_list(&bad_size).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let mut bad_offset = bytes.clone();
        bad_offset[24..28].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            parse_ime_candidate_list(&bad_offset).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let mut unterminated = bytes.clone();
        let last = unterminated.len() - 2;
        unterminated[last..].copy_from_slice(&0x4E2Du16.to_le_bytes());
        assert_eq!(
            parse_ime_candidate_list(&unterminated).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let mut too_many = bytes.clone();
        too_many[8..12].copy_from_slice(&500u32.to_le_bytes());
        assert_eq!(
            parse_ime_candidate_list(&too_many).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[test]
    fn validates_composition_font_and_new_ime_inputs() {
        let valid = ImeCompositionFont {
            face_name: "Microsoft YaHei".to_string(),
            height: -18,
            weight: 400,
            italic: false,
        };
        assert!(validate_ime_composition_font(&valid).is_ok());
        for bad in [
            ImeCompositionFont {
                face_name: String::new(),
                ..valid.clone()
            },
            ImeCompositionFont {
                face_name: "bad\0font".to_string(),
                ..valid.clone()
            },
            ImeCompositionFont {
                face_name: "字".repeat(32),
                ..valid.clone()
            },
            ImeCompositionFont {
                weight: -1,
                ..valid.clone()
            },
            ImeCompositionFont {
                weight: 1001,
                ..valid.clone()
            },
        ] {
            assert_eq!(
                validate_ime_composition_font(&bad).unwrap_err().kind(),
                &ErrorKind::InvalidInput
            );
        }
        assert_eq!(
            set_ime_composition_font(WindowHandle::from_raw(0), &valid)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        for error in [
            ime_result_string(WindowHandle::from_raw(0)).unwrap_err(),
            convert_ime_composition(WindowHandle::from_raw(0)).unwrap_err(),
            revert_ime_composition(WindowHandle::from_raw(0)).unwrap_err(),
            ime_is_open(WindowHandle::from_raw(0)).unwrap_err(),
            set_ime_open_status(WindowHandle::from_raw(0), true).unwrap_err(),
            ime_composition_font(WindowHandle::from_raw(0)).unwrap_err(),
            ime_candidate_list(WindowHandle::from_raw(0), 0).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        assert_eq!(
            set_ime_caret_position(WindowHandle::from_raw(1), 0, 0, 16)
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            set_ime_composition_window(WindowHandle::from_raw(1), 0, 0)
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            set_ime_caret_from_bounds(WindowHandle::from_raw(1), 0.0, 0.0, 16.0, 1.0)
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            complete_ime_composition(WindowHandle::from_raw(1))
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            cancel_ime_composition(WindowHandle::from_raw(1))
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            ime_composition_string(WindowHandle::from_raw(1))
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        let font = ImeCompositionFont {
            face_name: "Segoe UI".to_string(),
            height: -16,
            weight: 400,
            italic: false,
        };
        for error in [
            set_ime_composition_font(WindowHandle::from_raw(1), &font).unwrap_err(),
            ime_composition_font(WindowHandle::from_raw(1)).unwrap_err(),
            ime_result_string(WindowHandle::from_raw(1)).unwrap_err(),
            convert_ime_composition(WindowHandle::from_raw(1)).unwrap_err(),
            revert_ime_composition(WindowHandle::from_raw(1)).unwrap_err(),
            ime_is_open(WindowHandle::from_raw(1)).unwrap_err(),
            set_ime_open_status(WindowHandle::from_raw(1), true).unwrap_err(),
            ime_candidate_list(WindowHandle::from_raw(1), 0).unwrap_err(),
        ] {
            assert_eq!(error.kind(), &ErrorKind::Unsupported);
        }
    }

    #[cfg(windows)]
    #[test]
    fn ime_helpers_report_unavailable_without_context() {
        let window = match crate::win::HiddenTestWindow::new() {
            Ok(window) => window,
            Err(_) => return,
        };
        // A hidden STATIC window has no input method context; accept either a
        // structured Unavailable/Win32 failure or success if the environment
        // attaches one.
        let font = ImeCompositionFont {
            face_name: "Segoe UI".to_string(),
            height: -16,
            weight: 400,
            italic: false,
        };
        for result in [
            set_ime_composition_window(window.handle(), 0, 0),
            set_ime_caret_from_bounds(window.handle(), 0.0, 0.0, 16.0, 1.0).map(|_| ()),
            complete_ime_composition(window.handle()),
            cancel_ime_composition(window.handle()),
            ime_composition_string(window.handle()).map(|_| ()),
            set_ime_composition_font(window.handle(), &font),
            ime_composition_font(window.handle()).map(|_| ()),
            ime_result_string(window.handle()).map(|_| ()),
            convert_ime_composition(window.handle()),
            revert_ime_composition(window.handle()),
            ime_is_open(window.handle()).map(|_| ()),
            set_ime_open_status(window.handle(), true),
            ime_candidate_list(window.handle(), 0).map(|_| ()),
        ] {
            if let Err(error) = result {
                assert!(matches!(
                    error.kind(),
                    ErrorKind::Unavailable | ErrorKind::Win32(_)
                ));
            }
        }
    }
}
