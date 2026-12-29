//! Dark title bar and DWM caption color helpers.
//!
//! These wrappers call `DwmSetWindowAttribute` with the Windows 10 20H1+
//! immersive dark mode attribute (falling back to the pre-20H1 attribute on
//! older builds) and the Windows 11 caption color attribute. They require DWM
//! composition to be active.

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

#[cfg(windows)]
const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;
#[cfg(windows)]
const DWMWA_COLOR_DEFAULT: u32 = 0xFFFF_FFFF;

/// An sRGB color used for DWM caption colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl Rgb {
    /// Creates an RGB color.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Converts to a Win32 `COLORREF` (`0x00BBGGRR`).
    pub const fn colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }
}

/// Enables or disables the immersive dark title bar for `window`.
pub fn set_dark_title_bar(window: WindowHandle, dark: bool) -> Result<(), PlatformError> {
    validate_window("dark_title_bar", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE,
        };
        let value: i32 = i32::from(dark);
        let size = std::mem::size_of::<i32>() as u32;
        let hwnd = crate::win::sys_hwnd(window);
        let mut hr = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&value as *const i32).cast(),
                size,
            )
        };
        if hr < 0 {
            hr = unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE_OLD,
                    (&value as *const i32).cast(),
                    size,
                )
            };
        }
        if hr < 0 {
            Err(PlatformError::hresult("dark_title_bar", hr))
        } else {
            Ok(())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = dark;
        Err(PlatformError::unsupported("dark_title_bar"))
    }
}

/// Sets the DWM caption color, or restores the system default with `None`.
pub fn set_caption_color(window: WindowHandle, color: Option<Rgb>) -> Result<(), PlatformError> {
    validate_window("caption_color", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR};
        let value = color.map_or(DWMWA_COLOR_DEFAULT, Rgb::colorref);
        let hr = unsafe {
            DwmSetWindowAttribute(
                crate::win::sys_hwnd(window),
                DWMWA_CAPTION_COLOR as u32,
                (&value as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        if hr < 0 {
            Err(PlatformError::hresult("caption_color", hr))
        } else {
            Ok(())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = color;
        Err(PlatformError::unsupported("caption_color"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn rgb_converts_to_colorref() {
        assert_eq!(Rgb::new(0x12, 0x34, 0x56).colorref(), 0x0056_3412);
        assert_eq!(Rgb::new(0, 0, 0).colorref(), 0);
        assert_eq!(Rgb::new(255, 255, 255).colorref(), 0x00FF_FFFF);
    }

    #[test]
    fn null_window_is_rejected() {
        let null = WindowHandle::from_raw(0);
        assert_eq!(
            set_dark_title_bar(null, true).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            set_caption_color(null, Some(Rgb::new(1, 2, 3)))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn helpers_report_unsupported_off_windows() {
        let handle = WindowHandle::from_raw(1);
        assert_eq!(
            set_dark_title_bar(handle, true).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            set_caption_color(handle, None).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
    }
}
