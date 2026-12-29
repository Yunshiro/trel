//! Taskbar progress integration through `ITaskbarList3`.
//!
//! [`TaskbarProgress`] initializes COM on the calling thread as needed,
//! creates the `TaskbarList` object, calls `HrInit`, and exposes state and
//! progress updates. Dropping it clears the indicator and balances COM
//! initialization when this type performed it.

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

/// Taskbar button progress state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum TaskbarState {
    /// Hide the progress indicator (`TBPF_NOPROGRESS`).
    NoProgress = 0,
    /// Indeterminate/marquee progress (`TBPF_INDETERMINATE`).
    Indeterminate = 1,
    /// Normal progress (`TBPF_NORMAL`).
    Normal = 2,
    /// Error/red progress (`TBPF_ERROR`).
    Error = 4,
    /// Paused/yellow progress (`TBPF_PAUSED`).
    Paused = 8,
}

impl TaskbarState {
    /// Returns `true` for states that display an indicator.
    pub const fn is_active(self) -> bool {
        !matches!(self, TaskbarState::NoProgress)
    }
}

fn validate_progress(total: u64) -> Result<(), PlatformError> {
    if total == 0 {
        return Err(PlatformError::invalid_input(
            "taskbar_progress",
            "total must be greater than zero",
        ));
    }
    Ok(())
}

/// A taskbar progress controller bound to one window.
#[derive(Debug)]
pub struct TaskbarProgress {
    #[cfg(windows)]
    inner: WinTaskbarProgress,
    #[cfg(not(windows))]
    _private: (),
}

#[cfg(windows)]
#[derive(Debug)]
struct WinTaskbarProgress {
    window: WindowHandle,
    list: Option<windows::Win32::UI::Shell::ITaskbarList3>,
    com_initialized: bool,
    state: std::cell::Cell<TaskbarState>,
}

#[cfg(windows)]
fn tbp_flag(state: TaskbarState) -> windows::Win32::UI::Shell::TBPFLAG {
    use windows::Win32::UI::Shell::{
        TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED,
    };
    match state {
        TaskbarState::NoProgress => TBPF_NOPROGRESS,
        TaskbarState::Indeterminate => TBPF_INDETERMINATE,
        TaskbarState::Normal => TBPF_NORMAL,
        TaskbarState::Error => TBPF_ERROR,
        TaskbarState::Paused => TBPF_PAUSED,
    }
}

