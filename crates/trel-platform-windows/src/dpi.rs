//! DPI awareness and scaling helpers.
//!
//! `enable_dpi_awareness` wraps `SetProcessDpiAwarenessContext` and should be
//! called before any window is created. `window_dpi`/`system_dpi` expose the
//! effective DPI values for layout decisions.

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

/// Process DPI awareness mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DpiAwareness {
    /// System-unaware (`DPI_AWARENESS_CONTEXT_UNAWARE`).
    Unaware,
    /// GDI-scaled unaware (`DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED`).
    UnawareGdiScaled,
    /// System DPI aware (`DPI_AWARENESS_CONTEXT_SYSTEM_AWARE`).
    SystemAware,
    /// Per-monitor v1 aware (`DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE`).
    PerMonitorAware,
    /// Per-monitor v2 aware (`DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`).
    PerMonitorAwareV2,
}

/// Sets the process DPI awareness context.
///
/// Windows requires this call before creating windows and only allows one
/// successful process-wide setting per process; a second call returns
/// `ERROR_ACCESS_DENIED`.
pub fn enable_dpi_awareness(awareness: DpiAwareness) -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE,
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
            DPI_AWARENESS_CONTEXT_UNAWARE, DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED,
        };
        let context = match awareness {
            DpiAwareness::Unaware => DPI_AWARENESS_CONTEXT_UNAWARE,
            DpiAwareness::UnawareGdiScaled => DPI_AWARENESS_CONTEXT_UNAWARE_GDISCALED,
            DpiAwareness::SystemAware => DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
            DpiAwareness::PerMonitorAware => DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE,
            DpiAwareness::PerMonitorAwareV2 => DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        crate::win::check_bool("dpi_awareness", unsafe {
            SetProcessDpiAwarenessContext(context)
        })
    }
    #[cfg(not(windows))]
    {
        let _ = awareness;
        Err(PlatformError::unsupported("dpi_awareness"))
    }
}

/// Convenience wrapper for per-monitor v2 awareness.
pub fn enable_per_monitor_dpi_awareness_v2() -> Result<(), PlatformError> {
    enable_dpi_awareness(DpiAwareness::PerMonitorAwareV2)
}

/// Returns the DPI of a window (96 = 100% scaling).
pub fn window_dpi(window: WindowHandle) -> Result<u32, PlatformError> {
    validate_window("window_dpi", window)?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
        let dpi = unsafe { GetDpiForWindow(crate::win::sys_hwnd(window)) };
        if dpi == 0 {
            let code = crate::win::last_error();
            if code != 0 {
                Err(PlatformError::win32("window_dpi", code))
            } else {
                Err(PlatformError::invalid_input(
                    "window_dpi",
                    "window handle is not valid for DPI lookup",
                ))
            }
        } else {
            Ok(dpi)
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Err(PlatformError::unsupported("window_dpi"))
    }
}

/// Returns the system DPI (96 = 100% scaling).
pub fn system_dpi() -> Result<u32, PlatformError> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
        let dpi = unsafe { GetDpiForSystem() };
        if dpi == 0 {
            let code = crate::win::last_error();
            if code != 0 {
                Err(PlatformError::win32("system_dpi", code))
            } else {
                Err(PlatformError::new(
                    crate::error::ErrorKind::Unavailable,
                    "system_dpi",
                    "GetDpiForSystem failed without a Win32 error code",
                ))
            }
        } else {
            Ok(dpi)
        }
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("system_dpi"))
    }
}

/// Converts a DPI value to a scale factor (`96 -> 1.0`).
pub fn scale_factor(dpi: u32) -> f64 {
    f64::from(dpi) / 96.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn scale_factor_is_linear() {
        assert_eq!(scale_factor(96), 1.0);
        assert_eq!(scale_factor(120), 1.25);
        assert_eq!(scale_factor(144), 1.5);
    }

    #[test]
    fn window_dpi_rejects_null_handle() {
        let error = window_dpi(WindowHandle::from_raw(0)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(not(windows))]
    #[test]
    fn dpi_calls_report_unsupported_off_windows() {
        assert_eq!(
            enable_dpi_awareness(DpiAwareness::PerMonitorAwareV2)
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(system_dpi().unwrap_err().kind(), &ErrorKind::Unsupported);
        assert_eq!(
            window_dpi(WindowHandle::from_raw(1)).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(windows)]
    #[test]
    fn window_and_system_dpi_smoke() {
        let window = crate::win::HiddenTestWindow::new().expect("hidden test window");
        let dpi = window_dpi(window.handle()).expect("window dpi");
        assert!((48..=960).contains(&dpi), "unexpected DPI {dpi}");
        let system = system_dpi().expect("system dpi");
        assert!(
            (48..=960).contains(&system),
            "unexpected system DPI {system}"
        );
    }
}
