//! Minimal OLE drag-out source for files (`CF_HDROP`) and Unicode text
//! (`CF_UNICODETEXT`).
//!
//! [`begin_file_drag`] and [`begin_text_drag`] build an `IDataObject`, pair it
//! with a default `IDropSource`, and call `DoDragDrop`. The call blocks until
//! the drag is dropped or cancelled and therefore must run on a desktop thread
//! in a single-threaded apartment with a message pump (`OleInitialize` is
//! performed and balanced by this module; the host window must receive mouse
//! messages). Interactive drag loops cannot be automated headlessly; the
//! pure encoding/validation helpers and the `IDataObject` implementation are
//! unit tested directly.
//!
//! Non-Windows targets keep the portable validation and encoding helpers and
//! return [`crate::ErrorKind::Unsupported`] from `begin_*`.

use std::path::PathBuf;

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};

/// Clipboard format id for `CF_HDROP` (file list).
pub const CF_HDROP_FORMAT: u32 = 15;
/// Clipboard format id for `CF_UNICODETEXT` (UTF-16 text).
pub const CF_UNICODETEXT: u32 = 13;

const MAX_DRAG_PATHS: usize = 4096;
const MAX_DRAG_TEXT_BYTES: usize = 4 * 1024 * 1024;
const MAX_DRAG_PATH_BYTES: usize = 32 * 1024;

/// Portable bit set of OLE drop effects returned by a drag-out operation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DragEffect(u32);

impl DragEffect {
    pub const NONE: Self = Self(0);
    pub const COPY: Self = Self(1);
    pub const MOVE: Self = Self(2);
    pub const LINK: Self = Self(4);

    /// Wraps raw `DROPEFFECT` bits.
    pub const fn from_raw(bits: u32) -> Self {
        Self(bits)
    }

    /// Raw `DROPEFFECT` bits.
    pub const fn as_raw(self) -> u32 {
        self.0
    }

