//! `trel-spec`: the `app.toml` fact model, validation with structured diagnostics, and
//! spec fingerprinting.

pub mod diagnostic;
pub mod explain;
pub mod model;
pub mod parse;
pub mod theme;

pub use diagnostic::{Diagnostic, Location, Severity};
pub use explain::{all_codes, explain, RuleDoc};
pub use model::*;
pub use parse::{load, parse_str};
pub use theme::{load_theme_file, resolve_theme_path, validate_theme_path};
pub use trel_core::{Confirm, Risk};
pub use trel_store::{validate_store_path, DEFAULT_STORE_PATH, STORE_PATH_ENV};

use sha2::{Digest, Sha256};

/// Short deterministic fingerprint of a validated spec (used in generated file headers).
pub fn spec_fingerprint(spec: &Spec) -> String {
    let canonical = serde_json::to_string(spec).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(16);
    for b in &digest[..8] {
        out.push_str(&format!("{b:02x}"));
    }
    out
}
