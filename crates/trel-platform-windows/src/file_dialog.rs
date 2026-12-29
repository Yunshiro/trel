//! Safe wrappers around the Windows Common Item file open/save dialogs.
//!
//! [`show_open_dialog`] and [`show_save_dialog`] drive `IFileOpenDialog` /
//! `IFileSaveDialog` on a single-threaded apartment (the wrapper initializes
//! COM on the calling thread as needed and balances teardown). The dialog is
//! modal UI and cannot be displayed in headless tests; option/filter
//! validation and the extension/filter encoding helpers are pure and tested
//! on every target. On non-Windows targets validated calls return
//! [`ErrorKind::Unsupported`](crate::ErrorKind::Unsupported).

use crate::error::PlatformError;
use crate::window::{validate_window, WindowHandle};
use std::path::PathBuf;

/// One file-type filter shown in the dialog's type dropdown.
///
/// `name` is the visible label (for example `"Text documents"`); `patterns`
/// are Win32 wildcard patterns without separators (for example `"*.txt"`).
/// Each pattern is joined with `;` when passed to `IFileDialog::SetFileTypes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    /// Visible filter label (must not be empty or contain NUL).
    pub name: String,
    /// Wildcard patterns such as `*.txt` or `*.*`.
    pub patterns: Vec<String>,
}

impl FileFilter {
    /// Creates a filter from a label and wildcard patterns.
    pub fn new<I, S>(name: impl Into<String>, patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            name: name.into(),
            patterns: patterns.into_iter().map(Into::into).collect(),
        }
    }
}

/// Result of a successful file dialog selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDialogResult {
    /// Selected filesystem paths (one for save dialogs and single-select open
    /// dialogs, one or more when `allow_multiple` is set).
    pub paths: Vec<PathBuf>,
}

impl FileDialogResult {
    /// Returns the first selected path, if any.
    pub fn first(&self) -> Option<&PathBuf> {
        self.paths.first()
    }
}

/// Options for [`show_open_dialog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDialogOptions {
    /// Dialog title; `None` uses the system default.
    pub title: Option<String>,
    /// Initial folder (must be a filesystem path).
    pub initial_directory: Option<PathBuf>,
    /// File-type filters; empty shows the system default ("All files").
    pub filters: Vec<FileFilter>,
    /// Default extension without a leading dot (for example `"txt"`).
    pub default_extension: Option<String>,
    /// Allow selecting multiple files (`FOS_ALLOWMULTISELECT`).
    pub allow_multiple: bool,
    /// Require the selected file to exist (`FOS_FILEMUSTEXIST`, default true).
    pub require_existing: bool,
    /// Pick folders instead of files (`FOS_PICKFOLDERS`).
    pub pick_folders: bool,
    /// Show hidden/system items (`FOS_FORCESHOWHIDDEN`).
    pub show_hidden: bool,
}

impl Default for OpenDialogOptions {
    fn default() -> Self {
        Self {
            title: None,
            initial_directory: None,
            filters: Vec::new(),
            default_extension: None,
            allow_multiple: false,
            require_existing: true,
            pick_folders: false,
            show_hidden: false,
        }
    }
}

impl OpenDialogOptions {
    /// Creates default open-dialog options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the dialog title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Sets the initial folder.
    pub fn initial_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.initial_directory = Some(directory.into());
        self
    }

    /// Adds a file filter.
    pub fn filter(mut self, filter: FileFilter) -> Self {
        self.filters.push(filter);
        self
    }

    /// Sets the default extension (with or without a leading dot).
    pub fn default_extension(mut self, extension: impl Into<String>) -> Self {
        self.default_extension = Some(extension.into());
        self
    }

    /// Enables multi-select.
    pub fn allow_multiple(mut self, allow: bool) -> Self {
        self.allow_multiple = allow;
        self
    }

    /// Enables folder selection.
    pub fn pick_folders(mut self, pick: bool) -> Self {
        self.pick_folders = pick;
        self
    }

    /// Validates all portable options without touching the platform.
    pub fn validate(&self) -> Result<(), PlatformError> {
        validate_optional_text("file_dialog", "title", self.title.as_deref())?;
        validate_optional_path(
            "file_dialog",
            "initial_directory",
            self.initial_directory.as_deref(),
        )?;
        validate_filters("file_dialog", &self.filters)?;
        if let Some(extension) = self.default_extension.as_deref() {
            normalize_extension("file_dialog", extension)?;
        }
        Ok(())
    }
}

