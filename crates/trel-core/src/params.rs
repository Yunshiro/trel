//! Typed parameter extraction helpers for generated `invoke` parsers.

use crate::{Date, UserError, Uuid};
use serde_json::{json, Value};

fn type_err(key: &str, expected: &str, got: &Value) -> UserError {
    UserError::invalid_input(format!("`{key}` must be {expected}"))
        .with_field(key)
        .with_details(json!({ "expected": expected, "got": got }))
}

/// Returns the value for `key` unless it is missing or JSON `null`.
pub fn present<'a>(input: &'a Value, key: &str) -> Option<&'a Value> {
    input
        .as_object()
        .and_then(|m| m.get(key))
        .filter(|v| !v.is_null())
}

pub fn req_str(input: &Value, key: &str) -> Result<String, UserError> {
    match present(input, key) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(other) => Err(type_err(key, "a string", other)),
        None => {
            Err(UserError::invalid_input(format!("missing required field `{key}`")).with_field(key))
        }
    }
}

pub fn opt_str(input: &Value, key: &str) -> Result<Option<String>, UserError> {
    match present(input, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => Err(type_err(key, "a string", other)),
    }
}

pub fn req_uuid(input: &Value, key: &str) -> Result<Uuid, UserError> {
    match present(input, key) {
        Some(Value::String(s)) => Uuid::parse_str(s)
            .ok_or_else(|| type_err(key, "a UUID string", &Value::String(s.clone()))),
        Some(other) => Err(type_err(key, "a UUID string", other)),
        None => {
            Err(UserError::invalid_input(format!("missing required field `{key}`")).with_field(key))
        }
    }
}

pub fn opt_uuid(input: &Value, key: &str) -> Result<Option<Uuid>, UserError> {
    match present(input, key) {
        None => Ok(None),
        Some(Value::String(s)) => {
            Ok(Some(Uuid::parse_str(s).ok_or_else(|| {
                type_err(key, "a UUID string", &Value::String(s.clone()))
            })?))
        }
        Some(other) => Err(type_err(key, "a UUID string", other)),
    }
}

pub fn req_uuid_list(input: &Value, key: &str) -> Result<Vec<Uuid>, UserError> {
    match present(input, key) {
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                match item {
                    Value::String(s) => out.push(Uuid::parse_str(s).ok_or_else(|| {
                        UserError::invalid_input(format!("`{key}[{i}]` must be a UUID string"))
                            .with_field(key)
                    })?),
                    other => return Err(type_err(key, "an array of UUID strings", other)),
                }
            }
            Ok(out)
        }
        Some(other) => Err(type_err(key, "an array of UUID strings", other)),
        None => {
            Err(UserError::invalid_input(format!("missing required field `{key}`")).with_field(key))
        }
    }
}

pub fn opt_uuid_list(input: &Value, key: &str) -> Result<Option<Vec<Uuid>>, UserError> {
    match present(input, key) {
        None => Ok(None),
        Some(_) => Ok(Some(req_uuid_list(input, key)?)),
    }
}

pub fn opt_bool(input: &Value, key: &str) -> Result<Option<bool>, UserError> {
    match present(input, key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(other) => Err(type_err(key, "a boolean", other)),
    }
}

/// Distinguishes missing (`None`), `null` (`Some(None)`) and a value (`Some(Some(v))`).
pub fn opt_bool_patch(input: &Value, key: &str) -> Result<Option<Option<bool>>, UserError> {
    match input.as_object().and_then(|m| m.get(key)) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::Bool(b)) => Ok(Some(Some(*b))),
        Some(other) => Err(type_err(key, "a boolean or null", other)),
    }
}

pub fn req_date(input: &Value, key: &str) -> Result<Date, UserError> {
    match present(input, key) {
        Some(Value::String(s)) => Date::parse(s).ok_or_else(|| {
            type_err(
                key,
                "a date in YYYY-MM-DD format",
                &Value::String(s.clone()),
            )
        }),
        Some(other) => Err(type_err(key, "a date string (YYYY-MM-DD)", other)),
        None => {
            Err(UserError::invalid_input(format!("missing required field `{key}`")).with_field(key))
        }
    }
}

pub fn opt_date(input: &Value, key: &str) -> Result<Option<Date>, UserError> {
    match present(input, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(Date::parse(s).ok_or_else(|| {
            type_err(
                key,
                "a date in YYYY-MM-DD format",
                &Value::String(s.clone()),
            )
        })?)),
        Some(other) => Err(type_err(key, "a date string (YYYY-MM-DD)", other)),
    }
}

/// Distinguishes missing, `null` (clear) and a date value.
pub fn opt_date_patch(input: &Value, key: &str) -> Result<Option<Option<Date>>, UserError> {
    match input.as_object().and_then(|m| m.get(key)) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => Ok(Some(Some(Date::parse(s).ok_or_else(|| {
            type_err(
                key,
                "a date in YYYY-MM-DD format",
                &Value::String(s.clone()),
            )
        })?))),
        Some(other) => Err(type_err(key, "a date string or null", other)),
    }
}

pub fn req_enum<T>(
    input: &Value,
    key: &str,
    parse: fn(&str) -> Option<T>,
    allowed: &str,
) -> Result<T, UserError> {
    match present(input, key) {
        Some(Value::String(s)) => parse(s).ok_or_else(|| {
            UserError::invalid_input(format!("`{key}` must be one of: {allowed}")).with_field(key)
        }),
        Some(other) => Err(type_err(key, "a string", other)),
        None => {
            Err(UserError::invalid_input(format!("missing required field `{key}`")).with_field(key))
        }
    }
}

pub fn opt_enum<T>(
    input: &Value,
    key: &str,
    parse: fn(&str) -> Option<T>,
    allowed: &str,
) -> Result<Option<T>, UserError> {
    match present(input, key) {
        None => Ok(None),
        Some(Value::String(s)) => parse(s).map(Some).ok_or_else(|| {
            UserError::invalid_input(format!("`{key}` must be one of: {allowed}")).with_field(key)
        }),
        Some(other) => Err(type_err(key, "a string", other)),
    }
}

/// Distinguishes missing, `null` (clear) and a variant value.
pub fn opt_enum_patch<T>(
    input: &Value,
    key: &str,
    parse: fn(&str) -> Option<T>,
    allowed: &str,
) -> Result<Option<Option<T>>, UserError> {
    match input.as_object().and_then(|m| m.get(key)) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => parse(s).map(|v| Some(Some(v))).ok_or_else(|| {
            UserError::invalid_input(format!("`{key}` must be one of: {allowed}, or null"))
                .with_field(key)
        }),
        Some(other) => Err(type_err(key, "a string or null", other)),
    }
}
