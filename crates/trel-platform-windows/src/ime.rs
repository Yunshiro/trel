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
//! These are low-level IMM32 hooks only: full composition editing, TSF text
//! services/TSF-aware IMEs and candidate UI rendering remain the host's
//! responsibility.

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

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

/// Reads the current IMM32 composition string (`GCS_COMPSTR`).
///
/// Returns an empty string when there is no active composition string, or an
/// error when the window has no IME context or the query fails. TSF-aware
/// hosts should read composition state from their TSF text service instead.
pub fn ime_composition_string(window: WindowHandle) -> Result<String, PlatformError> {
    validate_window("ime_composition_string", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::Ime::{ImmGetCompositionStringW, GCS_COMPSTR};

        with_ime_context("ime_composition_string", window, |himc| {
            let bytes =
                unsafe { ImmGetCompositionStringW(himc, GCS_COMPSTR, std::ptr::null_mut(), 0) };
            if bytes < 0 {
                return Err(PlatformError::win32(
                    "ime_composition_string",
                    crate::win::last_error(),
                ));
            }
            if bytes == 0 {
                return Ok(String::new());
            }
            let max_units = (bytes as usize).div_ceil(2);
            let mut buffer = vec![0u16; max_units];
            let copied = unsafe {
                ImmGetCompositionStringW(
                    himc,
                    GCS_COMPSTR,
                    buffer.as_mut_ptr() as *mut core::ffi::c_void,
                    (buffer.len() * 2) as u32,
                )
            };
            if copied < 0 {
                return Err(PlatformError::win32(
                    "ime_composition_string",
                    crate::win::last_error(),
                ));
            }
            buffer.truncate((copied as usize) / 2);
            Ok(String::from_utf16_lossy(&buffer))
        })
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("ime_composition_string"))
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
        for result in [
            set_ime_composition_window(window.handle(), 0, 0),
            set_ime_caret_from_bounds(window.handle(), 0.0, 0.0, 16.0, 1.0).map(|_| ()),
            complete_ime_composition(window.handle()),
            cancel_ime_composition(window.handle()),
            ime_composition_string(window.handle()).map(|_| ()),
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
