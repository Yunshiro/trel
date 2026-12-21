//! Minimal JSON Schema validator covering the subset emitted in capability manifests:
//! `type`, `enum`, `properties`, `required`, `additionalProperties`, `items`, `default`,
//! `minLength`/`maxLength`, `minimum`/`maximum`, `format: date|uuid`.

use serde_json::{json, Value};
use trel_core::{Date, UserError, Uuid};

pub fn validate_with_defaults(schema: &Value, value: &mut Value) -> Result<(), UserError> {
    check(schema, value, "")
}

fn pointer_join(pointer: &str, key: &str) -> String {
    format!("{pointer}/{key}")
}

fn field_name(pointer: &str) -> Option<String> {
    let trimmed = pointer.trim_start_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.replace('/', "."))
}

fn err(pointer: &str, expected: impl Into<String>) -> UserError {
    let expected = expected.into();
    let display = if pointer.is_empty() { "input" } else { pointer };
    let mut e = UserError::invalid_input(format!("{display}: expected {expected}"))
        .with_details(json!({ "pointer": pointer, "expected": expected }));
    if let Some(field) = field_name(pointer) {
        e = e.with_field(field);
    }
    e
}

fn type_matches(ty: &str, value: &Value) -> bool {
    match ty {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        _ => true,
    }
}

fn check(schema: &Value, value: &mut Value, pointer: &str) -> Result<(), UserError> {
    let Some(schema_obj) = schema.as_object() else {
        return Ok(());
    };

    // `type` may be a string or an array of strings.
    if let Some(ty) = schema_obj.get("type") {
        let allowed: Vec<&str> = match ty {
            Value::String(s) => vec![s.as_str()],
            Value::Array(items) => items.iter().filter_map(|v| v.as_str()).collect(),
            _ => Vec::new(),
        };
        if !allowed.is_empty() && !allowed.iter().any(|t| type_matches(t, value)) {
            return Err(err(pointer, allowed.join(" or ")));
        }
    }

    if let Some(Value::Array(variants)) = schema_obj.get("enum") {
        if !variants.iter().any(|v| v == value) {
            let expected: Vec<String> = variants.iter().map(|v| v.to_string()).collect();
            return Err(err(pointer, format!("one of {}", expected.join(", "))));
        }
    }

    if let Some(fmt) = schema_obj.get("format").and_then(|v| v.as_str()) {
        if let Some(s) = value.as_str() {
            match fmt {
                "date" if Date::parse(s).is_none() => {
                    return Err(err(pointer, "a date in YYYY-MM-DD format"));
                }
                "uuid" if Uuid::parse_str(s).is_none() => {
                    return Err(err(pointer, "a UUID string"));
                }
                _ => {}
            }
        }
    }

    if let Some(s) = value.as_str() {
        let len = s.chars().count();
        if let Some(min) = schema_obj.get("minLength").and_then(|v| v.as_u64()) {
            if (len as u64) < min {
                return Err(err(
                    pointer,
                    format!("a string of at least {min} characters"),
                ));
            }
        }
        if let Some(max) = schema_obj.get("maxLength").and_then(|v| v.as_u64()) {
            if (len as u64) > max {
                return Err(err(
                    pointer,
                    format!("a string of at most {max} characters"),
                ));
            }
        }
    }

    if let Some(n) = value.as_f64() {
        if let Some(min) = schema_obj.get("minimum").and_then(|v| v.as_f64()) {
            if n < min {
                return Err(err(pointer, format!("a number >= {min}")));
            }
        }
        if let Some(max) = schema_obj.get("maximum").and_then(|v| v.as_f64()) {
            if n > max {
                return Err(err(pointer, format!("a number <= {max}")));
            }
        }
    }

    if value.is_object() {
        let props = schema_obj.get("properties").and_then(|v| v.as_object());
        if let Some(required) = schema_obj.get("required").and_then(|v| v.as_array()) {
            for key in required.iter().filter_map(|v| v.as_str()) {
                let present = value
                    .as_object()
                    .map(|m| m.contains_key(key))
                    .unwrap_or(false);
                if !present {
                    return Err(err(&pointer_join(pointer, key), "a required property"));
                }
            }
        }
        let mut defaults: Vec<(String, Value)> = Vec::new();
        if let Some(props) = props {
            for (key, prop_schema) in props {
                let child_pointer = pointer_join(pointer, key);
                let existing = value.as_object().and_then(|m| m.get(key)).cloned();
                match existing {
                    None => {
                        if let Some(default) = prop_schema.get("default") {
                            defaults.push((key.clone(), default.clone()));
                        }
                    }
                    Some(mut child) => {
                        check(prop_schema, &mut child, &child_pointer)?;
                        if let Some(map) = value.as_object_mut() {
                            map.insert(key.clone(), child);
                        }
                    }
                }
            }
        }
        if let Some(map) = value.as_object_mut() {
            for (key, default) in defaults {
                map.insert(key, default);
            }
        }
        if schema_obj.get("additionalProperties") == Some(&Value::Bool(false)) {
            if let Some(map) = value.as_object() {
                for key in map.keys() {
                    let known = props.map(|p| p.contains_key(key)).unwrap_or(false);
                    if !known {
                        return Err(err(&pointer_join(pointer, key), "no additional properties"));
                    }
                }
            }
        }
    }

    if let Some(items_schema) = schema_obj.get("items") {
        if let Some(array) = value.as_array_mut() {
            for (i, item) in array.iter_mut().enumerate() {
                let child_pointer = pointer_join(pointer, &i.to_string());
                check(items_schema, item, &child_pointer)?;
            }
        }
    }

    Ok(())
}
