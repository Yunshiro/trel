use crate::{rs_str, Gen};
use std::fmt::Write;

/// Emits `src/generated/store.rs` for specs using a persistent store (`app.store = "sqlite"`).
///
/// The generated module converts between the typed record and the generic `Store` trait.
/// `app.rs` wires these helpers into the `App` store hooks (`load_from_store` /
/// `save_to_store`) and `AppInit::store_config`.
pub fn emit(g: &Gen) -> String {
    let binding = g
        .store
        .as_ref()
        .expect("store_emit requires a persistent store binding");
    let record = &g.record.name;
    let collection = &binding.collection;
    let noun = g.noun();
    let path_expr = match binding.path.as_deref() {
        Some(path) => format!("Some({}.to_string())", rs_str(path)),
        None => "None".to_string(),
    };

    let mut s = String::new();
    s.push_str(&g.header);
    let _ = writeln!(
        s,
        "//! Persistent store binding for `{}` (`app.store = \"sqlite\"`).\n//!\n//! Rows are stored in collection `{}` as JSON objects in insertion order. The runtime\n//! calls the generated `App::load_from_store` / `App::save_to_store` hooks; these helpers\n//! convert between `{}` and the generic `Store` trait.",
        g.screen.name, collection, record
    );
    let _ = writeln!(s, "use super::types::{};", record);
    let _ = writeln!(s, "use trel::prelude::*;\n");

    let _ = writeln!(s, "/// Collection name in the persistent store.");
    let _ = writeln!(s, "pub const COLLECTION: &str = {};\n", rs_str(collection));

    let _ = writeln!(s, "/// Store configuration declared by `app.toml`.");
    let _ = writeln!(s, "///\n/// The relative path is resolved against the project directory when the session opens;\n/// `TREL_STORE_PATH` overrides it at runtime.");
    let _ = writeln!(s, "pub fn store_config() -> StoreConfig {{");
    let _ = writeln!(
        s,
        "    StoreConfig {{ backend: StoreBackend::Sqlite, path: {} }}",
        path_expr
    );
    let _ = writeln!(s, "}}\n");

    let _ = writeln!(
        s,
        "/// Loads persisted `{record}` rows in stored order. Returns `None` when collection\n/// `{collection}` has never been written (a fresh store)."
    );
    let _ = writeln!(
        s,
        "pub fn load_items(store: &mut dyn Store) -> Result<Option<Vec<{record}>>, UserError> {{"
    );
    let _ = writeln!(
        s,
        "    let Some(rows) = store.load_rows(COLLECTION).map_err(store_error)? else {{"
    );
    let _ = writeln!(s, "        return Ok(None);");
    let _ = writeln!(s, "    }};");
    let _ = writeln!(s, "    let mut items = Vec::with_capacity(rows.len());");
    let _ = writeln!(s, "    for row in rows {{");
    let _ = writeln!(
        s,
        "        let item: {record} = serde_json::from_value(row).map_err(|error| {{"
    );
    let _ = writeln!(
        s,
        "            UserError::new(\"store/corrupt\", format!(\"invalid {noun} row in store collection `{{}}`: {{error}}\", COLLECTION))"
    );
    let _ = writeln!(s, "        }})?;");
    let _ = writeln!(s, "        items.push(item);");
    let _ = writeln!(s, "    }}");
    let _ = writeln!(s, "    Ok(Some(items))");
    let _ = writeln!(s, "}}\n");

    let _ = writeln!(
        s,
        "/// Persists `items` to the store atomically, preserving their order."
    );
    let _ = writeln!(
        s,
        "pub fn save_items(store: &mut dyn Store, items: &[{record}]) -> Result<(), UserError> {{"
    );
    let _ = writeln!(s, "    let rows = items");
    let _ = writeln!(s, "        .iter()");
    let _ = writeln!(s, "        .map(serde_json::to_value)");
    let _ = writeln!(s, "        .collect::<Result<Vec<_>, _>>()");
    let _ = writeln!(
        s,
        "        .map_err(|error| UserError::new(\"store/error\", format!(\"cannot serialize {noun} row: {{error}}\")))?;"
    );
    let _ = writeln!(
        s,
        "    store.save_rows(COLLECTION, &rows).map_err(store_error)"
    );
    let _ = writeln!(s, "}}\n");

    let _ = writeln!(s, "fn store_error(error: StoreError) -> UserError {{");
    let _ = writeln!(
        s,
        "    UserError::new(\"store/error\", format!(\"store error: {{error}}\"))"
    );
    let _ = writeln!(s, "}}");
    s
}
