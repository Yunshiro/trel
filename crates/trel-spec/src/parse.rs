use crate::diagnostic::{Diagnostic, Severity};
use crate::model::*;
use std::collections::BTreeMap;
use std::path::Path;
use toml::Value as Toml;
use trel_core::{Confirm, Risk};

const TOP_KEYS: &[&str] = &[
    "schema", "app", "types", "enums", "screens", "dialogs", "patterns",
];
const APP_KEYS: &[&str] = &["name", "theme", "store", "store_path", "session", "init"];
const TABLE_KEYS: &[&str] = &[
    "columns",
    "sortable",
    "filterable",
    "selectable",
    "bulk",
    "inline_edit",
];
const DIALOG_KEYS: &[&str] = &["pattern", "records", "fields", "open_from"];
const INTENT_KEYS: &[&str] = &[
    "title",
    "risk",
    "confirm",
    "undoable",
    "capability",
    "handler",
];
const MVP_INTENTS: &[&str] = &["create", "edit", "complete", "delete"];
const MVP_BULK: &[&str] = &["complete", "delete"];

pub fn load(path: &Path) -> Result<Spec, Vec<Diagnostic>> {
    let file = path.display().to_string();
    let source = std::fs::read_to_string(path).map_err(|e| {
        vec![Diagnostic::error(
            "TREL-SPEC-0002",
            format!("cannot read spec: {e}"),
            file.clone(),
            "",
        )]
    })?;
    let spec = parse_str(&source, &file)?;
    let project_dir = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if let Some(theme) = &spec.app.theme {
        if let Err(reason) = crate::theme::load_theme_file(project_dir, theme) {
            let mut diag = Diagnostic::error("TREL-SPEC-0013", reason, file, "/app/theme");
            diag.expected = Some(
                "a valid theme TOML file inside the project (including safe dark tokens and extension keys), or remove `theme` to use the built-in light/dark tokens"
                    .to_string(),
            );
            return Err(vec![diag]);
        }
    }
    if spec.app.store.as_deref() == Some("sqlite") {
        let configured = spec.app.store_path.as_deref();
        if let Err(error) =
            trel_store::resolve_store_path_with_override(project_dir, configured, None)
        {
            let pointer = if configured.is_some() {
                "/app/store_path"
            } else {
                "/app/store"
            };
            let mut diag = Diagnostic::error("TREL-SPEC-0014", error.to_string(), file, pointer);
            diag.expected = Some(
                "a project-relative `.sqlite3`, `.sqlite` or `.db` path inside the project (no absolute paths, `..` components or escaping symlinks), or remove `store_path` to use `.trel/store.sqlite3`"
                    .to_string(),
            );
            return Err(vec![diag]);
        }
    }
    Ok(spec)
}

pub fn parse_str(source: &str, file: &str) -> Result<Spec, Vec<Diagnostic>> {
    let root: Toml = match toml::from_str(source) {
        Ok(v) => v,
        Err(e) => {
            return Err(vec![Diagnostic::error(
                "TREL-SPEC-0001",
                format!("invalid TOML: {e}"),
                file,
                "",
            )])
        }
    };
    let Some(root_table) = root.as_table() else {
        return Err(vec![Diagnostic::error(
            "TREL-SPEC-0001",
            "spec root must be a table",
            file,
            "",
        )]);
    };
    let mut cx = Cx {
        file: file.to_string(),
        diags: Vec::new(),
    };
    let spec = cx.parse_root(root_table);
    if cx.diags.iter().any(|d| d.severity == Severity::Error) {
        return Err(cx.diags);
    }
    match spec {
        Some(spec) => Ok(spec),
        None => Err(cx.diags),
    }
}

struct Cx {
    file: String,
    diags: Vec<Diagnostic>,
}

fn ptr_key(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn join(pointer: &str, key: &str) -> String {
    format!("{pointer}/{key}")
}

fn toml_type_name(v: &Toml) -> &'static str {
    match v {
        Toml::String(_) => "string",
        Toml::Integer(_) => "integer",
        Toml::Float(_) => "float",
        Toml::Boolean(_) => "boolean",
        Toml::Datetime(_) => "datetime",
        Toml::Array(_) => "array",
        Toml::Table(_) => "table",
    }
}

fn is_type_name(s: &str) -> bool {
    is_ident(s)
        && s.chars()
            .next()
            .map(|c| c.is_ascii_uppercase())
            .unwrap_or(false)
}

fn is_snake(s: &str) -> bool {
    is_ident(s) && s.chars().all(|c| !c.is_ascii_uppercase())
}

fn sortable_ok(ty: &FieldType) -> bool {
    match ty {
        FieldType::Text { .. } | FieldType::Enum(_) | FieldType::Date => true,
        FieldType::Optional(inner) => matches!(**inner, FieldType::Date),
        _ => false,
    }
}

fn filterable_ok(ty: &FieldType) -> bool {
    matches!(ty, FieldType::Bool | FieldType::Enum(_))
}

fn form_field_ok(ty: &FieldType) -> bool {
    match ty {
        FieldType::Text { .. } | FieldType::Date | FieldType::Bool | FieldType::Enum(_) => true,
        FieldType::Optional(inner) => matches!(**inner, FieldType::Date),
        _ => false,
    }
}

impl Cx {
    fn err_expected(
        &mut self,
        code: &str,
        pointer: &str,
        message: impl Into<String>,
        expected: impl Into<String>,
    ) {
        let mut d = Diagnostic::error(code, message, self.file.clone(), pointer);
        d.expected = Some(expected.into());
        self.diags.push(d);
    }

