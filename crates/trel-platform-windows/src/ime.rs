//! IME composition and candidate window positioning helpers.
//!
//! `set_ime_caret_position` positions both the composition window (at the
//! caret in client coordinates) and the candidate window (excluding the caret
//! line using screen coordinates). Call it whenever the caret moves while a
//! composition is active. It is a low-level IMM32 helper; full composition
//! event handling and TSF integration remain the host's responsibility.

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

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
            ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow,
            CANDIDATEFORM, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM,
        };

        let hwnd = crate::win::sys_hwnd(window);
        let himc = unsafe { ImmGetContext(hwnd) };
        if himc.is_null() {
            return Err(PlatformError::new(
                crate::error::ErrorKind::Unavailable,
                "ime_position",
                "no input method context is available for the window",
            ));
        }

        let composition = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: POINT {
                x: client_x,
                y: client_y,
            },
            rcArea: RECT::default(),
        };
        let composition_ok = unsafe { ImmSetCompositionWindow(himc, &composition) };
        if composition_ok == 0 {
            let code = crate::win::last_error();
            unsafe {
                ImmReleaseContext(hwnd, himc);
            }
            return Err(PlatformError::win32("ime_composition", code));
        }

        let mut screen = POINT {
            x: client_x,
            y: client_y,
        };
        let converted = unsafe { ClientToScreen(hwnd, &mut screen) };
        if converted == 0 {
            let code = crate::win::last_error();
            unsafe {
                ImmReleaseContext(hwnd, himc);
            }
            return Err(PlatformError::win32("ime_position", code));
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
        let candidate_ok = unsafe { ImmSetCandidateWindow(himc, &candidate) };
        let candidate_error = if candidate_ok == 0 {
            Some(crate::win::last_error())
        } else {
            None
        };
        unsafe {
            ImmReleaseContext(hwnd, himc);
        }
        if let Some(code) = candidate_error {
            return Err(PlatformError::win32("ime_candidate", code));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (client_x, client_y, line_height);
        Err(PlatformError::unsupported("ime_position"))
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
    }
}
