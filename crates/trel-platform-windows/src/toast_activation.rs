//! WinRT toast click activation: COM activator, argument parsing and
//! per-user registry registration.
//!
//! Windows activates a desktop toast through the COM interface
//! `INotificationActivationCallback`. A host registers its CLSID under
//! `HKCU\Software\Classes\CLSID\{clsid}\LocalServer32` and associates its
//! AppUserModelID with `HKCU\Software\Classes\AppUserModelId\<AUMID>\CustomActivator`.
//! [`ToastActivationRegistration`] writes those values (without spawning a
//! shell or PowerShell) and removes/restores them on drop or
//! [`ToastActivationRegistration::unregister`].
//!
//! [`ToastActivator`] implements the COM callback and records activations in a
//! bounded thread-safe queue, optionally invoking a host callback.
//! [`ToastActivatorServer`] additionally registers an `IClassFactory` in the
//! current process with `CoRegisterClassObject` for the lifetime of the guard.
//! The host process is expected to be single-instance (or forward the
//! activation to the primary instance) and to pump messages on the COM thread.
//!
//! Activation arguments are untrusted local input: [`parse_toast_activation_arguments`]
//! validates size, key count and percent-encoding instead of trusting the
//! strings. Full desktop click routing (Explorer delivering a click to a real
//! local server process) still requires a desktop session and manual/e2e
//! verification; see the tests for what is exercised deterministically.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[cfg(any(windows, test))]
use crate::error::ErrorKind;
use crate::error::PlatformError;
use crate::notifications::validate_app_user_model_id;
#[cfg(windows)]
use crate::notifications::MAX_APP_USER_MODEL_ID_LEN;

/// Maximum accepted raw activation-argument length in bytes.
pub const MAX_TOAST_ACTIVATION_ARGUMENTS_LEN: usize = 4096;
/// Maximum number of parsed key/value pairs accepted from activation arguments.
pub const MAX_TOAST_ACTIVATION_ARGUMENTS: usize = 32;
/// Maximum number of user-input pairs forwarded by the COM callback.
pub const MAX_TOAST_USER_INPUT: usize = 32;
/// Maximum number of queued activations retained by a [`ToastActivator`].
pub const MAX_TOAST_ACTIVATIONS: usize = 32;
#[cfg(windows)]
const MAX_ACTIVATION_FIELD_CHARS: usize = 1024;

#[cfg(windows)]
const CLSID_ROOT: &str = "Software\\Classes\\CLSID";
#[cfg(windows)]
const AUMID_ROOT: &str = "Software\\Classes\\AppUserModelId";

/// One toast activation delivered to the COM activator callback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastActivation {
    /// AppUserModelID the toast was shown for.
    pub app_user_model_id: String,
    /// Raw `invokedArgs` string supplied by the toast XML.
    pub arguments: String,
    /// Key/value pairs from interactive toast inputs (`NOTIFICATION_USER_INPUT_DATA`).
    pub user_input: Vec<(String, String)>,
}

impl ToastActivation {
    /// Parses [`Self::arguments`] as a `key=value&...` query string.
    pub fn parsed_arguments(&self) -> Result<Vec<(String, String)>, PlatformError> {
        parse_toast_activation_arguments(&self.arguments)
    }
}

/// Parses `key=value&...` activation arguments with percent-decoding (`+` maps
/// to a space). Keys must be non-empty and encoded bytes must be valid UTF-8.
pub fn parse_toast_activation_arguments(raw: &str) -> Result<Vec<(String, String)>, PlatformError> {
    if raw.len() > MAX_TOAST_ACTIVATION_ARGUMENTS_LEN {
        return Err(PlatformError::invalid_input(
            "toast_activation_arguments",
            format!("activation arguments exceed {MAX_TOAST_ACTIVATION_ARGUMENTS_LEN} bytes"),
        ));
    }
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let mut pairs = Vec::new();
    for segment in raw.split('&') {
        if segment.is_empty() {
            continue;
        }
        if pairs.len() >= MAX_TOAST_ACTIVATION_ARGUMENTS {
            return Err(PlatformError::invalid_input(
                "toast_activation_arguments",
                format!("activation arguments exceed {MAX_TOAST_ACTIVATION_ARGUMENTS} pairs"),
            ));
        }
        let (raw_key, raw_value) = match segment.split_once('=') {
            Some((key, value)) => (key, value),
            None => (segment, ""),
        };
        let key = percent_decode_argument(raw_key, "toast_activation_arguments", "key")?;
        let value = percent_decode_argument(raw_value, "toast_activation_arguments", "value")?;
        if key.is_empty() {
            return Err(PlatformError::invalid_input(
                "toast_activation_arguments",
                "activation argument key must not be empty",
            ));
        }
        pairs.push((key, value));
    }
    Ok(pairs)
}

fn percent_decode_argument(
    raw: &str,
    operation: &'static str,
    what: &'static str,
) -> Result<String, PlatformError> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(PlatformError::invalid_input(
                        operation,
                        format!("truncated percent escape in activation argument {what}"),
                    ));
                }
                let high = hex_value(bytes[index + 1]);
                let low = hex_value(bytes[index + 2]);
                let (Some(high), Some(low)) = (high, low) else {
                    return Err(PlatformError::invalid_input(
                        operation,
                        format!("invalid percent escape in activation argument {what}"),
                    ));
                };
                decoded.push((high << 4) | low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| {
        PlatformError::invalid_input(
            operation,
            format!("activation argument {what} is not valid UTF-8"),
        )
    })
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Bounded thread-safe queue of toast activations.
#[derive(Clone, Debug, Default)]
pub struct ToastActivationQueue {
    pending: Arc<Mutex<VecDeque<ToastActivation>>>,
}

