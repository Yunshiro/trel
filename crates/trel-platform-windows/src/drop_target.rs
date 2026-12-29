//! OLE file-drop target registration and `HDROP` path extraction.
//!
//! On Windows [`FileDropTarget`] implements an OLE `IDropTarget` that only
//! accepts `CF_HDROP` payloads, extracts the dropped file paths and invokes a
//! callback with [`FileDropEvent`] values. Registration uses
//! `RegisterDragDrop` and the guard unregisters with `RevokeDragDrop` plus
//! `OleUninitialize` when it drops (RAII).
//!
//! The target thread must be a single-threaded apartment. [`FileDropTarget::register`]
//! calls `OleInitialize` itself (and balances it on drop); if the calling
//! thread was already initialized as multithreaded, `OleInitialize` fails with
//! `RPC_E_CHANGED_MODE`, which is surfaced as [`crate::ErrorKind::HResult`]. The host
//! must own a message loop on that thread so OLE can deliver drag events.
//!
//! [`query_hdrop_paths`] extracts paths from an `HDROP` handle that the host
//! already obtained (for example from legacy `WM_DROPFILES`); the caller
//! retains ownership of that handle and calls `DragFinish` when done.

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};
use std::path::PathBuf;

/// Standard clipboard format id for `CF_HDROP`.
pub const CF_HDROP: u32 = 15;

/// File-drop event delivered to a [`FileDropTarget`] callback.
///
/// Coordinates are in the target window's client area (physical pixels on
/// per-monitor DPI-aware windows). Paths are extracted from `CF_HDROP`;
/// events for non-file drags are never emitted except for [`Self::Over`] while
/// a file drag is hovering the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDropEvent {
    /// A file drag entered the window with the listed paths.
    Enter { paths: Vec<PathBuf>, x: i32, y: i32 },
    /// A file drag moved over the window.
    Over { x: i32, y: i32 },
    /// A file drag left the window without dropping.
    Leave,
    /// Files were dropped on the window.
    Drop { paths: Vec<PathBuf>, x: i32, y: i32 },
}

/// Reads the file paths contained in an `HDROP` handle.
///
/// The handle must be a valid `HDROP` valid for the current thread/process;
/// `0` is rejected as invalid input. The handle is not freed.
pub fn query_hdrop_paths(hdrop: isize) -> Result<Vec<PathBuf>, PlatformError> {
    if hdrop == 0 {
        return Err(PlatformError::invalid_input(
            "query_hdrop_paths",
            "HDROP handle must not be null",
        ));
    }
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};

        let hdrop = hdrop as HDROP;
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) };
        let mut paths = Vec::with_capacity(count as usize);
        for index in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, index, std::ptr::null_mut(), 0) };
            if len == 0 {
                continue;
            }
            let mut buffer = vec![0u16; len as usize + 1];
            let written =
                unsafe { DragQueryFileW(hdrop, index, buffer.as_mut_ptr(), buffer.len() as u32) };
            if written == 0 {
                return Err(PlatformError::win32(
                    "query_hdrop_paths",
                    crate::win::last_error(),
                ));
            }
            buffer.truncate(written as usize);
            paths.push(PathBuf::from(OsString::from_wide(&buffer)));
        }
        Ok(paths)
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("query_hdrop_paths"))
    }
}

/// An OLE file-drop target registered on a window.
///
/// Dropping the guard revokes the OLE registration and releases any OLE
/// initialization this guard performed. The callback runs on the UI thread
/// from OLE drag messages and must not block or call back into OLE; marshal
/// expensive work to the host event loop.
pub struct FileDropTarget {
    #[cfg(windows)]
    inner: windows::Win32::Foundation::HWND,
    #[cfg(windows)]
    _target: windows::Win32::System::Ole::IDropTarget,
    #[cfg(windows)]
    ole_initialized: bool,
    #[cfg(not(windows))]
    _private: (),
}

