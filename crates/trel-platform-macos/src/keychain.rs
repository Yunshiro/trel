//! Generic-password Keychain storage via the Security framework.
//!
//! [`keychain_store`] adds or updates a generic-password item keyed by
//! `(service, account)`, [`keychain_load`] reads its secret bytes and
//! [`keychain_delete`] removes it. Inputs are validated before any Security
//! call; empty fields, over-long fields and control characters in
//! service/account are rejected, and secrets are limited to 64 KiB.
//!
//! On macOS the implementation uses raw CoreFoundation/Security FFI
//! (`SecItemAdd`/`SecItemUpdate`/`SecItemCopyMatching`/`SecItemDelete`).
//! `errSecItemNotFound` maps to [`crate::ErrorKind::NotFound`]; environment
//! failures such as locked keychains, user cancellation or missing
//! entitlements map to [`crate::ErrorKind::Unavailable`]; other `OSStatus`
//! values map to [`crate::ErrorKind::OsError`]. On non-macOS targets valid
//! input returns [`crate::ErrorKind::Unsupported`].

use crate::error::PlatformError;

/// Maximum service/account field length in Unicode scalar values.
pub const MAX_KEYCHAIN_FIELD_LEN: usize = 255;
/// Maximum secret length in bytes.
pub const MAX_KEYCHAIN_SECRET_LEN: usize = 64 * 1024;

fn validate_field(
    operation: &'static str,
    field: &'static str,
    value: &str,
) -> Result<(), PlatformError> {
    if value.trim().is_empty() {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must not be empty"),
        ));
    }
    if value.chars().count() > MAX_KEYCHAIN_FIELD_LEN {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must be at most {MAX_KEYCHAIN_FIELD_LEN} characters"),
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must not contain control characters"),
        ));
    }
    Ok(())
}

fn validate_secret(operation: &'static str, secret: &[u8]) -> Result<(), PlatformError> {
    if secret.is_empty() {
        return Err(PlatformError::invalid_input(
            operation,
            "secret must not be empty",
        ));
    }
    if secret.len() > MAX_KEYCHAIN_SECRET_LEN {
        return Err(PlatformError::invalid_input(
            operation,
            format!("secret must be at most {MAX_KEYCHAIN_SECRET_LEN} bytes"),
        ));
    }
    Ok(())
}

fn validate_service_account(
    operation: &'static str,
    service: &str,
    account: &str,
) -> Result<(), PlatformError> {
    validate_field(operation, "service", service)?;
    validate_field(operation, "account", account)
}

/// Stores (or replaces) the secret for `(service, account)` in the user's
/// Keychain as a generic-password item.
pub fn keychain_store(
    service: &str,
    account: &str,
    secret: impl AsRef<[u8]>,
) -> Result<(), PlatformError> {
    let secret = secret.as_ref();
    validate_service_account("keychain_store", service, account)?;
    validate_secret("keychain_store", secret)?;
    #[cfg(target_os = "macos")]
    {
        mac::store(service, account, secret)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, account, secret);
        Err(PlatformError::unsupported("keychain_store"))
    }
}

/// Loads the secret bytes for `(service, account)`.
///
/// Returns [`crate::ErrorKind::NotFound`] when no matching item exists.
pub fn keychain_load(service: &str, account: &str) -> Result<Vec<u8>, PlatformError> {
    validate_service_account("keychain_load", service, account)?;
    #[cfg(target_os = "macos")]
    {
        mac::load(service, account)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("keychain_load"))
    }
}

/// Loads the secret for `(service, account)` and decodes it as UTF-8.
pub fn keychain_load_string(service: &str, account: &str) -> Result<String, PlatformError> {
    let bytes = keychain_load(service, account)?;
    String::from_utf8(bytes).map_err(|_| {
        PlatformError::new(
            crate::error::ErrorKind::InvalidInput,
            "keychain_load",
            "stored keychain secret is not valid UTF-8",
        )
    })
}

