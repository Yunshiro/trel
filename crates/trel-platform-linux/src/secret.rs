//! Secret storage through the libsecret `secret-tool` command bridge.
//!
//! [`secret_store`], [`secret_load`], [`secret_load_string`] and
//! [`secret_delete`] mirror the macOS Keychain API using the FreeDesktop
//! Secret Service protocol. Inputs are validated with the same limits as the
//! macOS crate: non-empty service/account fields of at most 255 characters
//! without control characters, and non-empty secrets of at most 64 KiB.
//!
//! On Linux the implementation invokes `secret-tool` (from libsecret) directly
//! with an argument array (never a shell) and a bounded timeout, passing the
//! secret to `secret-tool store` on stdin. The tool talks to the session bus
//! (`org.freedesktop.secrets`), so a Secret Service provider such as
//! gnome-keyring or KWallet must be running and unlocked. A missing tool,
//! missing bus/provider or failed exit maps to
//! [`crate::ErrorKind::Unavailable`]; a missing item maps to
//! [`crate::ErrorKind::NotFound`].
//!
//! `secret-tool` is line-oriented: `secret-tool lookup` appends a trailing
//! newline, which [`secret_load`] strips. Secrets whose value itself ends in
//! `\n` therefore do not round-trip byte-exactly through this bridge. Items
//! are keyed by the attributes `service` and `account` and stored with the
//! label `Trel secret`. [`secret_delete`] performs a lookup first so deleting
//! a missing item reports [`crate::ErrorKind::NotFound`] like the macOS
//! Keychain implementation.
//!
//! On non-Linux targets valid input returns [`crate::ErrorKind::Unsupported`].

use crate::command::BackendStatus;
use crate::error::PlatformError;

/// Maximum service/account field length in Unicode scalar values.
pub const MAX_SECRET_FIELD_LEN: usize = 255;
/// Maximum secret length in bytes.
pub const MAX_SECRET_LEN: usize = 64 * 1024;