impl ToastActivationQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueues an activation, dropping the oldest entry when the queue is full.
    pub fn push(&self, activation: ToastActivation) {
        let mut guard = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        guard.push_back(activation);
        while guard.len() > MAX_TOAST_ACTIVATIONS {
            guard.pop_front();
        }
    }

    /// Drains queued activations in arrival order.
    pub fn drain(&self) -> Vec<ToastActivation> {
        let mut guard = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        guard.drain(..).collect()
    }

    /// Removes and returns the oldest queued activation.
    pub fn pop(&self) -> Option<ToastActivation> {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
    }

    pub fn pending_len(&self) -> usize {
        self.pending.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.pending_len() == 0
    }
}

#[cfg(windows)]
fn bound_chars(value: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in value.chars().take(max_chars) {
        out.push(ch);
    }
    out
}

/// Parses a CLSID string (with or without surrounding braces) and returns its
/// canonical `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` uppercase form.
pub fn canonical_clsid(clsid: &str) -> Result<String, PlatformError> {
    let value = parse_clsid_u128(clsid)?;
    Ok(format!(
        "{{{:08X}-{:04X}-{:04X}-{:04X}-{:012X}}}",
        (value >> 96) as u32,
        ((value >> 80) & 0xFFFF) as u16,
        ((value >> 64) & 0xFFFF) as u16,
        ((value >> 48) & 0xFFFF) as u16,
        value & 0xFFFF_FFFF_FFFF
    ))
}

/// Validates a CLSID string (optional braces, canonical 8-4-4-4-12 hex digits).
pub fn validate_clsid(clsid: &str) -> Result<(), PlatformError> {
    parse_clsid_u128(clsid).map(|_| ())
}

fn parse_clsid_u128(clsid: &str) -> Result<u128, PlatformError> {
    let trimmed = clsid.trim();
    if trimmed.len() != clsid.len() {
        return Err(PlatformError::invalid_input(
            "toast_clsid",
            "clsid must not contain surrounding whitespace",
        ));
    }
    let inner = if let Some(rest) = clsid.strip_prefix('{') {
        rest.strip_suffix('}').ok_or_else(|| {
            PlatformError::invalid_input("toast_clsid", "clsid braces are unbalanced")
        })?
    } else if clsid.contains(['{', '}']) {
        return Err(PlatformError::invalid_input(
            "toast_clsid",
            "clsid braces are unbalanced",
        ));
    } else {
        clsid
    };
    let bytes = inner.as_bytes();
    if bytes.len() != 36 {
        return Err(PlatformError::invalid_input(
            "toast_clsid",
            "clsid must be 36 characters in 8-4-4-4-12 form",
        ));
    }
    let mut digits = String::with_capacity(32);
    for (index, byte) in bytes.iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => {
                if *byte != b'-' {
                    return Err(PlatformError::invalid_input(
                        "toast_clsid",
                        "clsid hyphens must be at positions 8, 13, 18 and 23",
                    ));
                }
            }
            _ => {
                if !byte.is_ascii_hexdigit() {
                    return Err(PlatformError::invalid_input(
                        "toast_clsid",
                        "clsid must contain only hexadecimal digits and hyphens",
                    ));
                }
                digits.push(*byte as char);
            }
        }
    }
    u128::from_str_radix(&digits, 16).map_err(|_| {
        PlatformError::invalid_input("toast_clsid", "clsid hexadecimal value is invalid")
    })
}

fn validate_server_path(path: &str) -> Result<(), PlatformError> {
    if path.trim().is_empty() {
        return Err(PlatformError::invalid_input(
            "toast_registration",
            "server path must not be empty",
        ));
    }
    if path.len() > 32 * 1024 {
        return Err(PlatformError::invalid_input(
            "toast_registration",
            "server path exceeds the 32 KiB limit",
        ));
    }
    if path
        .chars()
        .any(|ch| ch == '\0' || (ch.is_control() && ch != '\t'))
    {
        return Err(PlatformError::invalid_input(
            "toast_registration",
            "server path must not contain NUL or control characters",
        ));
    }
    Ok(())
}

fn validate_display_name(name: &str) -> Result<(), PlatformError> {
    if name.is_empty() {
        return Err(PlatformError::invalid_input(
            "toast_registration",
            "display name must not be empty when provided",
        ));
    }
    if name.chars().count() > 256 {
        return Err(PlatformError::invalid_input(
            "toast_registration",
            "display name must be at most 256 characters",
        ));
    }
    if name.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(PlatformError::invalid_input(
            "toast_registration",
            "display name must not contain NUL or control characters",
        ));
    }
    Ok(())
}

/// Values currently registered in HKCU for a toast activator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredToastActivator {
    /// Default value of `CLSID\{clsid}\LocalServer32`.
    pub local_server32: Option<String>,
    /// `CustomActivator` value under `AppUserModelId\<AUMID>`.
    pub custom_activator: Option<String>,
    /// Optional `DisplayName` value under `AppUserModelId\<AUMID>`.
    pub display_name: Option<String>,
}

