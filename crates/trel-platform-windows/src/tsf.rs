//! Minimal Text Services Framework (TSF) thread/document probe.
//!
//! TSF's full text service (`ITfTextInputProcessor` / `ITfThreadMgrEventSink`
//! advising, edit sessions and candidate UI) remains host-owned and is out of
//! scope for this crate. [`TsfSession`] provides the practical host-side hooks
//! that can be used without implementing a text service: it creates the TSF
//! thread manager (`CLSID_TF_ThreadMgr`), activates it for the calling thread
//! (returning the TSF client id), and queries the focused document manager /
//! context (`ITfDocumentMgr` -> `ITfContext` -> active `ITfContextView` HWND).
//! This lets a host detect whether a TSF IME owns the focused document and
//! which window it is attached to before falling back to IMM32 helpers in
//! [`crate::ime`].
//!
//! On non-Windows targets [`TsfSession::activate`] returns
//! [`crate::ErrorKind::Unsupported`].

use crate::error::PlatformError;

/// Information about the currently focused TSF document manager.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TsfDocumentInfo {
    /// Whether `ITfDocumentMgr::GetBase` returned a base context.
    pub has_base_context: bool,
    /// Whether `ITfDocumentMgr::GetTop` returned a top context.
    pub has_top_context: bool,
    /// `HWND` from the focused context's active view (`ITfContextView::GetWnd`).
    pub active_view_hwnd: Option<isize>,
    /// `TS_STATUS::dwDynamicFlags` of the focused context.
    pub status_dynamic_flags: u32,
    /// `TS_STATUS::dwStaticFlags` of the focused context.
    pub status_static_flags: u32,
}

/// Active TSF thread manager guard for the calling thread.
pub struct TsfSession {
    #[cfg(windows)]
    thread_mgr: Option<windows::Win32::UI::TextServices::ITfThreadMgr>,
    #[cfg(windows)]
    client_id: u32,
    #[cfg(windows)]
    com_initialized: bool,
    #[cfg(not(windows))]
    _private: (),
}

impl TsfSession {
    /// Initializes COM (STA if needed), creates `CLSID_TF_ThreadMgr` and calls
    /// `ITfThreadMgr::Activate`.
    ///
    /// Dropping the session deactivates the thread manager, releases COM
    /// interfaces first and then balances `CoUninitialize` when this session
    /// performed COM initialization.
    pub fn activate() -> Result<Self, PlatformError> {
        #[cfg(windows)]
        {
            use windows::Win32::System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            };
            use windows::Win32::UI::TextServices::{CLSID_TF_ThreadMgr, ITfThreadMgr};
            const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

            let hr =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            let com_initialized = if hr.0 >= 0 {
                true
            } else if hr.0 == RPC_E_CHANGED_MODE {
                false
            } else {
                return Err(PlatformError::hresult("tsf_session", hr.0));
            };
            let thread_mgr: ITfThreadMgr = match unsafe {
                CoCreateInstance(
                    &CLSID_TF_ThreadMgr,
                    None::<&windows::core::IUnknown>,
                    CLSCTX_INPROC_SERVER,
                )
            } {
                Ok(manager) => manager,
                Err(error) => {
                    if com_initialized {
                        unsafe {
                            CoUninitialize();
                        }
                    }
                    return Err(crate::win::map_windows_error("tsf_session", error));
                }
            };
            let client_id = match unsafe { thread_mgr.Activate() } {
                Ok(client_id) => client_id,
                Err(error) => {
                    drop(thread_mgr);
                    if com_initialized {
                        unsafe {
                            CoUninitialize();
                        }
                    }
                    return Err(crate::win::map_windows_error("tsf_session", error));
                }
            };
            Ok(Self {
                thread_mgr: Some(thread_mgr),
                client_id,
                com_initialized,
            })
        }
        #[cfg(not(windows))]
        {
            Err(PlatformError::unsupported("tsf_session"))
        }
    }

    /// TSF client id returned by `ITfThreadMgr::Activate`.
    pub fn client_id(&self) -> u32 {
        #[cfg(windows)]
        {
            self.client_id
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    /// Whether TSF reports the calling thread as focused.
    pub fn thread_has_focus(&self) -> Result<bool, PlatformError> {
        #[cfg(windows)]
        {
            let manager = self
                .thread_mgr
                .as_ref()
                .ok_or_else(|| PlatformError::unsupported("tsf_session"))?;
            let focused = unsafe { manager.IsThreadFocus() }
                .map_err(|error| crate::win::map_windows_error("tsf_focus", error))?;
            Ok(focused.as_bool())
        }
        #[cfg(not(windows))]
        {
            Err(PlatformError::unsupported("tsf_focus"))
        }
    }

    /// Queries the focused TSF document/context and active context view HWND.
    ///
    /// Returns `Ok(None)` when TSF reports no focused document manager for this
    /// thread (normal when no TSF-aware control has focus).
    pub fn focused_document(&self) -> Result<Option<TsfDocumentInfo>, PlatformError> {
        #[cfg(windows)]
        {
            let manager = self
                .thread_mgr
                .as_ref()
                .ok_or_else(|| PlatformError::unsupported("tsf_session"))?;
            let document = match unsafe { manager.GetFocus() } {
                Ok(document) => document,
                Err(_) => return Ok(None),
            };
            let mut info = TsfDocumentInfo::default();
            let base = unsafe { document.GetBase() }.ok();
            let top = unsafe { document.GetTop() }.ok();
            info.has_base_context = base.is_some();
            info.has_top_context = top.is_some();
            if let Some(context) = top.as_ref().or(base.as_ref()) {
                if let Ok(status) = unsafe { context.GetStatus() } {
                    info.status_dynamic_flags = status.dwDynamicFlags;
                    info.status_static_flags = status.dwStaticFlags;
                }
                if let Ok(view) = unsafe { context.GetActiveView() } {
                    if let Ok(hwnd) = unsafe { view.GetWnd() } {
                        let raw = hwnd.0 as isize;
                        if raw != 0 {
                            info.active_view_hwnd = Some(raw);
                        }
                    }
                }
            }
            Ok(Some(info))
        }
        #[cfg(not(windows))]
        {
            Err(PlatformError::unsupported("tsf_focus"))
        }
    }
}

impl Drop for TsfSession {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::System::Com::CoUninitialize;
            if let Some(manager) = self.thread_mgr.take() {
                let _ = unsafe { manager.Deactivate() };
                drop(manager);
            }
            if self.com_initialized {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }
}

impl std::fmt::Debug for TsfSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TsfSession").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        assert_eq!(
            TsfSession::activate().unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(windows)]
    #[test]
    fn tsf_session_smoke() {
        let session = match TsfSession::activate() {
            Ok(session) => session,
            Err(error) => {
                // Service/non-desktop sessions may reject TSF thread manager
                // creation with a structured COM/Win32 error.
                assert!(matches!(
                    error.kind(),
                    ErrorKind::HResult(_) | ErrorKind::Win32(_) | ErrorKind::Unavailable
                ));
                eprintln!("skipped TSF session test on this session: {error}");
                return;
            }
        };
        let _ = session.client_id();
        if let Err(error) = session.thread_has_focus() {
            assert!(matches!(
                error.kind(),
                ErrorKind::HResult(_) | ErrorKind::Win32(_) | ErrorKind::Unavailable
            ));
        }
        if let Err(error) = session.focused_document() {
            assert!(matches!(
                error.kind(),
                ErrorKind::HResult(_) | ErrorKind::Win32(_) | ErrorKind::Unavailable
            ));
        }
    }
}