/// Options for [`show_save_dialog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveDialogOptions {
    /// Dialog title; `None` uses the system default.
    pub title: Option<String>,
    /// Initial folder (must be a filesystem path).
    pub initial_directory: Option<PathBuf>,
    /// Suggested file name (a plain file name, no path separators).
    pub initial_file_name: Option<String>,
    /// File-type filters; empty shows the system default ("All files").
    pub filters: Vec<FileFilter>,
    /// Default extension without a leading dot (for example `"txt"`).
    pub default_extension: Option<String>,
    /// Ask before overwriting an existing file (`FOS_OVERWRITEPROMPT`, default true).
    pub overwrite_prompt: bool,
    /// Require the target folder to exist (`FOS_PATHMUSTEXIST`, default true).
    pub require_existing_folder: bool,
}

impl Default for SaveDialogOptions {
    fn default() -> Self {
        Self {
            title: None,
            initial_directory: None,
            initial_file_name: None,
            filters: Vec::new(),
            default_extension: None,
            overwrite_prompt: true,
            require_existing_folder: true,
        }
    }
}

impl SaveDialogOptions {
    /// Creates default save-dialog options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the dialog title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Sets the initial folder.
    pub fn initial_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.initial_directory = Some(directory.into());
        self
    }

    /// Sets the suggested file name.
    pub fn initial_file_name(mut self, name: impl Into<String>) -> Self {
        self.initial_file_name = Some(name.into());
        self
    }

    /// Adds a file filter.
    pub fn filter(mut self, filter: FileFilter) -> Self {
        self.filters.push(filter);
        self
    }

    /// Sets the default extension (with or without a leading dot).
    pub fn default_extension(mut self, extension: impl Into<String>) -> Self {
        self.default_extension = Some(extension.into());
        self
    }

    /// Validates all portable options without touching the platform.
    pub fn validate(&self) -> Result<(), PlatformError> {
        validate_optional_text("file_dialog", "title", self.title.as_deref())?;
        validate_optional_path(
            "file_dialog",
            "initial_directory",
            self.initial_directory.as_deref(),
        )?;
        validate_filters("file_dialog", &self.filters)?;
        if let Some(name) = self.initial_file_name.as_deref() {
            if name.trim().is_empty() {
                return Err(PlatformError::invalid_input(
                    "file_dialog",
                    "initial_file_name must not be empty",
                ));
            }
            if name.contains('\0') {
                return Err(PlatformError::invalid_input(
                    "file_dialog",
                    "initial_file_name must not contain NUL",
                ));
            }
            if name.contains('\\') || name.contains('/') {
                return Err(PlatformError::invalid_input(
                    "file_dialog",
                    "initial_file_name must not contain path separators",
                ));
            }
        }
        if let Some(extension) = self.default_extension.as_deref() {
            normalize_extension("file_dialog", extension)?;
        }
        Ok(())
    }
}

fn validate_optional_text(
    operation: &'static str,
    field: &'static str,
    value: Option<&str>,
) -> Result<(), PlatformError> {
    if let Some(value) = value {
        if value.contains('\0') {
            return Err(PlatformError::invalid_input(
                operation,
                format!("{field} must not contain NUL"),
            ));
        }
    }
    Ok(())
}

fn validate_optional_path(
    operation: &'static str,
    field: &'static str,
    value: Option<&std::path::Path>,
) -> Result<(), PlatformError> {
    if let Some(path) = value {
        let text = path.as_os_str().to_string_lossy();
        if text.trim().is_empty() {
            return Err(PlatformError::invalid_input(
                operation,
                format!("{field} must not be empty"),
            ));
        }
        if text.contains('\0') {
            return Err(PlatformError::invalid_input(
                operation,
                format!("{field} must not contain NUL"),
            ));
        }
    }
    Ok(())
}