/// Reads the current per-user toast registration for `(app_user_model_id, clsid)`.
/// Returns `Ok(None)` when none of the values exist.
pub fn query_toast_activation(
    app_user_model_id: &str,
    clsid: &str,
) -> Result<Option<RegisteredToastActivator>, PlatformError> {
    validate_app_user_model_id(app_user_model_id)?;
    let clsid = canonical_clsid(clsid)?;
    #[cfg(windows)]
    {
        let clsid_path = format!("{CLSID_ROOT}\\{clsid}\\LocalServer32");
        let aumid_path = format!("{AUMID_ROOT}\\{app_user_model_id}");
        let local_server32 = registry_query_string(&clsid_path, "")?;
        let custom_activator = registry_query_string(&aumid_path, "CustomActivator")?;
        let display_name = registry_query_string(&aumid_path, "DisplayName")?;
        if local_server32.is_none() && custom_activator.is_none() && display_name.is_none() {
            return Ok(None);
        }
        Ok(Some(RegisteredToastActivator {
            local_server32,
            custom_activator,
            display_name,
        }))
    }
    #[cfg(not(windows))]
    {
        let _ = clsid;
        Err(PlatformError::unsupported("toast_registration"))
    }
}

/// RAII guard for per-user toast activator registration in HKCU.
///
/// Creating it writes `CLSID\{clsid}\LocalServer32` (default value =
/// `server_path`) and `AppUserModelId\<AUMID>` (`CustomActivator` = canonical
/// clsid, optional `DisplayName`). Dropping it, or calling
/// [`Self::unregister`], restores overwritten values and removes keys it
/// created. The guard is local to the current user; it never invokes a shell
/// or PowerShell.
pub struct ToastActivationRegistration {
    app_user_model_id: String,
    clsid: String,
    active: bool,
    #[cfg(windows)]
    undo: Vec<RegistryUndo>,
    #[cfg(windows)]
    created_keys: Vec<String>,
}

#[cfg(windows)]
struct RegistryUndo {
    path: String,
    value_name: String,
    previous: Option<String>,
}