    pub const fn is_none(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` when all bits in `other` are set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for DragEffect {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

/// Validates a file list for an OLE `CF_HDROP` drag source.
pub fn validate_drag_paths(paths: &[PathBuf]) -> Result<(), PlatformError> {
    if paths.is_empty() {
        return Err(PlatformError::invalid_input(
            "file_drag_source",
            "at least one path is required",
        ));
    }
    if paths.len() > MAX_DRAG_PATHS {
        return Err(PlatformError::invalid_input(
            "file_drag_source",
            "too many paths for one drag operation",
        ));
    }
    for path in paths {
        let units = os_str_wide(path.as_os_str());
        if units.is_empty() {
            return Err(PlatformError::invalid_input(
                "file_drag_source",
                "drag paths must not be empty",
            ));
        }
        if units.contains(&0) {
            return Err(PlatformError::invalid_input(
                "file_drag_source",
                "drag paths must not contain NUL characters",
            ));
        }
        if units.len() * 2 > MAX_DRAG_PATH_BYTES {
            return Err(PlatformError::invalid_input(
                "file_drag_source",
                "drag path exceeds size limit",
            ));
        }
    }
    Ok(())
}

/// Validates a text payload for an OLE `CF_UNICODETEXT` drag source.
pub fn validate_drag_text(text: &str) -> Result<(), PlatformError> {
    if text.is_empty() {
        return Err(PlatformError::invalid_input(
            "text_drag_source",
            "drag text must not be empty",
        ));
    }
    if text.encode_utf16().any(|unit| unit == 0) {
        return Err(PlatformError::invalid_input(
            "text_drag_source",
            "drag text must not contain NUL characters",
        ));
    }
    if text.len() > MAX_DRAG_TEXT_BYTES {
        return Err(PlatformError::invalid_input(
            "text_drag_source",
            "drag text exceeds size limit",
        ));
    }
    Ok(())
}

/// Encodes paths as the wide payload of a `DROPFILES` header: every path is
/// NUL-terminated and the list ends with an extra NUL.
pub fn encode_file_drag_paths(paths: &[PathBuf]) -> Result<Vec<u16>, PlatformError> {
    validate_drag_paths(paths)?;
    let mut units = Vec::new();
    for path in paths {
        units.extend(os_str_wide(path.as_os_str()));
        units.push(0);
    }
    units.push(0);
    Ok(units)
}

/// Encodes text as a NUL-terminated UTF-16 `CF_UNICODETEXT` payload.
pub fn encode_text_drag(text: &str) -> Result<Vec<u16>, PlatformError> {
    validate_drag_text(text)?;
    let mut units: Vec<u16> = text.encode_utf16().collect();
    units.push(0);
    Ok(units)
}

#[cfg(windows)]
fn os_str_wide(value: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.encode_wide().collect()
}

#[cfg(not(windows))]
fn os_str_wide(value: &std::ffi::OsStr) -> Vec<u16> {
    value.to_string_lossy().encode_utf16().collect()
}

/// Starts a shell file drag (`CF_HDROP`) for `paths` on the thread's desktop.
///
/// `window` must be a non-null window handle and identifies the source
/// window; `DoDragDrop` itself performs mouse capture and needs the calling
/// thread to pump messages while the drag is active. Returns the effect chosen
/// by the drop target. Only file copy/move/link effects are offered.
pub fn begin_file_drag(
    window: WindowHandle,
    paths: &[PathBuf],
) -> Result<DragEffect, PlatformError> {
    validate_window("file_drag_source", window)?;
    validate_drag_paths(paths)?;
    #[cfg(windows)]
    {
        let _window = window;
        imp::run_drag(imp::DragData::Files(paths.to_vec()))
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("file_drag_source"))
    }
}

/// Starts a Unicode text drag (`CF_UNICODETEXT`) on the thread's desktop.
///
/// See [`begin_file_drag`] for the message-loop/STA requirements.
pub fn begin_text_drag(window: WindowHandle, text: &str) -> Result<DragEffect, PlatformError> {
    validate_window("text_drag_source", window)?;
    validate_drag_text(text)?;
    #[cfg(windows)]
    {
        let _window = window;
        imp::run_drag(imp::DragData::Text(text.to_string()))
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::unsupported("text_drag_source"))
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::mem::ManuallyDrop;
    use windows::core::{implement, BOOL, HRESULT};
    use windows::Win32::Foundation::{
        GlobalFree, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS,
        DV_E_FORMATETC, E_NOTIMPL, S_OK,
    };
    use windows::Win32::System::Com::{
        IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, DATADIR_GET,
        DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
    };
    use windows::Win32::System::Ole::{
        DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize, DROPEFFECT,
        DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::SHCreateStdEnumFmtEtc;

    #[derive(Clone, Debug)]
    pub(super) enum DragData {
        Files(Vec<PathBuf>),
        Text(String),
    }

    #[repr(C)]
    struct DropFilesRaw {
        p_files: u32,
        pt_x: i32,
        pt_y: i32,
        f_nc: i32,
        f_wide: i32,
    }

    #[implement(IDataObject)]
    pub(super) struct DragDataObject {
        data: DragData,
    }

    impl DragDataObject {
        pub(super) fn into_data_object(data: DragData) -> IDataObject {
            Self { data }.into()
        }

        fn format_id(&self) -> u16 {
            match self.data {
                DragData::Files(_) => CF_HDROP_FORMAT as u16,
                DragData::Text(_) => CF_UNICODETEXT as u16,
            }
        }

        fn format_etc(&self) -> FORMATETC {
            FORMATETC {
                cfFormat: self.format_id(),
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            }
        }

        fn accepts(&self, format: &FORMATETC) -> bool {
            format.cfFormat == self.format_id()
                && format.dwAspect == DVASPECT_CONTENT.0
                && format.lindex == -1
                && (format.tymed & TYMED_HGLOBAL.0 as u32) != 0
        }

        fn allocate_bytes(
            bytes: &[u8],
        ) -> windows::core::Result<windows::Win32::Foundation::HGLOBAL> {
            if bytes.is_empty() {
                return Err(windows::core::Error::from(E_NOTIMPL));
            }
            let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()) }?;
            let pointer = unsafe { GlobalLock(handle) } as *mut u8;
            if pointer.is_null() {
                unsafe {
                    let _ = GlobalFree(Some(handle));
                }
                return Err(windows::core::Error::from(E_NOTIMPL));
            }
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len());
                let _ = GlobalUnlock(handle);
            }
            Ok(handle)
        }

        fn build_medium(&self) -> windows::core::Result<STGMEDIUM> {
            let handle = match &self.data {
                DragData::Files(paths) => {
                    let units = encode_file_drag_paths(paths)
                        .map_err(|_| windows::core::Error::from(E_NOTIMPL))?;
                    let header_size = std::mem::size_of::<DropFilesRaw>();
                    let mut bytes = vec![0u8; header_size + units.len() * 2];
                    let header = DropFilesRaw {
                        p_files: header_size as u32,
                        pt_x: 0,
                        pt_y: 0,
                        f_nc: 0,
                        f_wide: 1,
                    };
                    // SAFETY: `bytes` is at least `header_size` bytes long.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            &header as *const DropFilesRaw as *const u8,
                            bytes.as_mut_ptr(),
                            header_size,
                        );
                        std::ptr::copy_nonoverlapping(
                            units.as_ptr() as *const u8,
                            bytes.as_mut_ptr().add(header_size),
                            units.len() * 2,
                        );
                    }
                    Self::allocate_bytes(&bytes)?
                }
                DragData::Text(text) => {
                    let units = encode_text_drag(text)
                        .map_err(|_| windows::core::Error::from(E_NOTIMPL))?;
                    let bytes = units
                        .iter()
                        .flat_map(|unit| unit.to_le_bytes())
                        .collect::<Vec<u8>>();
                    Self::allocate_bytes(&bytes)?
                }
            };
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: handle },
                pUnkForRelease: ManuallyDrop::new(None),
            })
        }
    }

    impl IDataObject_Impl for DragDataObject_Impl {
        fn GetData(&self, format: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
            if format.is_null() {
                return Err(windows::core::Error::from(DV_E_FORMATETC));
            }
            let format = unsafe { &*format };
            if !self.accepts(format) {
                return Err(windows::core::Error::from(DV_E_FORMATETC));
            }
            self.build_medium()
        }

        fn GetDataHere(
            &self,
            _format: *const FORMATETC,
            _medium: *mut STGMEDIUM,
        ) -> windows::core::Result<()> {
            Err(windows::core::Error::from(E_NOTIMPL))
        }

        fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
            if format.is_null() || !self.accepts(unsafe { &*format }) {
                DV_E_FORMATETC
            } else {
                S_OK
            }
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

        fn EnumFormatEtc(&self, direction: u32) -> windows::core::Result<IEnumFORMATETC> {
            if direction & (DATADIR_GET.0 as u32) == 0 {
                return Err(windows::core::Error::from(E_NOTIMPL));
            }
            unsafe { SHCreateStdEnumFmtEtc(&[self.format_etc()]) }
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

    #[implement(IDropSource)]
    struct TrelDropSource;

    impl IDropSource_Impl for TrelDropSource_Impl {
        fn QueryContinueDrag(
            &self,
            escape_pressed: BOOL,
            key_state: MODIFIERKEYS_FLAGS,
        ) -> HRESULT {
            if escape_pressed.as_bool() {
                DRAGDROP_S_CANCEL
            } else if key_state.0 & 0x0001 == 0 {
                // Left mouse button (VK_LBUTTON) released: commit the drop.
                DRAGDROP_S_DROP
            } else {
                S_OK
            }
        }

        fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    pub(super) fn run_drag(data: DragData) -> Result<DragEffect, PlatformError> {
        let initialized = unsafe { OleInitialize(None) };
        if let Err(error) = initialized {
            return Err(crate::win::map_windows_error("drag_source_ole", error));
        }
        let result = (|| {
            let data_object = DragDataObject::into_data_object(data);
            let drop_source: IDropSource = TrelDropSource.into();
            let allowed = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
            let mut effect = DROPEFFECT_NONE;
            let hr = unsafe { DoDragDrop(&data_object, &drop_source, allowed, &mut effect) };
            if hr.0 < 0 {
                return Err(PlatformError::hresult("drag_source", hr.0));
            }
            Ok(DragEffect::from_raw(effect.0))
        })();
        unsafe { OleUninitialize() };
        result
    }

    #[cfg(test)]
    pub(super) fn text_from_medium(medium: &STGMEDIUM) -> Vec<u16> {
        let handle = unsafe { medium.u.hGlobal };
        let pointer = unsafe { GlobalLock(handle) } as *const u16;
        if pointer.is_null() {
            return Vec::new();
        }
        let mut units = Vec::new();
        unsafe {
            let mut index = 0usize;
            loop {
                let unit = *pointer.add(index);
                if unit == 0 {
                    break;
                }
                units.push(unit);
                index += 1;
                if index > 4096 {
                    break;
                }
            }
            let _ = GlobalUnlock(handle);
        }
        units
    }
}

/// Creates a `CF_HDROP` or `CF_UNICODETEXT` OLE data object for tests and
/// hosts that need to supply their own `DoDragDrop` loop.
#[cfg(windows)]
pub fn drag_data_object_files(
    paths: &[PathBuf],
) -> Result<windows::Win32::System::Com::IDataObject, PlatformError> {
    validate_drag_paths(paths)?;
    Ok(imp::DragDataObject::into_data_object(imp::DragData::Files(
        paths.to_vec(),
    )))
}

/// Creates a `CF_UNICODETEXT` OLE data object.
#[cfg(windows)]
pub fn drag_data_object_text(
    text: &str,
) -> Result<windows::Win32::System::Com::IDataObject, PlatformError> {
    validate_drag_text(text)?;
    Ok(imp::DragDataObject::into_data_object(imp::DragData::Text(
        text.to_string(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn encoding_validates_and_appends_wide_terminators() {
        let paths = vec![PathBuf::from("C:/tmp/a.txt"), PathBuf::from("C:/tmp/b.txt")];
        let units = encode_file_drag_paths(&paths).expect("encode paths");
        let text: String = String::from_utf16_lossy(
            &units
                .iter()
                .copied()
                .take_while(|unit| *unit != 0)
                .collect::<Vec<_>>(),
        );
        assert_eq!(text, "C:/tmp/a.txt");
        // One NUL per path plus the list terminator.
        assert_eq!(units.iter().filter(|unit| **unit == 0).count(), 3);

        let encoded = encode_text_drag("hi中").expect("encode text");
        assert_eq!(encoded, vec![b'h' as u16, b'i' as u16, 0x4E2D, 0]);

        let empty: [PathBuf; 0] = [];
        assert_eq!(
            encode_file_drag_paths(&empty).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let nul_path = vec![PathBuf::from("bad\0name")];
        assert_eq!(
            encode_file_drag_paths(&nul_path).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            encode_text_drag("").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            encode_text_drag("bad\0text").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[test]
    fn drag_effect_bits_behave_as_a_set() {
        let effect = DragEffect::COPY | DragEffect::MOVE;
        assert!(effect.contains(DragEffect::COPY));
        assert!(effect.contains(DragEffect::MOVE));
        assert!(!effect.contains(DragEffect::LINK));
        assert_eq!(effect.as_raw(), 3);
        assert!(DragEffect::NONE.is_none());
        assert_eq!(DragEffect::from_raw(1), DragEffect::COPY);
    }

    #[test]
    fn begin_rejects_invalid_input_before_platform_call() {
        let null = WindowHandle::from_raw(0);
        let valid_window = WindowHandle::from_raw(1);
        let paths = vec![PathBuf::from("C:/tmp/a.txt")];
        assert_eq!(
            begin_file_drag(null, &paths).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            begin_file_drag(valid_window, &[]).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            begin_text_drag(null, "hi").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            begin_text_drag(valid_window, "").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        let window = WindowHandle::from_raw(1);
        let paths = vec![PathBuf::from("C:/tmp/a.txt")];
        assert_eq!(
            begin_file_drag(window, &paths).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            begin_text_drag(window, "hello").unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(windows)]
    #[test]
    fn data_objects_serve_hdrop_and_unicode_text() {
        use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL};
        use windows::Win32::System::Ole::ReleaseStgMedium;

        let paths = vec![
            PathBuf::from("C:/tmp/one.txt"),
            PathBuf::from("C:/tmp/two.txt"),
        ];
        let files = drag_data_object_files(&paths).expect("file data object");
        let format = FORMATETC {
            cfFormat: CF_HDROP_FORMAT as u16,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let mut medium: STGMEDIUM = unsafe { files.GetData(&format) }.expect("get hdrop");
        let locked = unsafe { windows::Win32::System::Memory::GlobalLock(medium.u.hGlobal) };
        assert!(!locked.is_null());
        let extracted = crate::drop_target::query_hdrop_paths(locked as isize).expect("paths");
        unsafe {
            let _ = windows::Win32::System::Memory::GlobalUnlock(medium.u.hGlobal);
            ReleaseStgMedium(&mut medium);
        }
        assert_eq!(extracted, paths);

        let text_object = drag_data_object_text("Hello 中文").expect("text data object");
        let text_format = FORMATETC {
            cfFormat: CF_UNICODETEXT as u16,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let mut medium = unsafe { text_object.GetData(&text_format) }.expect("get text");
        let units = imp::text_from_medium(&medium);
        unsafe { ReleaseStgMedium(&mut medium) };
        assert_eq!(String::from_utf16_lossy(&units), "Hello 中文");

        // Unrelated formats are rejected.
        let wrong = FORMATETC {
            cfFormat: 1,
            ..format
        };
        assert!(unsafe { files.GetData(&wrong) }.is_err());
    }
}