fn validate_filters(operation: &'static str, filters: &[FileFilter]) -> Result<(), PlatformError> {
    for (index, filter) in filters.iter().enumerate() {
        if filter.name.trim().is_empty() {
            return Err(PlatformError::invalid_input(
                operation,
                format!("filter #{index} name must not be empty"),
            ));
        }
        if filter.name.contains('\0') {
            return Err(PlatformError::invalid_input(
                operation,
                format!("filter #{index} name must not contain NUL"),
            ));
        }
        if filter.patterns.is_empty() {
            return Err(PlatformError::invalid_input(
                operation,
                format!("filter #{index} must contain at least one pattern"),
            ));
        }
        for pattern in &filter.patterns {
            let trimmed = pattern.trim();
            if trimmed.is_empty() {
                return Err(PlatformError::invalid_input(
                    operation,
                    format!("filter #{index} contains an empty pattern"),
                ));
            }
            if pattern.contains('\0') {
                return Err(PlatformError::invalid_input(
                    operation,
                    format!("filter #{index} pattern must not contain NUL"),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(any(windows, test))]
pub(crate) fn filter_spec_for(filter: &FileFilter) -> String {
    filter
        .patterns
        .iter()
        .map(|pattern| pattern.trim())
        .collect::<Vec<_>>()
        .join(";")
}

pub(crate) fn normalize_extension(
    operation: &'static str,
    extension: &str,
) -> Result<String, PlatformError> {
    if extension.contains('\0') {
        return Err(PlatformError::invalid_input(
            operation,
            "default_extension must not contain NUL",
        ));
    }
    let trimmed = extension.trim().trim_start_matches('.');
    if trimmed.is_empty() {
        return Err(PlatformError::invalid_input(
            operation,
            "default_extension must not be empty",
        ));
    }
    if trimmed.contains('\\') || trimmed.contains('/') || trimmed.contains('.') {
        return Err(PlatformError::invalid_input(
            operation,
            "default_extension must be a single extension without separators or dots",
        ));
    }
    Ok(trimmed.to_string())
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
        SHCreateItemFromParsingName, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
        FOS_FORCESHOWHIDDEN, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
        SIGDN_FILESYSPATH,
    };

    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;
    const HRESULT_CANCELLED: i32 = 0x8007_04C7u32 as i32;

    pub(super) struct ComInit {
        initialized: bool,
    }

    impl ComInit {
        pub(super) fn new(operation: &'static str) -> Result<Self, PlatformError> {
            let hr =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            if hr.0 >= 0 {
                Ok(Self { initialized: true })
            } else if hr.0 == RPC_E_CHANGED_MODE {
                Ok(Self { initialized: false })
            } else {
                Err(PlatformError::hresult(operation, hr.0))
            }
        }
    }

    impl Drop for ComInit {
        fn drop(&mut self) {
            if self.initialized {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn pcwstr(wide: &[u16]) -> PCWSTR {
        PCWSTR::from_raw(wide.as_ptr())
    }

    fn path_from_pwstr(ptr: PWSTR) -> Result<PathBuf, PlatformError> {
        if ptr.is_null() {
            return Err(PlatformError::new(
                crate::error::ErrorKind::Unavailable,
                "file_dialog_result",
                "dialog returned a null display name",
            ));
        }
        let mut len = 0usize;
        unsafe {
            while *ptr.0.add(len) != 0 {
                len += 1;
            }
            let units = std::slice::from_raw_parts(ptr.0, len);
            let path = PathBuf::from(String::from_utf16_lossy(units));
            CoTaskMemFree(Some(ptr.0 as *const core::ffi::c_void));
            Ok(path)
        }
    }

    fn apply_common(
        dialog: &IFileDialog,
        title: Option<&str>,
        initial_directory: Option<&std::path::Path>,
        filters: &[FileFilter],
        default_extension: Option<&str>,
        options: windows::Win32::UI::Shell::FILEOPENDIALOGOPTIONS,
    ) -> Result<(), PlatformError> {
        let base = unsafe { dialog.GetOptions() }
            .map_err(|error| crate::win::map_windows_error("file_dialog_options", error))?;
        let merged = base | options;
        unsafe { dialog.SetOptions(merged) }
            .map_err(|error| crate::win::map_windows_error("file_dialog_options", error))?;

        if !filters.is_empty() {
            let names: Vec<Vec<u16>> = filters.iter().map(|f| wide(&f.name)).collect();
            let specs: Vec<Vec<u16>> = filters
                .iter()
                .map(|filter| wide(&filter_spec_for(filter)))
                .collect();
            let raw: Vec<COMDLG_FILTERSPEC> = names
                .iter()
                .zip(specs.iter())
                .map(|(name, spec)| COMDLG_FILTERSPEC {
                    pszName: pcwstr(name),
                    pszSpec: pcwstr(spec),
                })
                .collect();
            unsafe { dialog.SetFileTypes(&raw) }
                .map_err(|error| crate::win::map_windows_error("file_dialog_filters", error))?;
            let _ = unsafe { dialog.SetFileTypeIndex(1) };
        }

        if let Some(title) = title {
            let title = wide(title);
            unsafe { dialog.SetTitle(pcwstr(&title)) }
                .map_err(|error| crate::win::map_windows_error("file_dialog_title", error))?;
        }

        if let Some(extension) = default_extension {
            let normalized = normalize_extension("file_dialog", extension).map_err(|_| {
                PlatformError::invalid_input("file_dialog", "invalid default_extension")
            })?;
            let extension = wide(&normalized);
            unsafe { dialog.SetDefaultExtension(pcwstr(&extension)) }.map_err(|error| {
                crate::win::map_windows_error("file_dialog_default_extension", error)
            })?;
        }

        if let Some(directory) = initial_directory {
            let directory = wide(&directory.as_os_str().to_string_lossy());
            let folder: IShellItem =
                unsafe { SHCreateItemFromParsingName(pcwstr(&directory), None) }.map_err(
                    |error| crate::win::map_windows_error("file_dialog_initial_directory", error),
                )?;
            unsafe { dialog.SetFolder(&folder) }.map_err(|error| {
                crate::win::map_windows_error("file_dialog_initial_directory", error)
            })?;
        }
        Ok(())
    }

    pub(super) fn show_open(
        window: WindowHandle,
        options: &OpenDialogOptions,
        owner: HWND,
    ) -> Result<Option<FileDialogResult>, PlatformError> {
        use windows::Win32::UI::Shell::{FOS_ALLNONSTORAGEITEMS, FOS_NODEREFERENCELINKS};

        let _com = ComInit::new("file_dialog")?;
        let dialog: IFileOpenDialog = unsafe {
            CoCreateInstance(
                &FileOpenDialog,
                None::<&windows::core::IUnknown>,
                CLSCTX_INPROC_SERVER,
            )
        }
        .map_err(|error| crate::win::map_windows_error("file_dialog_create", error))?;

        let mut flags = FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NODEREFERENCELINKS;
        if options.allow_multiple {
            flags |= FOS_ALLOWMULTISELECT;
        }
        if options.require_existing {
            flags |= FOS_FILEMUSTEXIST;
        }
        if options.pick_folders {
            flags |= FOS_PICKFOLDERS | FOS_ALLNONSTORAGEITEMS;
        }
        if options.show_hidden {
            flags |= FOS_FORCESHOWHIDDEN;
        }
        apply_common(
            &dialog,
            options.title.as_deref(),
            options.initial_directory.as_deref(),
            &options.filters,
            options.default_extension.as_deref(),
            flags,
        )?;

        match unsafe { dialog.Show(Some(owner)) } {
            Ok(()) => {}
            Err(error) if error.code().0 == HRESULT_CANCELLED => return Ok(None),
            Err(error) => return Err(crate::win::map_windows_error("file_dialog_show", error)),
        }

        let results = unsafe { dialog.GetResults() }
            .map_err(|error| crate::win::map_windows_error("file_dialog_results", error))?;
        let count = unsafe { results.GetCount() }
            .map_err(|error| crate::win::map_windows_error("file_dialog_results", error))?;
        let mut paths = Vec::with_capacity(count as usize);
        for index in 0..count {
            let item = unsafe { results.GetItemAt(index) }
                .map_err(|error| crate::win::map_windows_error("file_dialog_results", error))?;
            let name = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }
                .map_err(|error| crate::win::map_windows_error("file_dialog_result", error))?;
            paths.push(path_from_pwstr(name)?);
        }
        let _ = window;
        Ok(Some(FileDialogResult { paths }))
    }

    pub(super) fn show_save(
        window: WindowHandle,
        options: &SaveDialogOptions,
        owner: HWND,
    ) -> Result<Option<FileDialogResult>, PlatformError> {
        let _com = ComInit::new("file_dialog")?;
        let dialog: IFileSaveDialog = unsafe {
            CoCreateInstance(
                &FileSaveDialog,
                None::<&windows::core::IUnknown>,
                CLSCTX_INPROC_SERVER,
            )
        }
        .map_err(|error| crate::win::map_windows_error("file_dialog_create", error))?;

        let mut flags = FOS_FORCEFILESYSTEM;
        if options.overwrite_prompt {
            flags |= FOS_OVERWRITEPROMPT;
        }
        if options.require_existing_folder {
            flags |= FOS_PATHMUSTEXIST;
        }
        apply_common(
            &dialog,
            options.title.as_deref(),
            options.initial_directory.as_deref(),
            &options.filters,
            options.default_extension.as_deref(),
            flags,
        )?;

        if let Some(name) = options.initial_file_name.as_deref() {
            let name = wide(name);
            unsafe { dialog.SetFileName(pcwstr(&name)) }
                .map_err(|error| crate::win::map_windows_error("file_dialog_file_name", error))?;
        }

        match unsafe { dialog.Show(Some(owner)) } {
            Ok(()) => {}
            Err(error) if error.code().0 == HRESULT_CANCELLED => return Ok(None),
            Err(error) => return Err(crate::win::map_windows_error("file_dialog_show", error)),
        }

        let item = unsafe { dialog.GetResult() }
            .map_err(|error| crate::win::map_windows_error("file_dialog_result", error))?;
        let name = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }
            .map_err(|error| crate::win::map_windows_error("file_dialog_result", error))?;
        let _ = window;
        Ok(Some(FileDialogResult {
            paths: vec![path_from_pwstr(name)?],
        }))
    }
}

/// Shows a modal file open dialog owned by `window`.
///
/// Returns `Ok(None)` when the user cancels and a structured
/// [`ErrorKind::InvalidInput`](crate::ErrorKind::InvalidInput) /
/// Win32 / HRESULT error otherwise. Validates all options before creating the
/// dialog.
pub fn show_open_dialog(
    window: WindowHandle,
    options: &OpenDialogOptions,
) -> Result<Option<FileDialogResult>, PlatformError> {
    validate_window("file_dialog", window)?;
    options.validate()?;
    #[cfg(windows)]
    {
        let owner = crate::win::win_hwnd(window);
        imp::show_open(window, options, owner)
    }
    #[cfg(not(windows))]
    {
        let _ = options;
        Err(PlatformError::unsupported("file_dialog"))
    }
}

/// Shows a modal file save dialog owned by `window`.
///
/// Returns `Ok(None)` when the user cancels. Validates all options before
/// creating the dialog.
pub fn show_save_dialog(
    window: WindowHandle,
    options: &SaveDialogOptions,
) -> Result<Option<FileDialogResult>, PlatformError> {
    validate_window("file_dialog", window)?;
    options.validate()?;
    #[cfg(windows)]
    {
        let owner = crate::win::win_hwnd(window);
        imp::show_save(window, options, owner)
    }
    #[cfg(not(windows))]
    {
        let _ = options;
        Err(PlatformError::unsupported("file_dialog"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn assert_invalid<T: std::fmt::Debug>(result: Result<T, PlatformError>, context: &str) {
        let error = result.unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::InvalidInput, "{context}");
    }

    #[test]
    fn filter_helpers_validate_and_join_patterns() {
        let filter = FileFilter::new("Text", ["*.txt", "*.md"]);
        assert_eq!(filter_spec_for(&filter), "*.txt;*.md");
        let mut options = OpenDialogOptions::new().filter(filter);
        assert!(options.validate().is_ok());

        options.filters = vec![FileFilter::new("", ["*.txt"])];
        assert_invalid(options.validate(), "empty filter name");
        options.filters = vec![FileFilter::new("Text", Vec::<String>::new())];
        assert_invalid(options.validate(), "no patterns");
        options.filters = vec![FileFilter::new("Text", ["  "])];
        assert_invalid(options.validate(), "blank pattern");
        options.filters = vec![FileFilter::new("Text\0", ["*.txt"])];
        assert_invalid(options.validate(), "NUL in filter name");
        options.filters = vec![FileFilter::new("Text", ["*.txt\0"])];
        assert_invalid(options.validate(), "NUL in pattern");
    }

    #[test]
    fn extension_normalization() {
        assert_eq!(normalize_extension("test", "txt").unwrap(), "txt");
        assert_eq!(normalize_extension("test", ".md").unwrap(), "md");
        assert_eq!(normalize_extension("test", " .json ").unwrap(), "json");
        assert_invalid(normalize_extension("test", ""), "empty extension");
        assert_invalid(normalize_extension("test", "..."), "dot-only extension");
        assert_invalid(normalize_extension("test", "a.b"), "embedded dot");
        assert_invalid(normalize_extension("test", "a/b"), "separator");
        assert_invalid(normalize_extension("test", "a\0b"), "NUL");
    }

    #[test]
    fn open_and_save_options_validation() {
        let mut open = OpenDialogOptions::new();
        assert!(open.validate().is_ok());
        open.title = Some("Open\0".into());
        assert_invalid(open.validate(), "NUL title");
        open = OpenDialogOptions::new().initial_directory("  ");
        assert_invalid(open.validate(), "blank initial directory");
        open = OpenDialogOptions::new().initial_directory("C:\\tmp");
        assert!(open.validate().is_ok());
        open = OpenDialogOptions::new().default_extension("");
        assert_invalid(open.validate(), "blank default extension");

        let mut save = SaveDialogOptions::new();
        assert!(save.validate().is_ok());
        save = SaveDialogOptions::new().initial_file_name("report.txt");
        assert!(save.validate().is_ok());
        save = SaveDialogOptions::new().initial_file_name("dir/report.txt");
        assert_invalid(save.validate(), "separator in file name");
        save = SaveDialogOptions::new().initial_file_name("..\\report.txt");
        assert_invalid(save.validate(), "backslash in file name");
        save = SaveDialogOptions::new().initial_file_name("   ");
        assert_invalid(save.validate(), "blank file name");
        save = SaveDialogOptions::new().initial_file_name("bad\0name");
        assert_invalid(save.validate(), "NUL file name");
        save = SaveDialogOptions::new();
        save.filters = vec![FileFilter::new("Data", ["*.dat"])];
        assert!(save.validate().is_ok());
    }

    #[test]
    fn rejects_null_window_and_invalid_options_before_platform_call() {
        let valid = OpenDialogOptions::new();
        assert_invalid(
            show_open_dialog(WindowHandle::from_raw(0), &valid),
            "null window",
        );
        let invalid = SaveDialogOptions::new().initial_file_name("a/b");
        assert_invalid(
            show_save_dialog(WindowHandle::from_raw(1), &invalid),
            "invalid options",
        );
        let _ = valid;
    }

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        let error =
            show_open_dialog(WindowHandle::from_raw(1), &OpenDialogOptions::new()).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
        let error =
            show_save_dialog(WindowHandle::from_raw(1), &SaveDialogOptions::new()).unwrap_err();
        assert_eq!(error.kind(), &ErrorKind::Unsupported);
    }
}