/// Registers a toast COM activator in HKCU (see [`ToastActivationRegistration`]).
pub fn register_toast_activation(
    app_user_model_id: &str,
    clsid: &str,
    server_path: &str,
    display_name: Option<&str>,
) -> Result<ToastActivationRegistration, PlatformError> {
    validate_app_user_model_id(app_user_model_id)?;
    let clsid = canonical_clsid(clsid)?;
    validate_server_path(server_path)?;
    if let Some(name) = display_name {
        validate_display_name(name)?;
    }
    #[cfg(windows)]
    {
        let mut registration = ToastActivationRegistration {
            app_user_model_id: app_user_model_id.to_string(),
            clsid: clsid.clone(),
            active: true,
            undo: Vec::new(),
            created_keys: Vec::new(),
        };
        let clsid_key = format!("{CLSID_ROOT}\\{clsid}");
        let local_server_key = format!("{clsid_key}\\LocalServer32");
        let aumid_key = format!("{AUMID_ROOT}\\{app_user_model_id}");
        let result = (|| -> Result<(), PlatformError> {
            registry_write_tracked(
                &local_server_key,
                "",
                server_path,
                &mut registration.undo,
                &mut registration.created_keys,
            )?;
            registry_write_tracked(
                &aumid_key,
                "CustomActivator",
                &clsid,
                &mut registration.undo,
                &mut registration.created_keys,
            )?;
            if let Some(name) = display_name {
                registry_write_tracked(
                    &aumid_key,
                    "DisplayName",
                    name,
                    &mut registration.undo,
                    &mut registration.created_keys,
                )?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            let _ = registration.cleanup();
            return Err(error);
        }
        Ok(registration)
    }
    #[cfg(not(windows))]
    {
        let _ = (clsid, display_name);
        Err(PlatformError::unsupported("toast_registration"))
    }
}

impl ToastActivationRegistration {
    pub fn app_user_model_id(&self) -> &str {
        &self.app_user_model_id
    }

    pub fn clsid(&self) -> &str {
        &self.clsid
    }

    /// Whether the registration is currently installed.
    pub fn is_registered(&self) -> bool {
        self.active
    }

    /// Explicitly removes/restores the registry values and consumes the guard.
    pub fn unregister(mut self) -> Result<(), PlatformError> {
        self.cleanup()
    }

    #[cfg(windows)]
    fn cleanup(&mut self) -> Result<(), PlatformError> {
        if !self.active {
            return Ok(());
        }
        self.active = false;
        let undo = std::mem::take(&mut self.undo);
        let created = std::mem::take(&mut self.created_keys);
        let mut first_error = None;
        for entry in undo.into_iter().rev() {
            let result = match entry.previous {
                Some(previous) => registry_set_string(&entry.path, &entry.value_name, &previous),
                None => registry_delete_value(&entry.path, &entry.value_name),
            };
            if let Err(error) = result {
                first_error.get_or_insert(error);
            }
        }
        for path in created.into_iter().rev() {
            if let Err(error) = registry_delete_tree(&path) {
                first_error.get_or_insert(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    #[cfg(not(windows))]
    fn cleanup(&mut self) -> Result<(), PlatformError> {
        self.active = false;
        Ok(())
    }
}

impl Drop for ToastActivationRegistration {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

impl std::fmt::Debug for ToastActivationRegistration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToastActivationRegistration")
            .field("app_user_model_id", &self.app_user_model_id)
            .field("clsid", &self.clsid)
            .field("active", &self.active)
            .finish()
    }
}

#[cfg(windows)]
mod win_registry {
    use super::*;
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
    };

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn registry_query_string(
        path: &str,
        value_name: &str,
    ) -> Result<Option<String>, PlatformError> {
        let path_wide = wide(path);
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path_wide.as_ptr(),
                0,
                KEY_READ,
                &mut hkey,
            )
        };
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(PlatformError::win32("toast_registry", status));
        }
        let value_wide = wide(value_name);
        let mut kind: u32 = 0;
        let mut size: u32 = 0;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                value_wide.as_ptr(),
                std::ptr::null(),
                &mut kind,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            unsafe {
                RegCloseKey(hkey);
            }
            return Ok(None);
        }
        if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
            unsafe {
                RegCloseKey(hkey);
            }
            return Err(PlatformError::win32("toast_registry", status));
        }
        if kind != REG_SZ {
            unsafe {
                RegCloseKey(hkey);
            }
            return Ok(None);
        }
        if size == 0 {
            unsafe {
                RegCloseKey(hkey);
            }
            return Ok(Some(String::new()));
        }
        if size > 1024 * 1024 {
            unsafe {
                RegCloseKey(hkey);
            }
            return Err(PlatformError::new(
                ErrorKind::Unavailable,
                "toast_registry",
                "registry string value is unexpectedly large",
            ));
        }
        let mut buffer = vec![0u8; size as usize];
        let mut actual = size;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                value_wide.as_ptr(),
                std::ptr::null(),
                &mut kind,
                buffer.as_mut_ptr(),
                &mut actual,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        if status != ERROR_SUCCESS {
            return Err(PlatformError::win32("toast_registry", status));
        }
        if kind != REG_SZ {
            return Ok(None);
        }
        buffer.truncate(actual as usize);
        let mut units = Vec::with_capacity(buffer.len() / 2);
        for chunk in buffer.chunks_exact(2) {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        while units.last() == Some(&0) {
            units.pop();
        }
        Ok(Some(String::from_utf16_lossy(&units)))
    }

    fn registry_key_exists(path: &str) -> Result<bool, PlatformError> {
        let path_wide = wide(path);
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path_wide.as_ptr(),
                0,
                KEY_READ,
                &mut hkey,
            )
        };
        if status == ERROR_SUCCESS {
            unsafe {
                RegCloseKey(hkey);
            }
            Ok(true)
        } else if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
            Ok(false)
        } else {
            Err(PlatformError::win32("toast_registry", status))
        }
    }

    fn create_key_chain(path: &str) -> Result<(), PlatformError> {
        let mut current = String::new();
        for component in path.split('\\') {
            if component.is_empty() {
                return Err(PlatformError::invalid_input(
                    "toast_registry",
                    "registry path contains an empty component",
                ));
            }
            if !current.is_empty() {
                current.push('\\');
            }
            current.push_str(component);
            let path_wide = wide(&current);
            let mut hkey: HKEY = std::ptr::null_mut();
            let mut disposition = 0u32;
            let status = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    path_wide.as_ptr(),
                    0,
                    std::ptr::null(),
                    0,
                    KEY_READ | KEY_WRITE,
                    std::ptr::null(),
                    &mut hkey,
                    &mut disposition,
                )
            };
            if status != ERROR_SUCCESS {
                return Err(PlatformError::win32("toast_registry", status));
            }
            unsafe {
                RegCloseKey(hkey);
            }
        }
        Ok(())
    }

    pub(super) fn registry_set_string(
        path: &str,
        value_name: &str,
        value: &str,
    ) -> Result<(), PlatformError> {
        create_key_chain(path)?;
        let path_wide = wide(path);
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path_wide.as_ptr(),
                0,
                KEY_WRITE,
                &mut hkey,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(PlatformError::win32("toast_registry", status));
        }
        let value_wide = wide(value_name);
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let status = unsafe {
            RegSetValueExW(
                hkey,
                value_wide.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                (data.len() * 2) as u32,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        if status != ERROR_SUCCESS {
            return Err(PlatformError::win32("toast_registry", status));
        }
        Ok(())
    }

    pub(super) fn registry_delete_value(path: &str, value_name: &str) -> Result<(), PlatformError> {
        let path_wide = wide(path);
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path_wide.as_ptr(),
                0,
                KEY_WRITE,
                &mut hkey,
            )
        };
        if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
            return Ok(());
        }
        if status != ERROR_SUCCESS {
            return Err(PlatformError::win32("toast_registry", status));
        }
        let value_wide = wide(value_name);
        let status = unsafe { RegDeleteValueW(hkey, value_wide.as_ptr()) };
        unsafe {
            RegCloseKey(hkey);
        }
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(PlatformError::win32("toast_registry", status))
        }
    }

    pub(super) fn registry_delete_tree(path: &str) -> Result<(), PlatformError> {
        let path_wide = wide(path);
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path_wide.as_ptr()) };
        if status == ERROR_SUCCESS
            || status == ERROR_FILE_NOT_FOUND
            || status == ERROR_PATH_NOT_FOUND
        {
            Ok(())
        } else {
            Err(PlatformError::win32("toast_registry", status))
        }
    }

    pub(super) fn registry_write_tracked(
        path: &str,
        value_name: &str,
        value: &str,
        undo: &mut Vec<RegistryUndo>,
        created_keys: &mut Vec<String>,
    ) -> Result<(), PlatformError> {
        let existed = registry_key_exists(path)?;
        if existed {
            let previous = registry_query_string(path, value_name)?;
            registry_set_string(path, value_name, value)?;
            undo.push(RegistryUndo {
                path: path.to_string(),
                value_name: value_name.to_string(),
                previous,
            });
        } else {
            registry_set_string(path, value_name, value)?;
            created_keys.push(path.to_string());
        }
        Ok(())
    }
}

#[cfg(windows)]
use win_registry::{
    registry_delete_tree, registry_delete_value, registry_query_string, registry_set_string,
    registry_write_tracked,
};