impl TaskbarProgress {
    /// Creates a taskbar progress controller for `window`.
    pub fn new(window: WindowHandle) -> Result<Self, PlatformError> {
        validate_window("taskbar_progress", window)?;
        #[cfg(windows)]
        {
            use windows::Win32::System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            };
            use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
            const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

            let hr =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            let com_initialized = if hr.0 >= 0 {
                true
            } else if hr.0 == RPC_E_CHANGED_MODE {
                false
            } else {
                return Err(PlatformError::hresult("taskbar_progress", hr.0));
            };
            let list: ITaskbarList3 = match unsafe {
                CoCreateInstance(
                    &TaskbarList,
                    None::<&windows::core::IUnknown>,
                    CLSCTX_INPROC_SERVER,
                )
            } {
                Ok(list) => list,
                Err(error) => {
                    if com_initialized {
                        unsafe {
                            CoUninitialize();
                        }
                    }
                    return Err(crate::win::map_windows_error("taskbar_progress", error));
                }
            };
            if let Err(error) = unsafe { list.HrInit() } {
                drop(list);
                if com_initialized {
                    unsafe {
                        CoUninitialize();
                    }
                }
                return Err(crate::win::map_windows_error("taskbar_progress", error));
            }
            Ok(Self {
                inner: WinTaskbarProgress {
                    window,
                    list: Some(list),
                    com_initialized,
                    state: std::cell::Cell::new(TaskbarState::NoProgress),
                },
            })
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            Err(PlatformError::unsupported("taskbar_progress"))
        }
    }

    /// Sets only the taskbar progress state.
    pub fn set_state(&self, state: TaskbarState) -> Result<(), PlatformError> {
        #[cfg(windows)]
        {
            let list = self
                .inner
                .list
                .as_ref()
                .ok_or_else(|| PlatformError::unsupported("taskbar_progress"))?;
            let result = unsafe {
                list.SetProgressState(crate::win::win_hwnd(self.inner.window), tbp_flag(state))
            };
            result.map_err(|error| crate::win::map_windows_error("taskbar_progress", error))?;
            self.inner.state.set(state);
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = state;
            Err(PlatformError::unsupported("taskbar_progress"))
        }
    }

    /// Sets the taskbar progress fraction (`completed / total`).
    pub fn set_progress(&self, completed: u64, total: u64) -> Result<(), PlatformError> {
        validate_progress(total)?;
        #[cfg(windows)]
        {
            let list = self
                .inner
                .list
                .as_ref()
                .ok_or_else(|| PlatformError::unsupported("taskbar_progress"))?;
            let result = unsafe {
                list.SetProgressValue(crate::win::win_hwnd(self.inner.window), completed, total)
            };
            result.map_err(|error| crate::win::map_windows_error("taskbar_progress", error))
        }
        #[cfg(not(windows))]
        {
            let _ = completed;
            Err(PlatformError::unsupported("taskbar_progress"))
        }
    }

    /// Sets the state and, for determinate states, the progress fraction.
    pub fn set(
        &self,
        state: TaskbarState,
        completed: u64,
        total: u64,
    ) -> Result<(), PlatformError> {
        if matches!(
            state,
            TaskbarState::Normal | TaskbarState::Paused | TaskbarState::Error
        ) {
            validate_progress(total)?;
        }
        self.set_state(state)?;
        if matches!(
            state,
            TaskbarState::Normal | TaskbarState::Paused | TaskbarState::Error
        ) {
            self.set_progress(completed, total)?;
        }
        Ok(())
    }

    /// Hides the taskbar progress indicator.
    pub fn clear(&self) -> Result<(), PlatformError> {
        self.set_state(TaskbarState::NoProgress)
    }
}

#[cfg(windows)]
impl Drop for TaskbarProgress {
    fn drop(&mut self) {
        use windows::Win32::UI::Shell::TBPF_NOPROGRESS;
        if let Some(list) = self.inner.list.as_ref() {
            if self.inner.state.get().is_active() {
                let _ = unsafe {
                    list.SetProgressState(crate::win::win_hwnd(self.inner.window), TBPF_NOPROGRESS)
                };
            }
        }
        // Release the COM interface before uninitializing COM on this thread.
        drop(self.inner.list.take());
        if self.inner.com_initialized {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn state_activity_and_progress_validation() {
        assert!(!TaskbarState::NoProgress.is_active());
        assert!(TaskbarState::Indeterminate.is_active());
        assert!(TaskbarState::Normal.is_active());
        assert_eq!(TaskbarState::Error as i32, 4);
        assert_eq!(TaskbarState::Paused as i32, 8);
        assert_eq!(
            validate_progress(0).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        validate_progress(1).expect("positive total");
    }

    #[test]
    fn null_window_is_rejected() {
        let error = TaskbarProgress::new(WindowHandle::from_raw(0)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(not(windows))]
    #[test]
    fn new_reports_unsupported_off_windows() {
        let error = TaskbarProgress::new(WindowHandle::from_raw(1)).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[cfg(windows)]
    #[test]
    fn taskbar_smoke() {
        let window = crate::win::HiddenTestWindow::new().expect("hidden test window");
        let progress = TaskbarProgress::new(window.handle()).expect("taskbar list");
        let set_state = progress.set_state(TaskbarState::Indeterminate);
        if set_state.is_ok() {
            progress.clear().expect("clear taskbar state");
        }
        let error = progress.set_progress(0, 0).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
        drop(progress);
    }
}