    fn check_keys(&mut self, table: &toml::Table, allowed: &[&str], pointer: &str) {
        for key in table.keys() {
            if !allowed.contains(&key.as_str()) {
                self.err_expected(
                    "TREL-SPEC-0011",
                    &join(pointer, &ptr_key(key)),
                    format!("unknown key `{key}`"),
                    format!("one of: {}", allowed.join(", ")),
                );
            }
        }
    }

    fn table<'a>(
        &mut self,
        tbl: &'a toml::Table,
        key: &str,
        pointer: &str,
    ) -> Option<&'a toml::Table> {
        let p = join(pointer, key);
        match tbl.get(key) {
            None => None,
            Some(Toml::Table(t)) => Some(t),
            Some(other) => {
                self.err_expected(
                    "TREL-SPEC-0012",
                    &p,
                    format!("`{key}` must be a table, found {}", toml_type_name(other)),
                    "a table",
                );
                None
            }
        }
    }

    fn req_str(&mut self, tbl: &toml::Table, key: &str, pointer: &str) -> Option<String> {
        let p = join(pointer, key);
        match tbl.get(key) {
            None => {
                self.err_expected(
                    "TREL-SPEC-0010",
                    &p,
                    format!("missing required key `{key}`"),
                    "a string",
                );
                None
            }
            Some(Toml::String(s)) => Some(s.clone()),
            Some(other) => {
                self.err_expected(
                    "TREL-SPEC-0012",
                    &p,
                    format!("`{key}` must be a string, found {}", toml_type_name(other)),
                    "a string",
                );
                None
            }
        }
    }

    fn opt_str(&mut self, tbl: &toml::Table, key: &str, pointer: &str) -> Option<String> {
        let p = join(pointer, key);
        match tbl.get(key) {
            None => None,
            Some(Toml::String(s)) => Some(s.clone()),
            Some(other) => {
                self.err_expected(
                    "TREL-SPEC-0012",
                    &p,
                    format!("`{key}` must be a string, found {}", toml_type_name(other)),
                    "a string",
                );
                None
            }
        }
    }

    fn opt_bool(&mut self, tbl: &toml::Table, key: &str, pointer: &str, default: bool) -> bool {
        let p = join(pointer, key);
        match tbl.get(key) {
            None => default,
            Some(Toml::Boolean(b)) => *b,
            Some(other) => {
                self.err_expected(
                    "TREL-SPEC-0012",
                    &p,
                    format!("`{key}` must be a boolean, found {}", toml_type_name(other)),
                    "a boolean",
                );
                default
            }
        }
    }

    fn string_array(&mut self, tbl: &toml::Table, key: &str, pointer: &str) -> Option<Vec<String>> {
        let p = join(pointer, key);
        match tbl.get(key) {
            None => None,
            Some(Toml::Array(items)) => {
                let mut out = Vec::new();
                for (i, item) in items.iter().enumerate() {
                    match item {
                        Toml::String(s) => out.push(s.clone()),
                        other => {
                            self.err_expected(
                                "TREL-SPEC-0012",
                                &join(&p, &i.to_string()),
                                format!(
                                    "`{key}[{i}]` must be a string, found {}",
                                    toml_type_name(other)
                                ),
                                "a string",
                            );
                        }
                    }
                }
                Some(out)
            }
            Some(other) => {
                self.err_expected(
                    "TREL-SPEC-0012",
                    &p,
                    format!("`{key}` must be an array, found {}", toml_type_name(other)),
                    "an array of strings",
                );
                None
            }
        }
    }

    fn parse_root(&mut self, root: &toml::Table) -> Option<Spec> {
        self.check_keys(root, TOP_KEYS, "");

        // ---- schema -------------------------------------------------------------
        let schema = match root.get("schema") {
            None => {
                self.err_expected(
                    "TREL-SPEC-0010",
                    "/schema",
                    "missing required key `schema`",
                    "1",
                );
                1
            }
            Some(Toml::Integer(n)) if *n == 1 => 1,
            Some(Toml::Integer(n)) => {
                self.err_expected(
                    "TREL-SPEC-0003",
                    "/schema",
                    format!("unsupported schema version `{n}`"),
                    "schema = 1",
                );
                1
            }
            Some(other) => {
                self.err_expected(
                    "TREL-SPEC-0012",
                    "/schema",
                    format!(
                        "`schema` must be an integer, found {}",
                        toml_type_name(other)
                    ),
                    "1",
                );
                1
            }
        };

        // ---- app ----------------------------------------------------------------
        let app = match root.get("app") {
            None => {
                self.err_expected("TREL-SPEC-0010", "/app", "missing `[app]` table", "a table");
                AppSpec {
                    name: String::new(),
                    theme: None,
                    store: None,
                    store_path: None,
                    session: None,
                    init: None,
                }
            }
            Some(Toml::Table(t)) => {
                self.check_keys(t, APP_KEYS, "/app");
                let name = self.req_str(t, "name", "/app").unwrap_or_default();
                if name.is_empty() && t.contains_key("name") {
                    self.err_expected(
                        "TREL-SPEC-0010",
                        "/app/name",
                        "`app.name` must not be empty",
                        "a non-empty string",
                    );
                }
                let init = self.opt_str(t, "init", "/app");
                if let Some(path) = &init {
                    if !is_path(path) {
                        self.err_expected(
                            "TREL-SPEC-0305",
                            "/app/init",
                            format!("invalid hook path `{path}`"),
                            "a Rust path such as `rules::seed_tasks`",
                        );
                    }
                }
                let theme = self.opt_str(t, "theme", "/app");
                if let Some(theme) = &theme {
                    if let Err(reason) = crate::theme::validate_theme_path(theme) {
                        self.err_expected(
                            "TREL-SPEC-0013",
                            "/app/theme",
                            format!("invalid theme path `{theme}`: {reason}"),
                            "a project-relative `*.toml` path such as \"design/tokens.toml\"",
                        );
                    }
                }
                let store = self.opt_str(t, "store", "/app");
                let store_path = self.opt_str(t, "store_path", "/app");
                let store_kind = store.as_deref().unwrap_or("memory");
                match store_kind {
                    "memory" => {
                        if store_path.is_some() {
                            self.err_expected(
                                "TREL-SPEC-0014",
                                "/app/store_path",
                                "`store_path` is only valid with `store = \"sqlite\"`",
                                "remove `store_path` or set `store = \"sqlite\"`",
                            );
                        }
                    }
                    "sqlite" => {
                        if let Some(path) = &store_path {
                            if let Err(reason) = trel_store::validate_store_path(path) {
                                self.err_expected(
                                    "TREL-SPEC-0014",
                                    "/app/store_path",
                                    format!("invalid store path `{path}`: {reason}"),
                                    "a project-relative `.sqlite3`, `.sqlite` or `.db` path such as \"data/tasks.sqlite3\"",
                                );
                            }
                        }
                    }
                    other => {
                        self.err_expected(
                            "TREL-SPEC-0014",
                            "/app/store",
                            format!("unsupported store `{other}`: expected `memory` or `sqlite`"),
                            "store = \"memory\" or store = \"sqlite\"",
                        );
                    }
                }
                AppSpec {
                    name,
                    theme,
                    store,
                    store_path,
                    session: self.opt_str(t, "session", "/app"),
                    init,
                }
            }
            Some(other) => {
                self.err_expected(
                    "TREL-SPEC-0012",
                    "/app",
                    format!("`app` must be a table, found {}", toml_type_name(other)),
                    "a table",
                );
                AppSpec {
                    name: String::new(),
                    theme: None,
                    store: None,
                    store_path: None,
                    session: None,
                    init: None,
                }
            }
        };

        // ---- enums --------------------------------------------------------------
        let mut enums: BTreeMap<String, EnumType> = BTreeMap::new();
        if let Some(enums_tbl) = self.table(root, "enums", "") {
            for (name, value) in enums_tbl {
                let pointer = format!("/enums/{}", ptr_key(name));
                if !is_type_name(name) {
                    self.err_expected(
                        "TREL-SPEC-0021",
                        &pointer,
                        format!("`{name}` is not a valid enum name"),
                        "an UpperCamelCase Rust identifier",
                    );
                    continue;
                }
                let Some(tbl) = value.as_table() else {
                    self.err_expected(
                        "TREL-SPEC-0012",
                        &pointer,
                        format!("enum `{name}` must be a table"),
                        "a table with `variants = [...]`",
                    );
                    continue;
                };
                self.check_keys(tbl, &["variants"], &pointer);
                let Some(variants) = self.string_array(tbl, "variants", &pointer) else {
                    if !tbl.contains_key("variants") {
                        self.err_expected(
                            "TREL-SPEC-0010",
                            &join(&pointer, "variants"),
                            "missing required key `variants`",
                            "a non-empty array of variant names",
                        );
                    }
                    continue;
                };
                if variants.is_empty() {
                    self.err_expected(
                        "TREL-SPEC-0040",
                        &join(&pointer, "variants"),
                        format!("enum `{name}` has no variants"),
                        "at least one variant",
                    );
                    continue;
                }
                let mut seen = Vec::new();
                let mut ok = true;
                for (i, variant) in variants.iter().enumerate() {
                    let vp = format!("{}/variants/{i}", pointer);
                    if !is_type_name(variant) {
                        self.err_expected(
                            "TREL-SPEC-0040",
                            &vp,
                            format!("`{variant}` is not a valid variant name"),
                            "an UpperCamelCase Rust identifier",
                        );
                        ok = false;
                    } else if seen.contains(variant) {
                        self.err_expected(
                            "TREL-SPEC-0040",
                            &vp,
                            format!("duplicate variant `{variant}`"),
                            "unique variant names",
                        );
                        ok = false;
                    } else {
                        seen.push(variant.clone());
                    }
                }
                if ok {
                    enums.insert(
                        name.clone(),
                        EnumType {
                            name: name.clone(),
                            variants,
                        },
                    );
                }
            }
        }

        // ---- types --------------------------------------------------------------
        let mut types: BTreeMap<String, RecordType> = BTreeMap::new();
        if let Some(types_tbl) = self.table(root, "types", "") {
            for (name, value) in types_tbl {
                let pointer = format!("/types/{}", ptr_key(name));
                if !is_type_name(name) {
                    self.err_expected(
                        "TREL-SPEC-0021",
                        &pointer,
                        format!("`{name}` is not a valid record name"),
                        "an UpperCamelCase Rust identifier",
                    );
                    continue;
                }
                let Some(tbl) = value.as_table() else {
                    self.err_expected(
                        "TREL-SPEC-0012",
                        &pointer,
                        format!("record `{name}` must be a table of fields"),
                        "a table of `field = \"Type\"` entries",
                    );
                    continue;
                };
                let mut fields = Vec::new();
                let mut ok = true;
                for (field_name, field_value) in tbl {
                    let fp = format!("{pointer}/{}", ptr_key(field_name));
                    if !is_snake(field_name) {
                        self.err_expected(
                            "TREL-SPEC-0021",
                            &fp,
                            format!("`{field_name}` is not a valid field name"),
                            "a snake_case Rust identifier",
                        );
                        ok = false;
                        continue;
                    }
                    let Some(raw) = field_value.as_str() else {
                        self.err_expected(
                            "TREL-SPEC-0012",
                            &fp,
                            format!("field `{field_name}` must be a type string"),
                            "a type string such as `Text(1..=80)`",
                        );
                        ok = false;
                        continue;
                    };
                    match FieldType::parse(raw) {
                        Ok(ty) => {
                            if let FieldType::Enum(enum_name) = &ty {
                                if !enums.contains_key(enum_name) {
                                    let mut names: Vec<&str> =
                                        enums.keys().map(|s| s.as_str()).collect();
                                    names.sort();
                                    self.err_expected(
                                        "TREL-SPEC-0020",
                                        &fp,
                                        format!("unknown enum `{enum_name}` used by field `{field_name}`"),
                                        if names.is_empty() {
                                            "declare the enum under [enums.<Name>]".to_string()
                                        } else {
                                            format!("one of: {}", names.join(", "))
                                        },
                                    );
                                    ok = false;
                                    continue;
                                }
                            }
                            fields.push(FieldDef {
                                name: field_name.clone(),
                                ty,
                            });
                        }
                        Err(reason) => {
                            self.err_expected(
                                "TREL-SPEC-0030",
                                &fp,
                                format!("invalid type `{raw}` for field `{field_name}`: {reason}"),
                                "one of: Uuid, Bool, Date, Text(...), an enum name, optionally suffixed with `?`",
                            );
                            ok = false;
                        }
                    }
                }
                match tbl.get("id") {
                    None => {
                        self.err_expected(
                            "TREL-SPEC-0100",
                            &pointer,
                            format!("record `{name}` must have an `id` field"),
                            "id = \"Uuid\"",
                        );
                        ok = false;
                    }
                    Some(Toml::String(s)) if s.trim() != "Uuid" => {
                        self.err_expected(
                            "TREL-SPEC-0100",
                            &join(&pointer, "id"),
                            format!(
                                "`id` field of record `{name}` must have type Uuid (found `{s}`)"
                            ),
                            "id = \"Uuid\"",
                        );
                        ok = false;
                    }
                    _ => {}
                }
                if ok {
                    types.insert(
                        name.clone(),
                        RecordType {
                            name: name.clone(),
                            fields,
                        },
                    );
                }
            }
        }

        // ---- patterns table (needed while parsing screens) ------------------------
        let patterns_tbl = self.table(root, "patterns", "").cloned();
        let screens_tbl = self.table(root, "screens", "").cloned();
        let dialogs_tbl = self.table(root, "dialogs", "").cloned();

        // ---- screens ------------------------------------------------------------
        let mut screens: BTreeMap<String, Screen> = BTreeMap::new();
        let mut routes: Vec<String> = Vec::new();
        if let Some(screens_tbl) = &screens_tbl {
            for (name, value) in screens_tbl {
                let pointer = format!("/screens/{}", ptr_key(name));
                if !is_type_name(name) {
                    self.err_expected(
                        "TREL-SPEC-0021",
                        &pointer,
                        format!("`{name}` is not a valid screen name"),
                        "an UpperCamelCase Rust identifier",
                    );
                    continue;
                }
                let Some(tbl) = value.as_table() else {
                    self.err_expected(
                        "TREL-SPEC-0012",
                        &pointer,
                        format!("screen `{name}` must be a table"),
                        "a table with route, pattern and records",
                    );
                    continue;
                };
                self.check_keys(tbl, &["route", "pattern", "records"], &pointer);

                let route = self.req_str(tbl, "route", &pointer).unwrap_or_default();
                if !route.is_empty() {
                    if !route.starts_with('/') {
                        self.err_expected(
                            "TREL-SPEC-0110",
                            &join(&pointer, "route"),
                            format!("route `{route}` must start with `/`"),
                            "a path such as `/tasks`",
                        );
                    } else if routes.contains(&route) {
                        self.err_expected(
                            "TREL-SPEC-0110",
                            &join(&pointer, "route"),
                            format!("duplicate route `{route}`"),
                            "a unique route",
                        );
                    } else {
                        routes.push(route.clone());
                    }
                }

                let pattern = self.req_str(tbl, "pattern", &pointer).unwrap_or_default();
                if !pattern.is_empty() && pattern != "table" {
                    self.err_expected(
                        "TREL-SPEC-0120",
                        &join(&pointer, "pattern"),
                        format!("unsupported screen pattern `{pattern}`"),
                        "table (MVP supports `table` screens only)",
                    );
                    continue;
                }

                let records = self.req_str(tbl, "records", &pointer).unwrap_or_default();
                let record = if records.is_empty() {
                    None
                } else {
                    match types.get(&records) {
                        Some(r) => Some(r.clone()),
                        None => {
                            let names: Vec<&str> = types.keys().map(|s| s.as_str()).collect();
                            self.err_expected(
                                "TREL-SPEC-0101",
                                &join(&pointer, "records"),
                                format!("unknown record type `{records}`"),
                                format!("one of: {}", names.join(", ")),
                            );
                            None
                        }
                    }
                };

                // `[patterns.<Screen>.table]`
                let table_pointer = format!("/patterns/{}/table", ptr_key(name));
                let table_value = patterns_tbl
                    .as_ref()
                    .and_then(|p| p.get(name))
                    .and_then(|v| v.as_table())
                    .and_then(|t| t.get("table"));
                let Some(Toml::Table(table_tbl)) = table_value else {
                    self.err_expected(
                        "TREL-SPEC-0121",
                        &table_pointer,
                        format!("missing `[patterns.{name}.table]` table"),
                        "a table with `columns = [...]`",
                    );
                    continue;
                };
                let table_tbl = table_tbl.clone();
                self.check_keys(&table_tbl, TABLE_KEYS, &table_pointer);

                // columns
                let columns = self
                    .string_array(&table_tbl, "columns", &table_pointer)
                    .unwrap_or_default();
                if !table_tbl.contains_key("columns") {
                    self.err_expected(
                        "TREL-SPEC-0010",
                        &join(&table_pointer, "columns"),
                        "missing required key `columns`",
                        "a non-empty array of record field names",
                    );
                }
                let mut valid_columns: Vec<String> = Vec::new();
                if let Some(record) = &record {
                    // The primary key `id` is addressed through row node ids, not displayed as a column.
                    // Suggested columns keep the declared column order first, then remaining fields.
                    let mut field_names: Vec<String> = columns
                        .iter()
                        .filter(|c| c.as_str() != "id" && record.field(c).is_some())
                        .cloned()
                        .collect();
                    for f in &record.fields {
                        if f.name != "id" && !field_names.contains(&f.name) {
                            field_names.push(f.name.clone());
                        }
                    }
                    for (i, col) in columns.iter().enumerate() {
                        let cp = format!("{table_pointer}/columns/{i}");
                        if col == "id" || record.field(col).is_none() {
                            self.err_expected(
                                "TREL-SPEC-0142",
                                &cp,
                                format!("unknown column `{col}` in table columns"),
                                format!("one of: {}", field_names.join(", ")),
                            );
                        } else if valid_columns.contains(col) {
                            self.err_expected(
                                "TREL-SPEC-0147",
                                &cp,
                                format!("duplicate column `{col}` in table columns"),
                                "each column may appear only once",
                            );
                        } else {
                            valid_columns.push(col.clone());
                        }
                    }
                    if columns.is_empty() {
                        self.err_expected(
                            "TREL-SPEC-0010",
                            &join(&table_pointer, "columns"),
                            "`columns` must not be empty",
                            "at least one column",
                        );
                    }
                }

                // sortable
                let mut sortable = Vec::new();
                for (i, col) in self
                    .string_array(&table_tbl, "sortable", &table_pointer)
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                {
                    let sp = format!("{table_pointer}/sortable/{i}");
                    if !columns.contains(&col) {
                        self.err_expected(
                            "TREL-SPEC-0143",
                            &sp,
                            format!("sortable column `{col}` is not in table columns"),
                            format!("one of: {}", columns.join(", ")),
                        );
                        continue;
                    }
                    if let Some(record) = &record {
                        let ty = record.field(&col).map(|f| &f.ty);
                        if let Some(ty) = ty {
                            if !sortable_ok(ty) {
                                self.err_expected(
                                    "TREL-SPEC-0143",
                                    &sp,
                                    format!(
                                        "column `{col}` of type {} cannot be sorted",
                                        ty.notation()
                                    ),
                                    "a Text, Enum, or Date column",
                                );
                                continue;
                            }
                        }
                    }
                    sortable.push(col);
                }

                // filterable
                let mut filterable = Vec::new();
                for (i, col) in self
                    .string_array(&table_tbl, "filterable", &table_pointer)
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                {
                    let fp = format!("{table_pointer}/filterable/{i}");
                    if !columns.contains(&col) {
                        self.err_expected(
                            "TREL-SPEC-0143",
                            &fp,
                            format!("filterable column `{col}` is not in table columns"),
                            format!("one of: {}", columns.join(", ")),
                        );
                        continue;
                    }
                    if let Some(record) = &record {
                        if let Some(ty) = record.field(&col).map(|f| &f.ty) {
                            if !filterable_ok(ty) {
                                self.err_expected(
                                    "TREL-SPEC-0143",
                                    &fp,
                                    format!(
                                        "column `{col}` of type {} cannot be filtered",
                                        ty.notation()
                                    ),
                                    "a Bool or Enum column",
                                );
                                continue;
                            }
                        }
                    }
                    filterable.push(col);
                }

                // selectable
                let selectable = match table_tbl.get("selectable") {
                    None => Selectable::Multi,
                    Some(Toml::String(s)) => match Selectable::parse(s) {
                        Some(Selectable::Multi) => Selectable::Multi,
                        Some(other) => {
                            self.err_expected(
                                "TREL-SPEC-0144",
                                &join(&table_pointer, "selectable"),
                                format!(
                                    "MVP table pattern supports `selectable = \"multi\"` only (found `{}`)",
                                    other.as_str()
                                ),
                                "selectable = \"multi\"",
                            );
                            Selectable::Multi
                        }
                        None => {
                            self.err_expected(
                                "TREL-SPEC-0144",
                                &join(&table_pointer, "selectable"),
                                format!("invalid value `{s}` for `selectable`"),
                                "one of: none, single, multi (MVP supports multi)",
                            );
                            Selectable::Multi
                        }
                    },
                    Some(other) => {
                        self.err_expected(
                            "TREL-SPEC-0012",
                            &join(&table_pointer, "selectable"),
                            format!(
                                "`selectable` must be a string, found {}",
                                toml_type_name(other)
                            ),
                            "selectable = \"multi\"",
                        );
                        Selectable::Multi
                    }
                };

                // inline_edit
                let inline_edit = self.opt_bool(&table_tbl, "inline_edit", &table_pointer, false);

                // at most one Bool column (rendered as a checkbox)
                if let Some(record) = &record {
                    let bool_columns: Vec<&String> = valid_columns
                        .iter()
                        .filter(|c| matches!(record.field(c).map(|f| &f.ty), Some(FieldType::Bool)))
                        .collect();
                    if bool_columns.len() > 1 {
                        self.err_expected(
                            "TREL-SPEC-0145",
                            &join(&table_pointer, "columns"),
                            format!(
                                "MVP tables support at most one Bool column (found {})",
                                bool_columns.len()
                            ),
                            "a single Bool column rendered as a checkbox",
                        );
                    }
                }

                let bulk = self
                    .string_array(&table_tbl, "bulk", &table_pointer)
                    .unwrap_or_default();

                if !records.is_empty() && record.is_some() {
                    screens.insert(
                        name.clone(),
                        Screen {
                            name: name.clone(),
                            route,
                            pattern: PatternKind::Table,
                            records: records.clone(),
                            table: TablePattern {
                                columns: valid_columns,
                                sortable,
                                filterable,
                                selectable,
                                bulk,
                                inline_edit,
                            },
                        },
                    );
                }
            }
        }

        // ---- intents ------------------------------------------------------------
        let mut patterns: BTreeMap<String, ScreenPatterns> = BTreeMap::new();
        if let Some(patterns_tbl) = &patterns_tbl {
            for (screen_name, value) in patterns_tbl {
                let sp = format!("/patterns/{}", ptr_key(screen_name));
                if !screens_tbl
                    .as_ref()
                    .map(|s| s.contains_key(screen_name))
                    .unwrap_or(false)
                {
                    let known: Vec<&str> = screens_tbl
                        .as_ref()
                        .map(|s| s.keys().map(|k| k.as_str()).collect())
                        .unwrap_or_default();
                    self.err_expected(
                        "TREL-SPEC-0011",
                        &sp,
                        format!("unknown screen `{screen_name}` in [patterns]"),
                        if known.is_empty() {
                            "declare the screen under [screens.<Name>] first".to_string()
                        } else {
                            format!("one of: {}", known.join(", "))
                        },
                    );
                    continue;
                }
                let Some(screen_tbl) = value.as_table() else {
                    self.err_expected(
                        "TREL-SPEC-0012",
                        &sp,
                        format!("`patterns.{screen_name}` must be a table"),
                        "a table with `table` and `intents`",
                    );
                    continue;
                };
                for key in screen_tbl.keys() {
                    if key != "table" && key != "intents" {
                        self.err_expected(
                            "TREL-SPEC-0011",
                            &join(&sp, &ptr_key(key)),
                            format!("unknown key `{key}` under patterns.{screen_name}"),
                            "one of: table, intents",
                        );
                    }
                }
                let intents_pointer = join(&sp, "intents");
                let mut intents: Vec<(String, IntentDecl)> = Vec::new();
                if let Some(intents_tbl) = self.table(screen_tbl, "intents", &sp) {
                    for (intent_name, decl_value) in intents_tbl {
                        let ip = join(&intents_pointer, &ptr_key(intent_name));
                        if !MVP_INTENTS.contains(&intent_name.as_str()) {
                            self.err_expected(
                                "TREL-SPEC-0300",
                                &ip,
                                format!("unknown intent `{intent_name}`"),
                                format!("one of: {}", MVP_INTENTS.join(", ")),
                            );
                            continue;
                        }
                        let Some(decl_tbl) = decl_value.as_table() else {
                            self.err_expected(
                                "TREL-SPEC-0012",
                                &ip,
                                format!("intent `{intent_name}` must be a table"),
                                "a table with title, risk, confirm, undoable",
                            );
                            continue;
                        };
                        self.check_keys(decl_tbl, INTENT_KEYS, &ip);
                        let title = self.req_str(decl_tbl, "title", &ip).unwrap_or_default();
                        if decl_tbl.contains_key("title") && title.is_empty() {
                            self.err_expected(
                                "TREL-SPEC-0010",
                                &join(&ip, "title"),
                                "intent `title` must not be empty",
                                "a non-empty string",
                            );
                        }
                        let risk_raw = self.req_str(decl_tbl, "risk", &ip).unwrap_or_default();
                        let risk = match Risk::parse(&risk_raw) {
                            Some(r) => Some(r),
                            None => {
                                if !risk_raw.is_empty() {
                                    self.err_expected(
                                        "TREL-SPEC-0301",
                                        &join(&ip, "risk"),
                                        format!("invalid risk `{risk_raw}`"),
                                        "one of: read, write, destructive, external",
                                    );
                                }
                                None
                            }
                        };
                        let risk_known = risk;
                        let risk = risk.unwrap_or(Risk::Write);

                        let default_confirm = if matches!(risk, Risk::Destructive | Risk::External)
                        {
                            Confirm::Always
                        } else {
                            Confirm::Never
                        };
                        let confirm = match decl_tbl.get("confirm") {
                            None => default_confirm,
                            Some(Toml::String(s)) => match Confirm::parse(s) {
                                Some(c) => c,
                                None => {
                                    self.err_expected(
                                        "TREL-SPEC-0301",
                                        &join(&ip, "confirm"),
                                        format!("invalid confirm policy `{s}`"),
                                        "one of: never, always, when_tainted",
                                    );
                                    default_confirm
                                }
                            },
                            Some(other) => {
                                self.err_expected(
                                    "TREL-SPEC-0012",
                                    &join(&ip, "confirm"),
                                    format!(
                                        "`confirm` must be a string, found {}",
                                        toml_type_name(other)
                                    ),
                                    "one of: never, always, when_tainted",
                                );
                                default_confirm
                            }
                        };
                        let undoable = self.opt_bool(decl_tbl, "undoable", &ip, false);
                        if risk_known.is_some() {
                            if matches!(risk, Risk::Destructive | Risk::External)
                                && confirm == Confirm::Never
                            {
                                self.err_expected(
                                    "TREL-SPEC-0301",
                                    &join(&ip, "confirm"),
                                    format!(
                                        "`{}` intents cannot use confirm = \"never\"",
                                        risk.as_str()
                                    ),
                                    "always or when_tainted",
                                );
                            }
                            if risk == Risk::External && undoable {
                                self.err_expected(
                                    "TREL-SPEC-0301",
                                    &join(&ip, "undoable"),
                                    "external intents cannot be undoable",
                                    "undoable = false",
                                );
                            }
                        }
                        let capability =
                            self.opt_str(decl_tbl, "capability", &ip).and_then(|value| {
                                if value.trim().is_empty() {
                                    self.err_expected(
                                        "TREL-SPEC-0010",
                                        &join(&ip, "capability"),
                                        "intent `capability` must not be empty",
                                        "a non-empty capability name",
                                    );
                                    None
                                } else {
                                    Some(value)
                                }
                            });
                        let handler = self.opt_str(decl_tbl, "handler", &ip);
                        if let Some(path) = &handler {
                            if !is_path(path) {
                                self.err_expected(
                                    "TREL-SPEC-0302",
                                    &join(&ip, "handler"),
                                    format!("invalid handler path `{path}`"),
                                    "a Rust path such as `rules::clean_draft`",
                                );
                            } else if intent_name != "create" && intent_name != "edit" {
                                self.err_expected(
                                    "TREL-SPEC-0302",
                                    &join(&ip, "handler"),
                                    format!(
                                        "handler is only supported on `create` and `edit` intents (found `{intent_name}`)"
                                    ),
                                    "remove the handler from this intent",
                                );
                            }
                        }
                        intents.push((
                            intent_name.clone(),
                            IntentDecl {
                                title,
                                risk,
                                confirm,
                                undoable,
                                capability,
                                handler,
                            },
                        ));
                    }
                }
                patterns.insert(screen_name.clone(), ScreenPatterns { intents });
            }
        }

        // cross-check bulk actions against declared intents
        for (screen_name, screen) in screens.iter_mut() {
            let declared: Vec<&str> = patterns
                .get(screen_name)
                .map(|p| p.intents.iter().map(|(n, _)| n.as_str()).collect())
                .unwrap_or_default();
            for (i, action) in screen.table.bulk.iter().enumerate() {
                let bp = format!("/patterns/{}/table/bulk/{i}", ptr_key(screen_name));
                if !MVP_BULK.contains(&action.as_str()) {
                    self.err_expected(
                        "TREL-SPEC-0146",
                        &bp,
                        format!("unsupported bulk action `{action}`"),
                        "complete or delete (MVP)",
                    );
                } else if !declared.contains(&action.as_str()) {
                    self.err_expected(
                        "TREL-SPEC-0146",
                        &bp,
                        format!(
                            "bulk action `{action}` has no matching intent `{screen_name}.{action}`"
                        ),
                        format!(
                            "declare [patterns.{screen_name}.intents.{action}] or remove it from bulk"
                        ),
                    );
                }
            }
        }

        // ---- dialogs ------------------------------------------------------------
        let mut dialogs: BTreeMap<String, Dialog> = BTreeMap::new();
        if let Some(dialogs_tbl) = &dialogs_tbl {
            for (name, value) in dialogs_tbl {
                let pointer = format!("/dialogs/{}", ptr_key(name));
                if !is_type_name(name) {
                    self.err_expected(
                        "TREL-SPEC-0021",
                        &pointer,
                        format!("`{name}` is not a valid dialog name"),
                        "an UpperCamelCase Rust identifier",
                    );
                    continue;
                }
                let Some(tbl) = value.as_table() else {
                    self.err_expected(
                        "TREL-SPEC-0012",
                        &pointer,
                        format!("dialog `{name}` must be a table"),
                        "a table with pattern, records and fields",
                    );
                    continue;
                };
                self.check_keys(tbl, DIALOG_KEYS, &pointer);

                let pattern = self.req_str(tbl, "pattern", &pointer).unwrap_or_default();
                if !pattern.is_empty() && pattern != "form" {
                    self.err_expected(
                        "TREL-SPEC-0120",
                        &join(&pointer, "pattern"),
                        format!("unsupported dialog pattern `{pattern}`"),
                        "form (MVP supports `form` dialogs only)",
                    );
                    continue;
                }

                let records = self.req_str(tbl, "records", &pointer).unwrap_or_default();
                let record = if records.is_empty() {
                    None
                } else {
                    match types.get(&records) {
                        Some(r) => Some(r.clone()),
                        None => {
                            let names: Vec<&str> = types.keys().map(|s| s.as_str()).collect();
                            self.err_expected(
                                "TREL-SPEC-0101",
                                &join(&pointer, "records"),
                                format!("unknown record type `{records}`"),
                                format!("one of: {}", names.join(", ")),
                            );
                            None
                        }
                    }
                };

                let raw_fields = self
                    .string_array(tbl, "fields", &pointer)
                    .unwrap_or_default();
                if !tbl.contains_key("fields") {
                    self.err_expected(
                        "TREL-SPEC-0010",
                        &join(&pointer, "fields"),
                        "missing required key `fields`",
                        "a non-empty array of record field names",
                    );
                }
                let mut fields = Vec::new();
                if let Some(record) = &record {
                    for (i, field) in raw_fields.iter().enumerate() {
                        let fp = format!("{}/fields/{i}", pointer);
                        let allowed: Vec<String> = record
                            .fields
                            .iter()
                            .filter(|f| f.name != "id" && form_field_ok(&f.ty))
                            .map(|f| f.name.clone())
                            .collect();
                        match record.field(field) {
                            None => {
                                self.err_expected(
                                    "TREL-SPEC-0200",
                                    &fp,
                                    format!("unknown form field `{field}`"),
                                    format!("one of: {}", allowed.join(", ")),
                                );
                            }
                            Some(def) if def.name == "id" => {
                                self.err_expected(
                                    "TREL-SPEC-0200",
                                    &fp,
                                    "`id` cannot be a form field",
                                    format!("one of: {}", allowed.join(", ")),
                                );
                            }
                            Some(def) if !form_field_ok(&def.ty) => {
                                self.err_expected(
                                    "TREL-SPEC-0200",
                                    &fp,
                                    format!(
                                        "field `{field}` of type {} is not supported in a form",
                                        def.ty.notation()
                                    ),
                                    format!("one of: {}", allowed.join(", ")),
                                );
                            }
                            Some(_) => {
                                if fields.contains(field) {
                                    self.err_expected(
                                        "TREL-SPEC-0200",
                                        &fp,
                                        format!("duplicate form field `{field}`"),
                                        "each field may appear only once",
                                    );
                                } else {
                                    fields.push(field.clone());
                                }
                            }
                        }
                    }
                    if raw_fields.is_empty() && tbl.contains_key("fields") {
                        self.err_expected(
                            "TREL-SPEC-0010",
                            &join(&pointer, "fields"),
                            "`fields` must not be empty",
                            "at least one field",
                        );
                    }
                }

                let mut open_from = Vec::new();
                for (i, entry) in self
                    .string_array(tbl, "open_from", &pointer)
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                {
                    let op = format!("{}/open_from/{i}", pointer);
                    match entry.split_once('.') {
                        Some((screen_name, intent_name))
                            if patterns
                                .get(screen_name)
                                .map(|p| p.intents.iter().any(|(n, _)| n == intent_name))
                                == Some(true) =>
                        {
                            open_from.push(entry);
                        }
                        _ => {
                            let available: Vec<String> = patterns
                                .iter()
                                .flat_map(|(s, p)| {
                                    p.intents.iter().map(move |(n, _)| format!("{s}.{n}"))
                                })
                                .collect();
                            self.err_expected(
                                "TREL-SPEC-0201",
                                &op,
                                format!("unknown intent `{entry}` in dialog open_from"),
                                if available.is_empty() {
                                    "declare the intent under [patterns.<Screen>.intents]"
                                        .to_string()
                                } else {
                                    format!("one of: {}", available.join(", "))
                                },
                            );
                        }
                    }
                }

                if let Some(record) = &record {
                    if !records.is_empty() && pattern == "form" {
                        dialogs.insert(
                            name.clone(),
                            Dialog {
                                name: name.clone(),
                                pattern: DialogPatternKind::Form,
                                records: records.clone(),
                                fields,
                                open_from,
                            },
                        );
                    }
                    let _ = record;
                }
            }
        }

        // ---- MVP scope checks ------------------------------------------------------
        if screens.is_empty() && root.get("screens").is_none() {
            self.err_expected(
                "TREL-SPEC-0303",
                "/screens",
                "MVP requires exactly one table screen",
                "one [screens.<Name>] entry",
            );
        } else if screens.len() > 1 {
            self.err_expected(
                "TREL-SPEC-0303",
                "/screens",
                format!("MVP supports exactly one screen (found {})", screens.len()),
                "one table screen",
            );
        } else if screens.is_empty() && screens_tbl.is_some() {
            self.err_expected(
                "TREL-SPEC-0303",
                "/screens",
                "MVP requires exactly one valid table screen",
                "one [screens.<Name>] entry",
            );
        }
        if dialogs.len() > 1 {
            self.err_expected(
                "TREL-SPEC-0303",
                "/dialogs",
                format!("MVP supports at most one dialog (found {})", dialogs.len()),
                "zero or one form dialog",
            );
        }
        if let (Some(screen), Some(dialog)) = (screens.values().next(), dialogs.values().next()) {
            if screen.records != dialog.records {
                self.err_expected(
                    "TREL-SPEC-0203",
                    &format!("/dialogs/{}/records", ptr_key(&dialog.name)),
                    format!(
                        "dialog records `{}` must match the table records `{}` in MVP",
                        dialog.records, screen.records
                    ),
                    format!("records = \"{}\"", screen.records),
                );
            }
        }

        // Patterns without a matching valid screen are reported above; make sure every screen
        // has an intents entry (possibly empty).
        for screen_name in screens.keys() {
            patterns
                .entry(screen_name.clone())
                .or_insert(ScreenPatterns {
                    intents: Vec::new(),
                });
        }

        Some(Spec {
            schema,
            app,
            types,
            enums,
            screens,
            dialogs,
            patterns,
        })
    }
}