/// Host callback type invoked synchronously from the COM activator.
type ActivationCallback = Arc<dyn Fn(ToastActivation) + Send + Sync>;

/// In-process `INotificationActivationCallback` implementation plus its
/// bounded activation queue.
pub struct ToastActivator {
    queue: ToastActivationQueue,
    #[cfg(windows)]
    com: windows::Win32::UI::Notifications::INotificationActivationCallback,
    #[cfg(not(windows))]
    _private: (),
}

impl ToastActivator {
    /// Creates a COM activator that records navigations and invokes `callback`.
    /// On non-Windows targets returns [`crate::ErrorKind::Unsupported`].
    pub fn new<F>(callback: F) -> Result<Self, PlatformError>
    where
        F: Fn(ToastActivation) + Send + Sync + 'static,
    {
        Self::create(Some(Arc::new(callback)))
    }

    /// Creates a COM activator that only records activations in its queue.
    pub fn without_callback() -> Result<Self, PlatformError> {
        Self::create(None)
    }

    fn create(callback: Option<ActivationCallback>) -> Result<Self, PlatformError> {
        #[cfg(windows)]
        {
            let queue = ToastActivationQueue::new();
            let com = win_com::create_activator(queue.clone(), callback);
            Ok(Self { queue, com })
        }
        #[cfg(not(windows))]
        {
            let _ = callback;
            Err(PlatformError::unsupported("toast_activator"))
        }
    }

    /// Queue receiving every activation delivered through the COM object.
    pub fn queue(&self) -> ToastActivationQueue {
        self.queue.clone()
    }

    /// Drains recorded activations in arrival order.
    pub fn drain(&self) -> Vec<ToastActivation> {
        self.queue.drain()
    }

    pub fn pending_len(&self) -> usize {
        self.queue.pending_len()
    }

    /// Returns the `INotificationActivationCallback` COM interface for this
    /// activator (for local server registration or direct tests).
    #[cfg(windows)]
    pub fn com_object(&self) -> windows::Win32::UI::Notifications::INotificationActivationCallback {
        self.com.clone()
    }
}

impl std::fmt::Debug for ToastActivator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToastActivator")
            .field("pending", &self.pending_len())
            .finish()
    }
}

/// COM class-object server for one toast activator CLSID.
///
/// [`Self::start`] initializes COM on the calling thread, registers an
/// `IClassFactory` for `clsid` using `CoRegisterClassObject`
/// (`CLSCTX_LOCAL_SERVER`) and keeps it alive until the guard drops
/// (`CoRevokeClassObject` + balanced `CoUninitialize`). The host must pump
/// messages on this thread for real out-of-process activation. Registration is
/// local to the process; persistent CLSID/AppUserModelID registration is
/// handled separately by [`ToastActivationRegistration`].
pub struct ToastActivatorServer {
    #[cfg(windows)]
    com_cookie: Option<u32>,
    #[cfg(windows)]
    com_initialized: bool,
    #[cfg(windows)]
    factory: Option<windows::Win32::System::Com::IClassFactory>,
    #[cfg(windows)]
    activator: Option<ToastActivator>,
    #[cfg(not(windows))]
    _private: (),
}

impl ToastActivatorServer {
    /// Registers a COM class object for `clsid` in the current process.
    pub fn start<F>(clsid: &str, callback: F) -> Result<Self, PlatformError>
    where
        F: Fn(ToastActivation) + Send + Sync + 'static,
    {
        let value = parse_clsid_u128(clsid)?;
        #[cfg(windows)]
        {
            use windows::core::GUID;
            use windows::Win32::System::Com::{
                CoInitializeEx, CoRegisterClassObject, CoUninitialize, CLSCTX_LOCAL_SERVER,
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, REGCLS_MULTIPLEUSE,
            };
            const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

            let hr =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            let com_initialized = if hr.0 >= 0 {
                true
            } else if hr.0 == RPC_E_CHANGED_MODE {
                false
            } else {
                return Err(PlatformError::hresult("toast_activator", hr.0));
            };
            let activator = match ToastActivator::new(callback) {
                Ok(activator) => activator,
                Err(error) => {
                    if com_initialized {
                        unsafe {
                            CoUninitialize();
                        }
                    }
                    return Err(error);
                }
            };
            let factory = win_com::create_class_factory(activator.com.clone());
            let guid = GUID::from_u128(value);
            match unsafe {
                CoRegisterClassObject(&guid, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)
            } {
                Ok(cookie) => Ok(Self {
                    com_cookie: Some(cookie),
                    com_initialized,
                    factory: Some(factory),
                    activator: Some(activator),
                }),
                Err(error) => {
                    if com_initialized {
                        unsafe {
                            CoUninitialize();
                        }
                    }
                    Err(crate::win::map_windows_error("toast_activator", error))
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (value, callback);
            Err(PlatformError::unsupported("toast_activator"))
        }
    }

    /// The underlying activator and its queue.
    pub fn activator(&self) -> &ToastActivator {
        #[cfg(windows)]
        {
            self.activator.as_ref().expect("activator alive until drop")
        }
        #[cfg(not(windows))]
        {
            unreachable!("ToastActivatorServer cannot be constructed off Windows")
        }
    }

    /// Drains activations recorded by the underlying activator.
    pub fn drain(&self) -> Vec<ToastActivation> {
        self.activator().drain()
    }

    /// Returns the `INotificationActivationCallback` COM interface.
    #[cfg(windows)]
    pub fn com_object(&self) -> windows::Win32::UI::Notifications::INotificationActivationCallback {
        self.activator().com_object()
    }
}

impl std::fmt::Debug for ToastActivatorServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToastActivatorServer")
            .finish_non_exhaustive()
    }
}