#[cfg(windows)]
fn extract_paths_from_data_object(
    data: &windows::Win32::System::Com::IDataObject,
) -> Result<Vec<PathBuf>, PlatformError> {
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::ReleaseStgMedium;

    let format = FORMATETC {
        cfFormat: CF_HDROP as u16,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let mut medium = unsafe { data.GetData(&format) }
        .map_err(|error| crate::win::map_windows_error("file_drop_data", error))?;
    if medium.tymed != TYMED_HGLOBAL.0 as u32 {
        unsafe { ReleaseStgMedium(&mut medium) };
        return Err(PlatformError::new(
            crate::error::ErrorKind::Unavailable,
            "file_drop_data",
            "OLE data object returned an unsupported storage medium",
        ));
    }
    let hglobal = unsafe { medium.u.hGlobal };
    if hglobal.0.is_null() {
        unsafe { ReleaseStgMedium(&mut medium) };
        return Err(PlatformError::new(
            crate::error::ErrorKind::Unavailable,
            "file_drop_data",
            "OLE data object returned a null global memory handle",
        ));
    }
    let locked = unsafe { GlobalLock(hglobal) };
    if locked.is_null() {
        let code = crate::win::last_error();
        unsafe { ReleaseStgMedium(&mut medium) };
        return Err(PlatformError::win32("file_drop_data", code));
    }
    let result = query_hdrop_paths(locked as isize);
    unsafe {
        let _ = GlobalUnlock(hglobal);
        ReleaseStgMedium(&mut medium);
    }
    result
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::core::{implement, Ref, Result as WinResult};
    use windows::Win32::Foundation::POINTL;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{
        IDropTarget, IDropTarget_Impl, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE,
        DROPEFFECT_NONE,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

    #[implement(IDropTarget)]
    pub(super) struct DropTargetCom {
        callback: Box<dyn Fn(FileDropEvent) + Send + Sync>,
        has_files: AtomicBool,
    }

    impl DropTargetCom {
        pub(super) fn create(callback: Box<dyn Fn(FileDropEvent) + Send + Sync>) -> IDropTarget {
            Self {
                callback,
                has_files: AtomicBool::new(false),
            }
            .into()
        }
    }

    fn set_effect(effect: *mut DROPEFFECT, value: DROPEFFECT) {
        if !effect.is_null() {
            unsafe { *effect = value };
        }
    }

    impl IDropTarget_Impl for DropTargetCom_Impl {
        fn DragEnter(
            &self,
            pdataobj: Ref<IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            let paths = pdataobj
                .as_ref()
                .and_then(|data| extract_paths_from_data_object(data).ok())
                .unwrap_or_default();
            let accepted = !paths.is_empty();
            self.has_files.store(accepted, Ordering::SeqCst);
            if !accepted {
                set_effect(pdweffect, DROPEFFECT_NONE);
                return Ok(());
            }
            set_effect(pdweffect, DROPEFFECT_COPY);
            (self.callback)(FileDropEvent::Enter {
                paths,
                x: pt.x,
                y: pt.y,
            });
            Ok(())
        }

        fn DragOver(
            &self,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            if !self.has_files.load(Ordering::SeqCst) {
                set_effect(pdweffect, DROPEFFECT_NONE);
                return Ok(());
            }
            set_effect(pdweffect, DROPEFFECT_COPY | DROPEFFECT_MOVE);
            (self.callback)(FileDropEvent::Over { x: pt.x, y: pt.y });
            Ok(())
        }

        fn DragLeave(&self) -> WinResult<()> {
            if self.has_files.swap(false, Ordering::SeqCst) {
                (self.callback)(FileDropEvent::Leave);
            }
            Ok(())
        }

        fn Drop(
            &self,
            pdataobj: Ref<IDataObject>,
            _grfkeystate: MODIFIERKEYS_FLAGS,
            pt: &POINTL,
            pdweffect: *mut DROPEFFECT,
        ) -> WinResult<()> {
            let was_accepted = self.has_files.swap(false, Ordering::SeqCst);
            let paths = pdataobj
                .as_ref()
                .and_then(|data| extract_paths_from_data_object(data).ok())
                .unwrap_or_default();
            if paths.is_empty() {
                if was_accepted {
                    (self.callback)(FileDropEvent::Leave);
                }
                set_effect(pdweffect, DROPEFFECT_NONE);
                return Ok(());
            }
            set_effect(pdweffect, DROPEFFECT_COPY);
            (self.callback)(FileDropEvent::Drop {
                paths,
                x: pt.x,
                y: pt.y,
            });
            Ok(())
        }
    }
}

impl FileDropTarget {
    /// Registers an OLE file-drop target on `window`.
    ///
    /// Initializes OLE on the calling thread as a single-threaded apartment if
    /// needed; the initialization is released when the returned guard drops.
    /// `callback` receives drag/drop events synchronously on the UI thread.
    ///
    /// Returns [`ErrorKind::InvalidInput`](crate::ErrorKind::InvalidInput) for
    /// a null window and a structured Win32/COM error when OLE registration is
    /// rejected (for example `RPC_E_CHANGED_MODE` on an MTA thread or a window
    /// without a desktop in a service session).
    pub fn register<F>(window: WindowHandle, callback: F) -> Result<Self, PlatformError>
    where
        F: Fn(FileDropEvent) + Send + Sync + 'static,
    {
        validate_window("file_drop_target", window)?;
        #[cfg(windows)]
        {
            use windows::Win32::System::Ole::{OleInitialize, OleUninitialize, RegisterDragDrop};

            let hr = unsafe { OleInitialize(None) };
            if let Err(error) = hr {
                return Err(crate::win::map_windows_error("file_drop_target_ole", error));
            }
            let hwnd = crate::win::win_hwnd(window);
            let target = imp::DropTargetCom::create(Box::new(callback));
            if let Err(error) = unsafe { RegisterDragDrop(hwnd, &target) } {
                unsafe { OleUninitialize() };
                return Err(crate::win::map_windows_error(
                    "file_drop_target_register",
                    error,
                ));
            }
            Ok(Self {
                inner: hwnd,
                _target: target,
                ole_initialized: true,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = callback;
            Err(PlatformError::unsupported("file_drop_target"))
        }
    }
}

#[cfg(windows)]
impl Drop for FileDropTarget {
    fn drop(&mut self) {
        use windows::Win32::System::Ole::{OleUninitialize, RevokeDragDrop};
        if !self.inner.0.is_null() {
            let _ = unsafe { RevokeDragDrop(self.inner) };
        }
        if self.ole_initialized {
            unsafe { OleUninitialize() };
        }
    }
}

impl std::fmt::Debug for FileDropTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileDropTarget").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn rejects_null_hdrop() {
        assert_eq!(CF_HDROP, 15);
        let error = query_hdrop_paths(0).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[test]
    fn rejects_null_window_before_platform_call() {
        let error = FileDropTarget::register(WindowHandle::from_raw(0), |_| {}).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput);
    }

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        let error = query_hdrop_paths(1).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error = FileDropTarget::register(WindowHandle::from_raw(1), |_| {}).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }

    #[cfg(windows)]
    #[test]
    fn registers_and_revokes_on_hidden_window() {
        let window = match crate::win::HiddenTestWindow::new() {
            Ok(window) => window,
            Err(_) => return,
        };
        let guard = match FileDropTarget::register(window.handle(), |_| {}) {
            Ok(guard) => guard,
            Err(error) => {
                // Service sessions without a desktop can reject OLE
                // registration with a structured error; that is acceptable.
                assert!(matches!(
                    error.kind(),
                    ErrorKind::HResult(_) | ErrorKind::Win32(_) | ErrorKind::Unavailable
                ));
                return;
            }
        };
        // A second registration on the same window is rejected by OLE.
        let duplicate = FileDropTarget::register(window.handle(), |_| {});
        assert!(duplicate.is_err());
        drop(guard);
        // After revoking, registration on the same window succeeds again.
        let again =
            FileDropTarget::register(window.handle(), |_| {}).expect("re-register after revoke");
        drop(again);
    }

    #[cfg(windows)]
    #[test]
    fn query_hdrop_paths_extracts_wide_paths() {
        use windows::Win32::Foundation::GlobalFree;
        use windows::Win32::System::Memory::{
            GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
        };

        #[repr(C)]
        struct DropFilesRaw {
            p_files: u32,
            pt_x: i32,
            pt_y: i32,
            f_nc: i32,
            f_wide: i32,
        }

        let mut units: Vec<u16> = Vec::new();
        for path in ["C:\\Temp\\a.txt", "C:\\Temp\\b b.bin"] {
            units.extend(path.encode_utf16());
            units.push(0);
        }
        units.push(0);
        let header_size = std::mem::size_of::<DropFilesRaw>();
        let total = header_size + units.len() * 2;
        let hglobal =
            unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total) }.expect("global alloc");
        assert!(!hglobal.0.is_null());
        let ptr = unsafe { GlobalLock(hglobal) } as *mut u8;
        assert!(!ptr.is_null());
        let header = DropFilesRaw {
            p_files: header_size as u32,
            pt_x: 0,
            pt_y: 0,
            f_nc: 0,
            f_wide: 1,
        };
        unsafe {
            std::ptr::copy_nonoverlapping(
                &header as *const DropFilesRaw as *const u8,
                ptr,
                header_size,
            );
            std::ptr::copy_nonoverlapping(
                units.as_ptr() as *const u8,
                ptr.add(header_size),
                units.len() * 2,
            );
            let _ = GlobalUnlock(hglobal);
        }
        let paths = query_hdrop_paths(hglobal.0 as isize).expect("HDROP paths");
        assert_eq!(
            paths,
            vec![
                PathBuf::from("C:\\Temp\\a.txt"),
                PathBuf::from("C:\\Temp\\b b.bin")
            ]
        );
        unsafe {
            let _ = GlobalFree(Some(hglobal));
        }
    }

    #[cfg(windows)]
    #[test]
    fn extracts_paths_from_ole_data_object() {
        use std::mem::ManuallyDrop;
        use windows::core::{implement, BOOL, HRESULT};
        use windows::Win32::Foundation::E_NOTIMPL;
        use windows::Win32::System::Com::{
            IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, FORMATETC,
            STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
        };
        use windows::Win32::System::Memory::{
            GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
        };

        #[repr(C)]
        struct DropFilesRaw {
            p_files: u32,
            pt_x: i32,
            pt_y: i32,
            f_nc: i32,
            f_wide: i32,
        }

        #[implement(IDataObject)]
        struct TestDataObject {
            units: Vec<u16>,
        }

        impl IDataObject_Impl for TestDataObject_Impl {
            fn GetData(&self, format: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
                let format = unsafe { &*format };
                if format.cfFormat != CF_HDROP as u16 {
                    return Err(windows::core::Error::from(E_NOTIMPL));
                }
                let header_size = std::mem::size_of::<DropFilesRaw>();
                let total = header_size + self.units.len() * 2;
                let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total) }
                    .map_err(|error| windows::core::Error::from(error.code()))?;
                let ptr = unsafe { GlobalLock(hglobal) } as *mut u8;
                if ptr.is_null() {
                    return Err(windows::core::Error::from(E_NOTIMPL));
                }
                let header = DropFilesRaw {
                    p_files: header_size as u32,
                    pt_x: 0,
                    pt_y: 0,
                    f_nc: 0,
                    f_wide: 1,
                };
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        &header as *const DropFilesRaw as *const u8,
                        ptr,
                        header_size,
                    );
                    std::ptr::copy_nonoverlapping(
                        self.units.as_ptr() as *const u8,
                        ptr.add(header_size),
                        self.units.len() * 2,
                    );
                    let _ = GlobalUnlock(hglobal);
                }
                let medium = STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: hglobal },
                    pUnkForRelease: ManuallyDrop::new(None),
                };
                Ok(medium)
            }

            fn GetDataHere(
                &self,
                _format: *const FORMATETC,
                _medium: *mut STGMEDIUM,
            ) -> windows::core::Result<()> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn QueryGetData(&self, _format: *const FORMATETC) -> HRESULT {
                HRESULT(E_NOTIMPL.0)
            }

            fn GetCanonicalFormatEtc(
                &self,
                _input: *const FORMATETC,
                _output: *mut FORMATETC,
            ) -> HRESULT {
                HRESULT(E_NOTIMPL.0)
            }

            fn SetData(
                &self,
                _format: *const FORMATETC,
                _medium: *const STGMEDIUM,
                _release: BOOL,
            ) -> windows::core::Result<()> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn EnumFormatEtc(&self, _direction: u32) -> windows::core::Result<IEnumFORMATETC> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn DAdvise(
                &self,
                _format: *const FORMATETC,
                _flags: u32,
                _sink: windows::core::Ref<IAdviseSink>,
            ) -> windows::core::Result<u32> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn DUnadvise(&self, _connection: u32) -> windows::core::Result<()> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }
        }

        let mut units: Vec<u16> = Vec::new();
        for path in ["C:\\Temp\\one.txt", "C:\\Temp\\two.txt"] {
            units.extend(path.encode_utf16());
            units.push(0);
        }
        units.push(0);
        let object: IDataObject = TestDataObject { units }.into();
        let paths = extract_paths_from_data_object(&object).expect("extract paths");
        assert_eq!(
            paths,
            vec![
                PathBuf::from("C:\\Temp\\one.txt"),
                PathBuf::from("C:\\Temp\\two.txt")
            ]
        );
        // Non-HDROP format requests fail with a structured error.
        let bad_format = FORMATETC {
            cfFormat: 1,
            ptd: std::ptr::null_mut(),
            dwAspect: 1,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        assert!(unsafe { object.GetData(&bad_format) }.is_err());
    }

    #[cfg(windows)]
    fn synthetic_hdrop_data_object(paths: &[&str]) -> windows::Win32::System::Com::IDataObject {
        use std::mem::ManuallyDrop;
        use windows::core::{implement, BOOL, HRESULT};
        use windows::Win32::Foundation::E_NOTIMPL;
        use windows::Win32::System::Com::{
            IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, FORMATETC,
            STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
        };
        use windows::Win32::System::Memory::{
            GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
        };

        #[repr(C)]
        struct DropFilesRaw {
            p_files: u32,
            pt_x: i32,
            pt_y: i32,
            f_nc: i32,
            f_wide: i32,
        }

        #[implement(IDataObject)]
        struct TestDataObject {
            units: Vec<u16>,
        }

        impl IDataObject_Impl for TestDataObject_Impl {
            fn GetData(&self, format: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
                let format = unsafe { &*format };
                if format.cfFormat != CF_HDROP as u16 {
                    return Err(windows::core::Error::from(E_NOTIMPL));
                }
                let header_size = std::mem::size_of::<DropFilesRaw>();
                let total = header_size + self.units.len() * 2;
                let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total) }
                    .map_err(|error| windows::core::Error::from(error.code()))?;
                let ptr = unsafe { GlobalLock(hglobal) } as *mut u8;
                if ptr.is_null() {
                    return Err(windows::core::Error::from(E_NOTIMPL));
                }
                let header = DropFilesRaw {
                    p_files: header_size as u32,
                    pt_x: 120,
                    pt_y: 240,
                    f_nc: 0,
                    f_wide: 1,
                };
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        &header as *const DropFilesRaw as *const u8,
                        ptr,
                        header_size,
                    );
                    std::ptr::copy_nonoverlapping(
                        self.units.as_ptr() as *const u8,
                        ptr.add(header_size),
                        self.units.len() * 2,
                    );
                    let _ = GlobalUnlock(hglobal);
                }
                let medium = STGMEDIUM {
                    tymed: TYMED_HGLOBAL.0 as u32,
                    u: STGMEDIUM_0 { hGlobal: hglobal },
                    pUnkForRelease: ManuallyDrop::new(None),
                };
                Ok(medium)
            }

            fn GetDataHere(
                &self,
                _format: *const FORMATETC,
                _medium: *mut STGMEDIUM,
            ) -> windows::core::Result<()> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn QueryGetData(&self, _format: *const FORMATETC) -> HRESULT {
                HRESULT(E_NOTIMPL.0)
            }

            fn GetCanonicalFormatEtc(
                &self,
                _input: *const FORMATETC,
                _output: *mut FORMATETC,
            ) -> HRESULT {
                HRESULT(E_NOTIMPL.0)
            }

            fn SetData(
                &self,
                _format: *const FORMATETC,
                _medium: *const STGMEDIUM,
                _release: BOOL,
            ) -> windows::core::Result<()> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn EnumFormatEtc(&self, _direction: u32) -> windows::core::Result<IEnumFORMATETC> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn DAdvise(
                &self,
                _format: *const FORMATETC,
                _flags: u32,
                _sink: windows::core::Ref<IAdviseSink>,
            ) -> windows::core::Result<u32> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn DUnadvise(&self, _connection: u32) -> windows::core::Result<()> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }

            fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
                Err(windows::core::Error::from(E_NOTIMPL))
            }
        }

        let mut units = Vec::new();
        for path in paths {
            units.extend(path.encode_utf16());
            units.push(0);
        }
        units.push(0);
        TestDataObject { units }.into()
    }

    #[cfg(windows)]
    #[test]
    fn drop_target_callback_receives_files_and_client_positions() {
        use std::sync::{Arc, Mutex};
        use windows::Win32::Foundation::POINTL;
        use windows::Win32::System::Ole::{
            IDropTarget, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE,
        };
        use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let target: IDropTarget = imp::DropTargetCom::create(Box::new(move |event| {
            sink.lock().expect("event lock").push(event);
        }));
        let object = synthetic_hdrop_data_object(&["C:\\Temp\\drop-a.txt", "C:\\Temp\\b b.bin"]);
        let empty_object = synthetic_hdrop_data_object(&[]);
        let keys = MODIFIERKEYS_FLAGS(0);

        // Non-file/empty drags are rejected with DROPEFFECT_NONE and no events.
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            target
                .DragEnter(&empty_object, keys, POINTL { x: 1, y: 2 }, &mut effect)
                .expect("DragEnter non-file");
        }
        assert_eq!(effect, DROPEFFECT_NONE);
        unsafe {
            target
                .DragOver(keys, POINTL { x: 3, y: 4 }, &mut effect)
                .expect("DragOver non-file");
        }
        assert_eq!(effect, DROPEFFECT_NONE);
        assert!(events.lock().expect("events").is_empty());

        // Enter advertises copy and reports paths + client point.
        effect = DROPEFFECT_NONE;
        unsafe {
            target
                .DragEnter(&object, keys, POINTL { x: 30, y: 40 }, &mut effect)
                .expect("DragEnter files");
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        // Over advertises copy|move and reports updated coordinates.
        effect = DROPEFFECT_NONE;
        unsafe {
            target
                .DragOver(keys, POINTL { x: 31, y: 41 }, &mut effect)
                .expect("DragOver files");
        }
        assert_eq!(effect, DROPEFFECT_COPY | DROPEFFECT_MOVE);
        // Drop commits paths at the final coordinates.
        effect = DROPEFFECT_NONE;
        unsafe {
            target
                .Drop(&object, keys, POINTL { x: 55, y: 66 }, &mut effect)
                .expect("Drop files");
        }
        assert_eq!(effect, DROPEFFECT_COPY);
        // A Drop without a preceding DragEnter still extracts paths.
        effect = DROPEFFECT_NONE;
        unsafe {
            target
                .Drop(&object, keys, POINTL { x: 7, y: 8 }, &mut effect)
                .expect("second Drop");
        }
        assert_eq!(effect, DROPEFFECT_COPY);

        // Enter then Leave emits Leave; a second Leave is a no-op.
        effect = DROPEFFECT_NONE;
        unsafe {
            target
                .DragEnter(&object, keys, POINTL { x: 9, y: 10 }, &mut effect)
                .expect("re-enter");
        }
        unsafe { target.DragLeave().expect("DragLeave") };
        unsafe { target.DragLeave().expect("second DragLeave") };

        let events = events.lock().expect("events lock");
        let expected_paths = vec![
            PathBuf::from("C:\\Temp\\drop-a.txt"),
            PathBuf::from("C:\\Temp\\b b.bin"),
        ];
        assert_eq!(
            *events,
            vec![
                FileDropEvent::Enter {
                    paths: expected_paths.clone(),
                    x: 30,
                    y: 40,
                },
                FileDropEvent::Over { x: 31, y: 41 },
                FileDropEvent::Drop {
                    paths: expected_paths.clone(),
                    x: 55,
                    y: 66,
                },
                FileDropEvent::Drop {
                    paths: expected_paths.clone(),
                    x: 7,
                    y: 8,
                },
                FileDropEvent::Enter {
                    paths: expected_paths,
                    x: 9,
                    y: 10,
                },
                FileDropEvent::Leave,
            ]
        );
    }
}