/// Returns a static snapshot of the `secret-tool` backend.
///
/// `available` is `true` when `secret-tool` is an executable file on `PATH`;
/// storage still requires a D-Bus Secret Service provider.
pub fn backend_status() -> BackendStatus {
    #[cfg(target_os = "linux")]
    {
        if crate::command::tool_available("secret-tool") {
            BackendStatus {
                available: true,
                backend: "secret-tool",
                detail: "secret-tool found on PATH; storage requires a D-Bus Secret Service provider (gnome-keyring/KWallet)",
            }
        } else {
            BackendStatus {
                available: false,
                backend: "secret-tool",
                detail: "secret-tool is not installed on PATH (install libsecret-tools/libsecret)",
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        BackendStatus {
            available: false,
            backend: "none",
            detail: "secret storage is only implemented on Linux in this crate",
        }
    }
}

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
    if value.chars().count() > MAX_SECRET_FIELD_LEN {
        return Err(PlatformError::invalid_input(
            operation,
            format!("{field} must be at most {MAX_SECRET_FIELD_LEN} characters"),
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
    if secret.len() > MAX_SECRET_LEN {
        return Err(PlatformError::invalid_input(
            operation,
            format!("secret must be at most {MAX_SECRET_LEN} bytes"),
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

/// Stores (or replaces) the secret for `(service, account)` in the Secret
/// Service via `secret-tool store`, passing the secret bytes on stdin.
pub fn secret_store(
    service: &str,
    account: &str,
    secret: impl AsRef<[u8]>,
) -> Result<(), PlatformError> {
    let secret = secret.as_ref();
    validate_service_account("secret_store", service, account)?;
    validate_secret("secret_store", secret)?;
    #[cfg(target_os = "linux")]
    {
        let args = vec![
            "store".to_string(),
            "--label=Trel secret".to_string(),
            "service".to_string(),
            service.to_string(),
            "account".to_string(),
            account.to_string(),
        ];
        let output = crate::command::run_tool(
            "secret_store",
            "secret-tool",
            &args,
            Some(secret),
            crate::command::DEFAULT_TIMEOUT_MS,
        )?;
        if output.success {
            Ok(())
        } else {
            Err(output.unavailable("secret_store", "secret-tool"))
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (service, account, secret);
        Err(PlatformError::unsupported("secret_store"))
    }
}

/// Loads the secret bytes for `(service, account)` via `secret-tool lookup`.
///
/// A single trailing newline appended by `secret-tool` is stripped. Returns
/// [`crate::ErrorKind::NotFound`] when no matching item exists.
pub fn secret_load(service: &str, account: &str) -> Result<Vec<u8>, PlatformError> {
    validate_service_account("secret_load", service, account)?;
    #[cfg(target_os = "linux")]
    {
        let args = vec![
            "lookup".to_string(),
            "service".to_string(),
            service.to_string(),
            "account".to_string(),
            account.to_string(),
        ];
        let output = crate::command::run_tool(
            "secret_load",
            "secret-tool",
            &args,
            None,
            crate::command::DEFAULT_TIMEOUT_MS,
        )?;
        if !output.success {
            let detail = output.detail();
            let lower = detail.to_ascii_lowercase();
            let missing = output.code == Some(1)
                && (output.stderr.iter().all(u8::is_ascii_whitespace)
                    || lower.contains("not found")
                    || lower.contains("no such secret")
                    || lower.contains("could not find"));
            if missing {
                return Err(PlatformError::not_found(
                    "secret_load",
                    "no matching secret item was found",
                ));
            }
            return Err(output.unavailable("secret_load", "secret-tool"));
        }
        if output.stdout.len() > MAX_SECRET_LEN + 1 {
            return Err(PlatformError::unavailable(
                "secret_load",
                format!("stored secret exceeds {MAX_SECRET_LEN} bytes"),
            ));
        }
        let mut bytes = output.stdout;
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }
        Ok(bytes)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (service, account);
        Err(PlatformError::unsupported("secret_load"))
    }
}

/// Loads the secret for `(service, account)` and decodes it as UTF-8.
pub fn secret_load_string(service: &str, account: &str) -> Result<String, PlatformError> {
    let bytes = secret_load(service, account)?;
    String::from_utf8(bytes).map_err(|_| {
        PlatformError::new(
            crate::error::ErrorKind::InvalidInput,
            "secret_load",
            "stored secret is not valid UTF-8",
        )
    })
}

/// Deletes the item for `(service, account)` via `secret-tool clear`.
///
/// A lookup runs first so a missing item reports
/// [`crate::ErrorKind::NotFound`] instead of silently succeeding.
pub fn secret_delete(service: &str, account: &str) -> Result<(), PlatformError> {
    validate_service_account("secret_delete", service, account)?;
    #[cfg(target_os = "linux")]
    {
        secret_load(service, account)?;
        let args = vec![
            "clear".to_string(),
            "service".to_string(),
            service.to_string(),
            "account".to_string(),
            account.to_string(),
        ];
        let output = crate::command::run_tool(
            "secret_delete",
            "secret-tool",
            &args,
            None,
            crate::command::DEFAULT_TIMEOUT_MS,
        )?;
        if output.success {
            Ok(())
        } else {
            let detail = output.detail();
            let lower = detail.to_ascii_lowercase();
            if lower.contains("not found") || lower.contains("no such secret") {
                Err(PlatformError::not_found(
                    "secret_delete",
                    "no matching secret item was found",
                ))
            } else {
                Err(output.unavailable("secret_delete", "secret-tool"))
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (service, account);
        Err(PlatformError::unsupported("secret_delete"))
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
            let error = secret_store(service, account, secret).unwrap_err();
            assert_eq!(
                error.kind(),
                &ErrorKind::InvalidInput,
                "service={service:?} account={account:?} secret_len={}",
                secret.len()
            );
        }
        let long_field = "a".repeat(MAX_SECRET_FIELD_LEN + 1);
        assert_eq!(
            secret_load(&long_field, "account").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        assert_eq!(
            secret_delete("service", &long_field).unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
        let long_secret = vec![1u8; MAX_SECRET_LEN + 1];
        assert_eq!(
            secret_store("service", "account", &long_secret)
                .unwrap_err()
                .kind(),
            &ErrorKind::InvalidInput
        );
        let max_field = "a".repeat(MAX_SECRET_FIELD_LEN);
        let max_account = "b".repeat(MAX_SECRET_FIELD_LEN);
        validate_service_account("secret_store", &max_field, &max_account)
            .expect("max-length fields are valid");
        validate_secret("secret_store", &vec![1u8; MAX_SECRET_LEN])
            .expect("max-length secret is valid");
        assert_eq!(
            secret_load_string("", "account").unwrap_err().kind(),
            &ErrorKind::InvalidInput
        );
    }

    #[test]
    fn backend_status_is_descriptive() {
        let status = backend_status();
        assert!(!status.backend.is_empty());
        assert!(!status.detail.is_empty());
        #[cfg(not(target_os = "linux"))]
        assert!(!status.available);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn operations_report_unsupported_off_linux() {
        assert_eq!(
            secret_store("service", "account", "secret")
                .unwrap_err()
                .kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            secret_load("service", "account").unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            secret_delete("service", "account").unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
        assert_eq!(
            secret_load_string("service", "account").unwrap_err().kind(),
            &ErrorKind::Unsupported
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn secret_roundtrip_when_available() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
        let service = format!("trel-platform-linux-test-{}-{suffix}", std::process::id());
        let account = "roundtrip";
        match secret_store(&service, account, b"secret-value") {
            Ok(()) => {
                let loaded = secret_load(&service, account).expect("load stored secret");
                assert_eq!(loaded, b"secret-value");
                assert_eq!(
                    secret_load_string(&service, account).expect("load string"),
                    "secret-value"
                );
                secret_store(&service, account, "updated").expect("update secret");
                assert_eq!(secret_load(&service, account).unwrap(), b"updated");
                secret_delete(&service, account).expect("delete secret");
                let missing = secret_load(&service, account).unwrap_err();
                assert_eq!(missing.kind(), &ErrorKind::NotFound);
                let delete_missing = secret_delete(&service, account).unwrap_err();
                assert_eq!(delete_missing.kind(), &ErrorKind::NotFound);
            }
            Err(error)
                if matches!(error.kind(), ErrorKind::Unavailable | ErrorKind::OsError(_)) =>
            {
                eprintln!("skipping secret roundtrip: {error}");
            }
            Err(error) => panic!("secret_store failed: {error}"),
        }
    }
}