impl Drop for ToastActivatorServer {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::System::Com::{CoRevokeClassObject, CoUninitialize};
            if let Some(cookie) = self.com_cookie.take() {
                let _ = unsafe { CoRevokeClassObject(cookie) };
            }
            // Release COM interfaces before balancing `CoUninitialize`.
            self.factory.take();
            self.activator.take();
            if self.com_initialized {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }
}

#[cfg(windows)]
mod win_com {
    use super::*;
    use core::ffi::c_void;
    use windows::core::{
        implement, IUnknown, Interface, Ref, Result as WinResult, BOOL, GUID, PCWSTR,
    };
    use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_POINTER};
    use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
    use windows::Win32::UI::Notifications::{
        INotificationActivationCallback, INotificationActivationCallback_Impl,
        NOTIFICATION_USER_INPUT_DATA,
    };

    unsafe fn read_pcwstr(ptr: PCWSTR, max_units: usize) -> String {
        if ptr.0.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while len < max_units {
            let unit = unsafe { *ptr.0.add(len) };
            if unit == 0 {
                break;
            }
            len += 1;
        }
        let units = unsafe { std::slice::from_raw_parts(ptr.0, len) };
        String::from_utf16_lossy(units)
    }

    #[implement(INotificationActivationCallback)]
    struct ToastActivatorCom {
        queue: ToastActivationQueue,
        callback: Option<ActivationCallback>,
    }

    impl INotificationActivationCallback_Impl for ToastActivatorCom_Impl {
        fn Activate(
            &self,
            appusermodelid: &PCWSTR,
            invokedargs: &PCWSTR,
            data: *const NOTIFICATION_USER_INPUT_DATA,
            count: u32,
        ) -> WinResult<()> {
            let app_user_model_id = bound_chars(
                &unsafe { read_pcwstr(*appusermodelid, MAX_APP_USER_MODEL_ID_LEN * 2) },
                MAX_APP_USER_MODEL_ID_LEN,
            );
            let arguments = bound_chars(
                &unsafe {
                    read_pcwstr(
                        *invokedargs,
                        MAX_TOAST_ACTIVATION_ARGUMENTS_LEN.saturating_mul(4),
                    )
                },
                MAX_TOAST_ACTIVATION_ARGUMENTS_LEN,
            );
            let mut user_input = Vec::new();
            if !data.is_null() && count > 0 {
                let entries = unsafe {
                    std::slice::from_raw_parts(
                        data,
                        count.min(MAX_TOAST_USER_INPUT as u32) as usize,
                    )
                };
                for entry in entries {
                    let key = bound_chars(
                        &unsafe { read_pcwstr(entry.Key, 1024) },
                        MAX_ACTIVATION_FIELD_CHARS,
                    );
                    let value = bound_chars(
                        &unsafe { read_pcwstr(entry.Value, 1024) },
                        MAX_ACTIVATION_FIELD_CHARS,
                    );
                    user_input.push((key, value));
                }
            }
            let activation = ToastActivation {
                app_user_model_id,
                arguments,
                user_input,
            };
            self.queue.push(activation.clone());
            if let Some(callback) = &self.callback {
                callback(activation);
            }
            Ok(())
        }
    }

    pub(super) fn create_activator(
        queue: ToastActivationQueue,
        callback: Option<ActivationCallback>,
    ) -> INotificationActivationCallback {
        ToastActivatorCom { queue, callback }.into()
    }

    #[implement(IClassFactory)]
    struct ToastClassFactory {
        callback: INotificationActivationCallback,
    }

    impl IClassFactory_Impl for ToastClassFactory_Impl {
        fn CreateInstance(
            &self,
            punkouter: Ref<IUnknown>,
            riid: *const GUID,
            ppvobject: *mut *mut c_void,
        ) -> WinResult<()> {
            if ppvobject.is_null() {
                return Err(windows::core::Error::from(E_POINTER));
            }
            unsafe {
                *ppvobject = std::ptr::null_mut();
            }
            if punkouter.as_ref().is_some() {
                return Err(windows::core::Error::from(CLASS_E_NOAGGREGATION));
            }
            if riid.is_null() {
                return Err(windows::core::Error::from(E_POINTER));
            }
            let hr = unsafe { Interface::query(&self.callback, riid, ppvobject) };
            hr.ok()
        }

        fn LockServer(&self, _flock: BOOL) -> WinResult<()> {
            Ok(())
        }
    }

    pub(super) fn create_class_factory(callback: INotificationActivationCallback) -> IClassFactory {
        ToastClassFactory { callback }.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activation(app_id: &str, arguments: &str) -> ToastActivation {
        ToastActivation {
            app_user_model_id: app_id.to_string(),
            arguments: arguments.to_string(),
            user_input: Vec::new(),
        }
    }

    #[test]
    fn parses_percent_encoded_activation_arguments() {
        let pairs = parse_toast_activation_arguments(
            "action=open&id=42&label=hello+world&utf=%E4%B8%AD%E6%96%87&flag",
        )
        .expect("valid arguments");
        assert_eq!(
            pairs,
            vec![
                ("action".to_string(), "open".to_string()),
                ("id".to_string(), "42".to_string()),
                ("label".to_string(), "hello world".to_string()),
                ("utf".to_string(), "中文".to_string()),
                ("flag".to_string(), String::new()),
            ]
        );
        // Empty string and empty segments are accepted.
        assert!(parse_toast_activation_arguments("")
            .expect("empty")
            .is_empty());
        assert_eq!(
            parse_toast_activation_arguments("&&a=1&&").expect("empty segments"),
            vec![("a".to_string(), "1".to_string())]
        );
    }

    #[test]
    fn rejects_malformed_or_oversized_activation_arguments() {
        for bad in ["%", "%2", "%zz", "a=%G1", "=value", "a=%FF"] {
            let error = parse_toast_activation_arguments(bad).unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::InvalidInput, "input {bad:?}");
        }
        let long = format!("a={}", "x".repeat(MAX_TOAST_ACTIVATION_ARGUMENTS_LEN + 1));
        assert_eq!(
            parse_toast_activation_arguments(&long).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let many = (0..=MAX_TOAST_ACTIVATION_ARGUMENTS)
            .map(|index| format!("k{index}=v"))
            .collect::<Vec<_>>()
            .join("&");
        assert_eq!(
            parse_toast_activation_arguments(&many).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        // Limits are measured on raw bytes / pair count, not Unicode scalars.
        let unicode = format!("a={}", "中".repeat(MAX_TOAST_ACTIVATION_ARGUMENTS_LEN));
        assert_eq!(
            parse_toast_activation_arguments(&unicode)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[test]
    fn activation_parsed_arguments_delegate() {
        let item = activation("App.Test", "action=view&id=7");
        assert_eq!(
            item.parsed_arguments().expect("parse"),
            vec![
                ("action".to_string(), "view".to_string()),
                ("id".to_string(), "7".to_string()),
            ]
        );
        assert_eq!(
            parse_toast_activation_arguments("k=a=b").expect("split once"),
            vec![("k".to_string(), "a=b".to_string())]
        );
    }

    #[test]
    fn queue_preserves_order_and_bounds_size() {
        let queue = ToastActivationQueue::new();
        assert!(queue.is_empty());
        for index in 0..(MAX_TOAST_ACTIVATIONS + 5) {
            queue.push(activation("App.Test", &format!("id={index}")));
        }
        assert_eq!(queue.pending_len(), MAX_TOAST_ACTIVATIONS);
        assert_eq!(queue.pop().expect("oldest").arguments, format!("id={}", 5));
        let drained = queue.drain();
        assert_eq!(drained.len(), MAX_TOAST_ACTIVATIONS - 1);
        assert_eq!(drained.first().expect("first").arguments, "id=6");
        assert_eq!(drained.last().expect("last").arguments, "id=36");
        assert!(queue.is_empty());
    }

    #[test]
    fn validates_and_canonicalizes_clsids() {
        let canonical =
            canonical_clsid("{53e31837-6600-4a81-9395-75cffe746f94}").expect("canonical clsid");
        assert_eq!(canonical, "{53E31837-6600-4A81-9395-75CFFE746F94}");
        assert_eq!(
            canonical_clsid("53e31837-6600-4a81-9395-75cffe746f94").expect("no braces"),
            canonical
        );
        assert!(validate_clsid(&canonical).is_ok());
        for bad in [
            "",
            "not-a-clsid",
            "{53e31837-6600-4a81-9395-75cffe746f94",
            "{53e31837-6600-4a81-9395-75cffe746f94}}",
            "{53e31837-6600-4a81-9395-75cffe746f9}",
            "{53e31837_6600_4a81_9395_75cffe746f94}",
            " 53e31837-6600-4a81-9395-75cffe746f94",
            "{53e31837-6600-4a81-9395-75cffe746f9g}",
            "{53e31837-6600-4a81-9395-75cffe746f94-0}",
        ] {
            let error = validate_clsid(bad).unwrap_err();
            assert_eq!(error.kind(), &ErrorKind::InvalidInput, "clsid {bad:?}");
        }
    }

    #[test]
    fn validates_registration_inputs_before_platform_calls() {
        let valid_clsid = "{53e31837-6600-4a81-9395-75cffe746f94}";
        assert_eq!(
            register_toast_activation("", valid_clsid, "C:\\app.exe", None)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            register_toast_activation("App.Test", "bad", "C:\\app.exe", None)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            register_toast_activation("App.Test", valid_clsid, "   ", None)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            register_toast_activation("App.Test", valid_clsid, "C:\\app.exe", Some(""))
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            query_toast_activation("bad id", valid_clsid)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            query_toast_activation("App.Test", "bad")
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            ToastActivatorServer::start("bad", |_| {})
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn reports_unsupported_off_windows() {
        let clsid = "{53e31837-6600-4a81-9395-75cffe746f94}";
        assert_eq!(
            register_toast_activation("App.Test", clsid, "C:\\app.exe", None)
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            query_toast_activation("App.Test", clsid)
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            ToastActivator::without_callback().unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            ToastActivator::new(|_| {}).unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            ToastActivatorServer::start(clsid, |_| {})
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(windows)]
    fn unique_test_ids() -> (String, String) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let counter = COUNTER.fetch_add(1, Ordering::SeqCst);
        let pid = std::process::id();
        let app_id = format!("Trel.Test.Toast.{pid}.{counter}");
        let clsid = format!("{{{:08X}-0000-4000-8000-{:012X}}}", pid, counter);
        (app_id, clsid)
    }

    #[cfg(windows)]
    #[test]
    fn registry_registration_roundtrips_and_cleans_up() {
        let (app_id, clsid) = unique_test_ids();
        let canonical = canonical_clsid(&clsid).expect("clsid");
        assert_eq!(
            query_toast_activation(&app_id, &clsid).expect("query absent"),
            None
        );
        let guard = match register_toast_activation(
            &app_id,
            &clsid,
            "C:\\TrelTest\\app.exe",
            Some("Trel Test"),
        ) {
            Ok(guard) => guard,
            Err(error) if matches!(error.kind(), ErrorKind::Win32(_) | ErrorKind::Unavailable) => {
                // Locked-down registry/service accounts can reject HKCU writes.
                eprintln!("skipped toast activation registry test on this session: {error}");
                return;
            }
            Err(error) => panic!("register toast activation: {error}"),
        };
        assert!(guard.is_registered());
        assert_eq!(guard.app_user_model_id(), app_id);
        assert_eq!(guard.clsid(), canonical);
        let registered = query_toast_activation(&app_id, &clsid)
            .expect("query registered")
            .expect("registration exists");
        assert_eq!(
            registered,
            RegisteredToastActivator {
                local_server32: Some("C:\\TrelTest\\app.exe".to_string()),
                custom_activator: Some(canonical.clone()),
                display_name: Some("Trel Test".to_string()),
            }
        );
        guard.unregister().expect("unregister");
        assert_eq!(
            query_toast_activation(&app_id, &clsid).expect("query after cleanup"),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn registry_registration_restores_existing_values_on_drop() {
        let (app_id, clsid) = unique_test_ids();
        let canonical = canonical_clsid(&clsid).expect("clsid");
        let aumid_key = format!("{AUMID_ROOT}\\{app_id}");
        if registry_set_string(&aumid_key, "CustomActivator", "old-clsid").is_err() {
            return;
        }
        {
            let guard = register_toast_activation(&app_id, &clsid, "C:\\new.exe", None)
                .expect("overwrite existing");
            let current = query_toast_activation(&app_id, &clsid)
                .expect("query")
                .expect("present");
            assert_eq!(
                current.custom_activator.as_deref(),
                Some(canonical.as_str())
            );
            assert_eq!(current.local_server32.as_deref(), Some("C:\\new.exe"));
            drop(guard);
        }
        // Existing values are restored; the CLSID key created by the guard is gone.
        let restored = query_toast_activation(&app_id, &clsid)
            .expect("query restored")
            .expect("existing value remains");
        assert_eq!(restored.custom_activator.as_deref(), Some("old-clsid"));
        assert_eq!(restored.local_server32, None);
        assert_eq!(
            registry_query_string(&format!("{CLSID_ROOT}\\{canonical}\\LocalServer32"), "")
                .expect("query clsid"),
            None
        );
        let _ = registry_delete_tree(&aumid_key);
    }

    #[cfg(windows)]
    #[test]
    fn com_activate_records_queue_callback_and_user_input() {
        use std::sync::Mutex as StdMutex;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Notifications::NOTIFICATION_USER_INPUT_DATA;

        let observed = Arc::new(StdMutex::new(Vec::<ToastActivation>::new()));
        let observed_for_callback = Arc::clone(&observed);
        let activator = ToastActivator::new(move |activation| {
            observed_for_callback
                .lock()
                .expect("observed lock")
                .push(activation);
        })
        .expect("activator");
        let com = activator.com_object();
        let app: Vec<u16> = "Trel.Test.App".encode_utf16().chain(Some(0)).collect();
        let args: Vec<u16> = "action=open&id=7&note=hi%20there"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let key: Vec<u16> = "input".encode_utf16().chain(Some(0)).collect();
        let value: Vec<u16> = "typed".encode_utf16().chain(Some(0)).collect();
        let data = [NOTIFICATION_USER_INPUT_DATA {
            Key: PCWSTR(key.as_ptr()),
            Value: PCWSTR(value.as_ptr()),
        }];
        unsafe {
            com.Activate(PCWSTR(app.as_ptr()), PCWSTR(args.as_ptr()), &data)
                .expect("Activate");
        }
        let expected = ToastActivation {
            app_user_model_id: "Trel.Test.App".to_string(),
            arguments: "action=open&id=7&note=hi%20there".to_string(),
            user_input: vec![("input".to_string(), "typed".to_string())],
        };
        assert_eq!(activator.pending_len(), 1);
        assert_eq!(activator.drain(), vec![expected.clone()]);
        assert_eq!(*observed.lock().expect("observed lock"), vec![expected]);
        // Null user-input pointer with count 0 is accepted.
        unsafe {
            com.Activate(PCWSTR(app.as_ptr()), PCWSTR(args.as_ptr()), &[])
                .expect("Activate empty input");
        }
        let drained = activator.drain();
        assert_eq!(drained.len(), 1);
        assert!(drained[0].user_input.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn activity_server_registers_and_revokes_class_object() {
        use windows::core::PCWSTR;

        let (_, clsid) = unique_test_ids();
        let server = match ToastActivatorServer::start(&clsid, |_| {}) {
            Ok(server) => server,
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::HResult(_) | ErrorKind::Win32(_) | ErrorKind::Unavailable
                ) =>
            {
                eprintln!("skipped toast activator COM server test on this session: {error}");
                return;
            }
            Err(error) => panic!("start toast activator server: {error}"),
        };
        let com = server.com_object();
        let app: Vec<u16> = "Trel.Test.Server".encode_utf16().chain(Some(0)).collect();
        let args: Vec<u16> = "action=server".encode_utf16().chain(Some(0)).collect();
        unsafe {
            com.Activate(PCWSTR(app.as_ptr()), PCWSTR(args.as_ptr()), &[])
                .expect("Activate");
        }
        let drained = server.drain();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].arguments, "action=server");
        assert_eq!(server.activator().pending_len(), 0);
        drop(server);
    }
}
