use crate::Gen;
use serde_json::{json, Map, Value};
use trel_core::{Confirm, IntentSpec, Risk};
use trel_spec::FieldType;

/// Renders a JSON value as a Rust token tree accepted by `serde_json::json!`.
pub fn json_expr(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(json_expr).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(map) => format!(
            "{{ {} }}",
            map.iter()
                .map(|(k, v)| format!(
                    "{}: {}",
                    serde_json::to_string(k).unwrap_or_default(),
                    json_expr(v)
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

pub fn field_schema(g: &Gen, ty: &FieldType) -> Value {
    match ty {
        FieldType::Uuid => json!({ "type": "string", "format": "uuid" }),
        FieldType::Bool => json!({ "type": "boolean" }),
        FieldType::Date => {
            json!({ "type": "string", "format": "date", "description": "YYYY-MM-DD" })
        }
        FieldType::Text { min, max } => {
            let mut m = Map::new();
            m.insert("type".into(), json!("string"));
            if let Some(a) = min {
                if *a > 0 {
                    m.insert("minLength".into(), json!(a));
                }
            }
            if let Some(b) = max {
                m.insert("maxLength".into(), json!(b));
            }
            Value::Object(m)
        }
        FieldType::Enum(name) => {
            let variants = &g.enums[name].variants;
            json!({ "enum": variants })
        }
        FieldType::Optional(inner) => match inner.as_ref() {
            FieldType::Date => {
                json!({ "type": ["string", "null"], "format": "date", "description": "YYYY-MM-DD" })
            }
            FieldType::Enum(name) => {
                let mut variants: Vec<Value> = g.enums[name]
                    .variants
                    .iter()
                    .map(|v| Value::String(v.clone()))
                    .collect();
                variants.push(Value::Null);
                json!({ "enum": variants })
            }
            FieldType::Bool => json!({ "type": ["boolean", "null"] }),
            FieldType::Uuid => json!({ "type": ["string", "null"], "format": "uuid" }),
            FieldType::Text { min, max } => {
                let mut m = Map::new();
                m.insert("type".into(), json!(["string", "null"]));
                if let Some(a) = min {
                    if *a > 0 {
                        m.insert("minLength".into(), json!(a));
                    }
                }
                if let Some(b) = max {
                    m.insert("maxLength".into(), json!(b));
                }
                Value::Object(m)
            }
            FieldType::Optional(inner) => field_schema(g, inner),
        },
    }
}

fn with_capability(spec: IntentSpec, capability: &Option<String>) -> IntentSpec {
    match capability {
        Some(capability) => spec.capability(capability.clone()),
        None => spec,
    }
}

/// Builds the capability manifest for the generated app. Order: declared intents in spec
/// order, then built-in pattern intents (toggle, set_filter, sort, select).
pub fn capabilities(g: &Gen) -> Vec<IntentSpec> {
    let mut out = Vec::new();
    let screen = &g.screen;
    let snake = &g.screen_snake;
    let maps = |name: &str| format!("screens.{}#{name}", screen.name);

    if let Some(decl) = g.create {
        let mut props = Map::new();
        let mut required = Vec::new();
        for f in &g.editable_fields {
            let mut schema = field_schema(g, &f.ty);
            match &f.ty {
                FieldType::Enum(name) => {
                    if let Some(obj) = schema.as_object_mut() {
                        obj.insert("default".into(), json!(g.enums[name].default_variant()));
                    }
                }
                FieldType::Bool => {
                    if let Some(obj) = schema.as_object_mut() {
                        obj.insert("default".into(), json!(false));
                    }
                }
                FieldType::Text { .. } | FieldType::Date => required.push(f.name.clone()),
                _ => {}
            }
            props.insert(f.name.clone(), schema);
        }
        let schema = json!({
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false,
        });
        out.push(
            with_capability(
                IntentSpec::new(
                    format!("{snake}_create"),
                    decl.title.clone(),
                    format!("{} in the {} list.", decl.title, screen.name),
                )
                .schema(schema)
                .risk(decl.risk)
                .confirm(decl.confirm)
                .undoable(decl.undoable),
                &decl.capability,
            )
            .maps_to(maps("create")),
        );
    }

    if let Some(decl) = g.edit {
        let mut props = Map::new();
        props.insert(
            "id".into(),
            json!({ "type": "string", "format": "uuid", "description": format!("{} id", g.record.name) }),
        );
        for f in &g.editable_fields {
            props.insert(f.name.clone(), field_schema(g, &f.ty));
        }
        let schema = json!({
            "type": "object",
            "properties": props,
            "required": ["id"],
            "additionalProperties": false,
        });
        out.push(
            with_capability(
                IntentSpec::new(
                    format!("{snake}_edit"),
                    decl.title.clone(),
                    format!(
                        "Edit fields of an existing {}. Omitted fields keep their current value.",
                        g.noun()
                    ),
                )
                .schema(schema)
                .risk(decl.risk)
                .confirm(decl.confirm)
                .undoable(decl.undoable),
                &decl.capability,
            )
            .maps_to(maps("edit")),
        );
    }

    let ids_schema = json!({
        "type": "object",
        "properties": {
            "ids": {
                "type": "array",
                "items": { "type": "string", "format": "uuid" },
                "description": format!("{} ids; defaults to the current selection", g.record.name)
            }
        },
        "additionalProperties": false,
    });

    if let Some(decl) = g.complete {
        out.push(
            with_capability(
                IntentSpec::new(
                    format!("{snake}_complete"),
                    decl.title.clone(),
                    format!(
                        "Mark the selected {} (or explicit ids) as done.",
                        g.plural()
                    ),
                )
                .schema(ids_schema.clone())
                .risk(decl.risk)
                .confirm(decl.confirm)
                .undoable(decl.undoable),
                &decl.capability,
            )
            .maps_to(maps("complete")),
        );
    }

    if let Some(decl) = g.delete {
        out.push(
            with_capability(
                IntentSpec::new(
                    format!("{snake}_delete"),
                    decl.title.clone(),
                    format!(
                        "Delete the selected {} (or explicit ids). Undoable with `trel undo`.",
                        g.plural()
                    ),
                )
                .schema(ids_schema)
                .risk(decl.risk)
                .confirm(decl.confirm)
                .undoable(decl.undoable),
                &decl.capability,
            )
            .maps_to(maps("delete")),
        );
    }

    if let Some(bool_col) = g.bool_col {
        out.push(
            IntentSpec::new(
                format!("{snake}_toggle"),
                format!("Toggle {}", to_display(&bool_col.name)),
                format!("Flip the `{}` checkbox of a {}.", bool_col.name, g.noun()),
            )
            .schema(json!({
                "type": "object",
                "properties": { "id": { "type": "string", "format": "uuid" } },
                "required": ["id"],
                "additionalProperties": false,
            }))
            .risk(Risk::Write)
            .confirm(Confirm::Never)
            .undoable(true)
            .maps_to(maps("toggle")),
        );
    }

    if !g.filter_cols.is_empty() {
        let mut props = Map::new();
        for f in &g.filter_cols {
            let schema = match &f.ty {
                FieldType::Bool => json!({ "type": ["boolean", "null"] }),
                FieldType::Enum(name) => {
                    let mut variants: Vec<Value> = g.enums[name]
                        .variants
                        .iter()
                        .map(|v| Value::String(v.clone()))
                        .collect();
                    variants.push(Value::Null);
                    json!({ "enum": variants })
                }
                _ => json!({}),
            };
            props.insert(f.name.clone(), schema);
        }
        out.push(
            IntentSpec::new(
                format!("{snake}_set_filter"),
                "Set filters",
                "Change table filters. Omitted fields keep their value; `null` clears a filter.",
            )
            .schema(json!({
                "type": "object",
                "properties": props,
                "additionalProperties": false,
            }))
            .risk(Risk::Read)
            .confirm(Confirm::Never)
            .undoable(false)
            .maps_to(maps("set_filter")),
        );
    }

    if !g.sort_cols.is_empty() {
        let columns: Vec<&str> = g.sort_cols.iter().map(|f| f.name.as_str()).collect();
        out.push(
            IntentSpec::new(
                format!("{snake}_sort"),
                "Sort rows",
                "Sort rows by a column. Omit `direction` to toggle asc/desc on the current column.",
            )
            .schema(json!({
                "type": "object",
                "properties": {
                    "column": { "enum": columns },
                    "direction": { "enum": ["asc", "desc"] }
                },
                "required": ["column"],
                "additionalProperties": false,
            }))
            .risk(Risk::Read)
            .confirm(Confirm::Never)
            .undoable(false)
            .maps_to(maps("sort")),
        );
    }

    out.push(
        IntentSpec::new(
            format!("{snake}_select"),
            "Select rows",
            "Replace the row selection with the given ids.",
        )
        .schema(json!({
            "type": "object",
            "properties": {
                "ids": {
                    "type": "array",
                    "items": { "type": "string", "format": "uuid" }
                }
            },
            "required": ["ids"],
            "additionalProperties": false,
        }))
        .risk(Risk::Read)
        .confirm(Confirm::Never)
        .undoable(false)
        .maps_to(maps("select")),
    );

    out
}

fn to_display(field: &str) -> String {
    field
        .split('_')
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => format!("{}{}", f.to_ascii_uppercase(), c.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn manifest_json(g: &Gen) -> String {
    let caps = capabilities(g);
    let manifest = json!({
        "app": g.spec.app.name,
        "screen": g.screen.name,
        "route": g.screen.route,
        "specHash": g.hash,
        "intents": caps,
    });
    let mut text = serde_json::to_string_pretty(&manifest).unwrap_or_default();
    text.push('\n');
    text
}