/// Deletes the item for `(service, account)`.
///
/// Returns [`crate::ErrorKind::NotFound`] when no matching item exists.
pub fn keychain_delete(service: &str, account: &str) -> Result<(), PlatformError> {
    validate_service_account("keychain_delete", service, account)?;
    #[cfg(target_os = "macos")]
    {
        mac::delete(service, account)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(PlatformError::unsupported("keychain_delete"))
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;

    type CFTypeRef = *const c_void;
    type CFStringRef = CFTypeRef;
    type CFDataRef = CFTypeRef;
    type CFDictionaryRef = CFTypeRef;
    type CFAllocatorRef = *const c_void;
    type CFIndex = isize;
    type OSStatus = i32;

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    const ERR_SEC_SUCCESS: OSStatus = 0;
    const ERR_SEC_USER_CANCELED: OSStatus = -128;
    const ERR_SEC_NOT_AVAILABLE: OSStatus = -25291;
    const ERR_SEC_AUTH_FAILED: OSStatus = -25293;
    const ERR_SEC_NO_SUCH_KEYCHAIN: OSStatus = -25294;
    const ERR_SEC_INVALID_KEYCHAIN: OSStatus = -25295;
    const ERR_SEC_DUPLICATE_ITEM: OSStatus = -25299;
    const ERR_SEC_ITEM_NOT_FOUND: OSStatus = -25300;
    const ERR_SEC_NO_DEFAULT_KEYCHAIN: OSStatus = -25307;
    const ERR_SEC_INTERACTION_NOT_ALLOWED: OSStatus = -25308;
    const ERR_SEC_INTERACTION_REQUIRED: OSStatus = -25315;
    const ERR_SEC_DATA_NOT_AVAILABLE: OSStatus = -25316;
    const ERR_SEC_IN_DARK_WAKE: OSStatus = -25320;
    const ERR_SEC_MISSING_ENTITLEMENT: OSStatus = -34018;

    #[allow(non_upper_case_globals)]
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: CFTypeRef;
        static kCFTypeDictionaryKeyCallBacks: u8;
        static kCFTypeDictionaryValueCallBacks: u8;
        fn CFDictionaryCreate(
            allocator: CFAllocatorRef,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: CFIndex,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> CFDictionaryRef;
        fn CFRelease(cf: CFTypeRef);
        fn CFStringCreateWithBytes(
            allocator: CFAllocatorRef,
            bytes: *const u8,
            num_bytes: CFIndex,
            encoding: u32,
            is_external: u8,
        ) -> CFStringRef;
        fn CFDataCreate(allocator: CFAllocatorRef, bytes: *const u8, length: CFIndex) -> CFDataRef;
        fn CFDataGetBytePtr(data: CFDataRef) -> *const u8;
        fn CFDataGetLength(data: CFDataRef) -> CFIndex;
    }

    #[allow(non_upper_case_globals)]
    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecClass: CFStringRef;
        static kSecClassGenericPassword: CFStringRef;
        static kSecAttrService: CFStringRef;
        static kSecAttrAccount: CFStringRef;
        static kSecValueData: CFStringRef;
        static kSecReturnData: CFStringRef;
        static kSecMatchLimit: CFStringRef;
        static kSecMatchLimitOne: CFStringRef;
        fn SecItemAdd(attributes: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecItemCopyMatching(query: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecItemUpdate(query: CFDictionaryRef, attributes_to_update: CFDictionaryRef)
            -> OSStatus;
        fn SecItemDelete(query: CFDictionaryRef) -> OSStatus;
    }

    struct CfRef(CFTypeRef);

    impl Drop for CfRef {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CFRelease(self.0);
                }
            }
        }
    }

    fn cf_string(operation: &'static str, value: &str) -> Result<CfRef, PlatformError> {
        let string = unsafe {
            CFStringCreateWithBytes(
                ptr::null(),
                value.as_ptr(),
                value.len() as CFIndex,
                K_CF_STRING_ENCODING_UTF8,
                0,
            )
        };
        if string.is_null() {
            return Err(PlatformError::unavailable(
                operation,
                "failed to allocate Core Foundation string",
            ));
        }
        Ok(CfRef(string))
    }

    fn cf_data(operation: &'static str, bytes: &[u8]) -> Result<CfRef, PlatformError> {
        let data = unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as CFIndex) };
        if data.is_null() {
            return Err(PlatformError::unavailable(
                operation,
                "failed to allocate Core Foundation data",
            ));
        }
        Ok(CfRef(data))
    }

    fn cf_dictionary(
        operation: &'static str,
        keys: &[CFTypeRef],
        values: &[CFTypeRef],
    ) -> Result<CfRef, PlatformError> {
        if keys.len() != values.len() {
            return Err(PlatformError::unavailable(
                operation,
                "keychain dictionary key/value count mismatch",
            ));
        }
        let dictionary = unsafe {
            CFDictionaryCreate(
                ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                keys.len() as CFIndex,
                ptr::addr_of!(kCFTypeDictionaryKeyCallBacks).cast(),
                ptr::addr_of!(kCFTypeDictionaryValueCallBacks).cast(),
            )
        };
        if dictionary.is_null() {
            return Err(PlatformError::unavailable(
                operation,
                "failed to allocate Core Foundation dictionary",
            ));
        }
        Ok(CfRef(dictionary))
    }

    fn map_status(operation: &'static str, status: OSStatus) -> PlatformError {
        match status {
            ERR_SEC_ITEM_NOT_FOUND => {
                PlatformError::not_found(operation, "keychain item not found")
            }
            ERR_SEC_USER_CANCELED => {
                PlatformError::unavailable(operation, "keychain access was canceled by the user")
            }
            ERR_SEC_INTERACTION_NOT_ALLOWED => PlatformError::unavailable(
                operation,
                "keychain interaction is not allowed in this session",
            ),
            ERR_SEC_INTERACTION_REQUIRED => {
                PlatformError::unavailable(operation, "keychain interaction is required")
            }
            ERR_SEC_NOT_AVAILABLE
            | ERR_SEC_AUTH_FAILED
            | ERR_SEC_NO_SUCH_KEYCHAIN
            | ERR_SEC_INVALID_KEYCHAIN
            | ERR_SEC_NO_DEFAULT_KEYCHAIN
            | ERR_SEC_DATA_NOT_AVAILABLE
            | ERR_SEC_IN_DARK_WAKE
            | ERR_SEC_MISSING_ENTITLEMENT => PlatformError::unavailable(
                operation,
                format!("keychain unavailable (OSStatus {status})"),
            ),
            other => PlatformError::os_status(operation, other),
        }
    }

    fn item_query(
        operation: &'static str,
        service: &CfRef,
        account: &CfRef,
    ) -> Result<CfRef, PlatformError> {
        let keys = unsafe { [kSecClass, kSecAttrService, kSecAttrAccount] };
        let values = unsafe { [kSecClassGenericPassword, service.0, account.0] };
        cf_dictionary(operation, &keys, &values)
    }

    pub(super) fn store(service: &str, account: &str, secret: &[u8]) -> Result<(), PlatformError> {
        let operation = "keychain_store";
        let service_cf = cf_string(operation, service)?;
        let account_cf = cf_string(operation, account)?;
        let data_cf = cf_data(operation, secret)?;

        let keys = unsafe { [kSecClass, kSecAttrService, kSecAttrAccount, kSecValueData] };
        let values = unsafe {
            [
                kSecClassGenericPassword,
                service_cf.0,
                account_cf.0,
                data_cf.0,
            ]
        };
        let attributes = cf_dictionary(operation, &keys, &values)?;
        let status = unsafe { SecItemAdd(attributes.0, ptr::null_mut()) };
        if status == ERR_SEC_SUCCESS {
            return Ok(());
        }
        if status != ERR_SEC_DUPLICATE_ITEM {
            return Err(map_status(operation, status));
        }

        let query = item_query(operation, &service_cf, &account_cf)?;
        let update_keys = unsafe { [kSecValueData] };
        let update_values = [data_cf.0];
        let updates = cf_dictionary(operation, &update_keys, &update_values)?;
        let status = unsafe { SecItemUpdate(query.0, updates.0) };
        if status == ERR_SEC_SUCCESS {
            Ok(())
        } else {
            Err(map_status(operation, status))
        }
    }

    pub(super) fn load(service: &str, account: &str) -> Result<Vec<u8>, PlatformError> {
        let operation = "keychain_load";
        let service_cf = cf_string(operation, service)?;
        let account_cf = cf_string(operation, account)?;
        let keys = unsafe {
            [
                kSecClass,
                kSecAttrService,
                kSecAttrAccount,
                kSecReturnData,
                kSecMatchLimit,
            ]
        };
        let values = unsafe {
            [
                kSecClassGenericPassword,
                service_cf.0,
                account_cf.0,
                kCFBooleanTrue,
                kSecMatchLimitOne,
            ]
        };
        let query = cf_dictionary(operation, &keys, &values)?;
        let mut result: CFTypeRef = ptr::null();
        let status = unsafe { SecItemCopyMatching(query.0, &mut result as *mut CFTypeRef) };
        if status != ERR_SEC_SUCCESS {
            return Err(map_status(operation, status));
        }
        if result.is_null() {
            return Err(PlatformError::unavailable(
                operation,
                "keychain returned no result payload",
            ));
        }
        let data = CfRef(result);
        let data_ref = data.0;
        let len = unsafe { CFDataGetLength(data_ref) };
        if len < 0 {
            return Err(PlatformError::unavailable(
                operation,
                "keychain returned a negative data length",
            ));
        }
        if len == 0 {
            return Ok(Vec::new());
        }
        let ptr = unsafe { CFDataGetBytePtr(data_ref) };
        if ptr.is_null() {
            return Err(PlatformError::unavailable(
                operation,
                "keychain returned a null data buffer",
            ));
        }
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
        Ok(bytes.to_vec())
    }

    pub(super) fn delete(service: &str, account: &str) -> Result<(), PlatformError> {
        let operation = "keychain_delete";
        let service_cf = cf_string(operation, service)?;
        let account_cf = cf_string(operation, account)?;
        let query = item_query(operation, &service_cf, &account_cf)?;
        let status = unsafe { SecItemDelete(query.0) };
        if status == ERR_SEC_SUCCESS {
            Ok(())
        } else {
            Err(map_status(operation, status))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn rejects_empty_control_and_overlong_inputs() {
        for (service, account, secret) in [
            ("", "account", b"secret".as_slice()),
            ("   ", "account", b"secret".as_slice()),
            ("service", "", b"secret".as_slice()),
            ("service", "   ", b"secret".as_slice()),
            ("service\n", "account", b"secret".as_slice()),
            ("service", "ac\tcount", b"secret".as_slice()),
            ("service", "account", b"".as_slice()),
        ] {
            let error = keychain_store(service, account, secret).unwrap_err();
            assert_eq!(
                error.kind(),
                &ErrorKind::InvalidInput,
                "service={service:?} account={account:?} secret_len={}",
                secret.len()
            );
        }
        let long_field = "a".repeat(MAX_KEYCHAIN_FIELD_LEN + 1);
        assert_eq!(
            keychain_load(&long_field, "account").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            keychain_delete("service", &long_field).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let long_secret = vec![1u8; MAX_KEYCHAIN_SECRET_LEN + 1];
        assert_eq!(
            keychain_store("service", "account", &long_secret)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        let max_field = "a".repeat(MAX_KEYCHAIN_FIELD_LEN);
        let max_account = "b".repeat(MAX_KEYCHAIN_FIELD_LEN);
        validate_service_account("keychain_store", &max_field, &max_account)
            .expect("max-length fields are valid");
        validate_secret("keychain_store", &vec![1u8; MAX_KEYCHAIN_SECRET_LEN])
            .expect("max-length secret is valid");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn operations_report_unsupported_off_macos() {
        assert_eq!(
            keychain_store("service", "account", "secret")
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            keychain_load("service", "account").unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            keychain_delete("service", "account").unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            keychain_load_string("service", "account")
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keychain_roundtrip_when_available() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
        let service = format!("trel-platform-macos-test-{}-{suffix}", std::process::id());
        let account = "roundtrip";
        match keychain_store(&service, account, b"secret-value") {
            Ok(()) => {
                let loaded = keychain_load(&service, account).expect("load stored secret");
                assert_eq!(loaded, b"secret-value");
                assert_eq!(
                    keychain_load_string(&service, account).expect("load string"),
                    "secret-value"
                );
                keychain_store(&service, account, "updated").expect("update secret");
                assert_eq!(keychain_load(&service, account).unwrap(), b"updated");
                keychain_delete(&service, account).expect("delete secret");
                let missing = keychain_load(&service, account).unwrap_err();
                assert_eq!(missing.kind(), &ErrorKind::NotFound);
                let delete_missing = keychain_delete(&service, account).unwrap_err();
                assert_eq!(delete_missing.kind(), &ErrorKind::NotFound);
            }
            Err(error) if matches!(error.kind(), ErrorKind::Unavailable) => {
                eprintln!("skipping keychain roundtrip: {error}");
            }
            Err(error) => panic!("keychain_store failed: {error}"),
        }
    }
}
