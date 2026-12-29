use crate::{rs_str, sub, to_camel, to_title, Gen};
use std::fmt::Write;
use trel_spec::{FieldDef, FieldType};

pub fn emit(g: &Gen) -> String {
    let mut s = String::new();
    s.push_str(&g.header);
    let _ = writeln!(
        s,
        "//! `{}` screen: state, intents, default transitions and semantic view.\n",
        g.screen.name
    );
    emit_imports(&mut s, g);
    if !g.sort_cols.is_empty() {
        emit_sort(&mut s, g);
    }
    emit_filter(&mut s, g);
    if g.delete.is_some() {
        emit_toast(&mut s);
    }
    emit_state(&mut s, g);
    emit_intent_enum(&mut s, g);
    emit_from_invoke(&mut s, g);
    emit_clean_helpers(&mut s, g);
    emit_impl(&mut s, g);
    s
}

fn sorted_types(g: &Gen) -> String {
    let mut names = vec![g.record.name.clone(), format!("{}Draft", g.record.name)];
    names.extend(g.record_enums());
    names.sort();
    names.dedup();
    names.join(", ")
}

fn emit_imports(s: &mut String, g: &Gen) {
    let _ = writeln!(s, "use super::types::{{{}}};", sorted_types(g));
    let _ = writeln!(s, "use serde::{{Deserialize, Serialize}};");
    let _ = writeln!(s, "use serde_json::{{json, Value}};");
    let _ = writeln!(s, "use std::collections::HashMap;");
    let _ = writeln!(s, "use trel::prelude::*;\n");
}

fn emit_sort(s: &mut String, g: &Gen) {
    let variants: Vec<(String, String, String)> = g
        .sort_cols
        .iter()
        .map(|f| {
            (
                to_camel(&f.name),
                f.name.clone(),
                format!("SortColumn::{}", to_camel(&f.name)),
            )
        })
        .collect();
    let decl = variants
        .iter()
        .map(|(v, _, _)| format!("    {v},"))
        .collect::<Vec<_>>()
        .join("\n");
    let all = variants
        .iter()
        .map(|(_, _, full)| full.clone())
        .collect::<Vec<_>>()
        .join(", ");
    let as_str = variants
        .iter()
        .map(|(v, name, _)| format!("            SortColumn::{v} => {name:?},"))
        .collect::<Vec<_>>()
        .join("\n");
    let parse = variants
        .iter()
        .map(|(v, name, _)| format!("            {name:?} => Some(SortColumn::{v}),"))
        .collect::<Vec<_>>()
        .join("\n");
    let allowed = g
        .sort_cols
        .iter()
        .map(|f| f.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"/// Sortable columns of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortColumn {
@decl@
}

impl SortColumn {
    pub const ALL: [SortColumn; @count@] = [@all@];

    pub fn as_str(self) -> &'static str {
        match self {
@as_str@
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
@parse@
            _ => None,
        }
    }

    /// Comma-separated list of allowed values, for error messages.
    pub fn allowed() -> &'static str {
        @allowed@
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SortSpec {
    pub column: SortColumn,
    pub direction: SortDirection,
}

"#,
            &[
                ("decl", &decl),
                ("count", &variants.len().to_string()),
                ("all", &all),
                ("as_str", &as_str),
                ("parse", &parse),
                ("allowed", &rs_str(&allowed)),
            ]
        )
    );
}

fn emit_filter(s: &mut String, g: &Gen) {
    let fields = g
        .filter_cols
        .iter()
        .map(|f| format!("    pub {}: Option<{}>,", f.name, g.rust_ty(&f.ty)))
        .collect::<Vec<_>>()
        .join("\n");
    if fields.is_empty() {
        let _ = writeln!(
            s,
            "/// Table filters (none of the columns are filterable).\n#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]\npub struct Filter {{}}\n"
        );
    } else {
        let _ = writeln!(
            s,
            "/// Active table filters. `None` means \"no filter\" for that column.\n#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]\npub struct Filter {{\n{fields}\n}}\n"
        );
    }
}

fn emit_toast(s: &mut String) {
    let _ = writeln!(
        s,
        "/// Transient status message shown after a bulk action and cleared by a timer effect.\n#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]\npub struct Toast {{\n    pub id: u64,\n    pub message: String,\n}}\n"
    );
}

fn emit_state(s: &mut String, g: &Gen) {
    let toast_fields = if g.delete.is_some() {
        "    #[serde(default)]\n    pub toast: Option<Toast>,\n    #[serde(default)]\n    pub next_toast_id: u64,\n"
    } else {
        ""
    };
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"/// State of the @screen@ screen. Every field is plain data so it can be snapshotted and restored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct @state@ {
    pub items: Vec<@record@>,
    #[serde(default)]
    pub sort: Option<SortSpec>,
    #[serde(default)]
    pub filter: Filter,
    #[serde(default)]
    pub selected: Vec<Uuid>,
@toast_fields@}

"#,
            &[
                ("screen", &g.screen.name),
                ("state", &state_name(g)),
                ("record", &g.record.name),
                ("toast_fields", toast_fields),
            ]
        )
    );
}

fn state_name(g: &Gen) -> String {
    format!("{}State", g.screen.name)
}

fn intent_name(g: &Gen) -> String {
    format!("{}Intent", g.screen.name)
}

/// Type of the create payload for one editable field.
fn create_payload_ty(g: &Gen, f: &FieldDef) -> String {
    match &f.ty {
        FieldType::Optional(inner) => format!("Option<{}>", g.rust_ty(inner)),
        other => g.rust_ty(other),
    }
}

/// Type of the edit payload for one editable field.
fn edit_payload_ty(g: &Gen, f: &FieldDef) -> String {
    match &f.ty {
        FieldType::Optional(inner) => format!("Option<Option<{}>>", g.rust_ty(inner)),
        other => format!("Option<{}>", g.rust_ty(other)),
    }
}

fn intent_variants(g: &Gen) -> Vec<String> {
    let mut out = Vec::new();
    if g.create.is_some() {
        let fields = g
            .editable_fields
            .iter()
            .map(|f| format!("{}: {}", f.name, create_payload_ty(g, f)))
            .collect::<Vec<_>>()
            .join(", ");
        out.push(format!("    Create {{ {fields} }},"));
    }
    if g.edit.is_some() {
        let mut fields = vec!["id: Uuid".to_string()];
        fields.extend(
            g.editable_fields
                .iter()
                .map(|f| format!("{}: {}", f.name, edit_payload_ty(g, f))),
        );
        out.push(format!("    Edit {{ {} }},", fields.join(", ")));
    }
    if g.complete.is_some() {
        out.push("    Complete { ids: Option<Vec<Uuid>> },".into());
    }
    if g.delete.is_some() {
        out.push("    Delete { ids: Option<Vec<Uuid>> },".into());
    }
    if g.bool_col.is_some() {
        out.push("    Toggle { id: Uuid },".into());
    }
    if !g.filter_cols.is_empty() {
        let fields = g
            .filter_cols
            .iter()
            .map(|f| {
                let inner = g.rust_ty(&f.ty);
                format!("{}: Option<Option<{}>>", f.name, inner)
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push(format!("    SetFilter {{ {fields} }},"));
    }
    if !g.sort_cols.is_empty() {
        out.push("    Sort { column: SortColumn, direction: Option<SortDirection> },".into());
    }
    out.push("    Select { ids: Vec<Uuid> },".into());
    out
}

fn emit_intent_enum(s: &mut String, g: &Gen) {
    let variants = intent_variants(g).join("\n");
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"/// Typed screen intents. UI actions and agent `invoke` calls both end up here.
#[derive(Clone, Debug)]
pub enum @intent@ {
@variants@
}

"#,
            &[("intent", &intent_name(g)), ("variants", &variants)]
        )
    );
}

fn emit_from_invoke(s: &mut String, g: &Gen) {
    let mut arms: Vec<String> = Vec::new();
    let snake = &g.screen_snake;
    let intent = intent_name(g);

    if g.create.is_some() {
        let mut parse = Vec::new();
        for f in &g.editable_fields {
            parse.push(parse_create_field(f, g));
        }
        let bindings = g
            .editable_fields
            .iter()
            .map(|f| format!("{}: {}", f.name, f.name))
            .collect::<Vec<_>>()
            .join(", ");
        arms.push(format!(
            "            \"{snake}_create\" => {{\n{}\n                Ok({intent}::Create {{ {bindings} }})\n            }}",
            parse.join("\n")
        ));
    }

    if g.edit.is_some() {
        let mut parse =
            vec!["                let id = params::req_uuid(input, \"id\")?;".to_string()];
        for f in &g.editable_fields {
            parse.push(parse_edit_field(f, g));
        }
        let mut bindings = vec!["id: id".to_string()];
        bindings.extend(
            g.editable_fields
                .iter()
                .map(|f| format!("{}: {}", f.name, f.name)),
        );
        arms.push(format!(
            "            \"{snake}_edit\" => {{\n{}\n                Ok({intent}::Edit {{ {} }})\n            }}",
            parse.join("\n"),
            bindings.join(", ")
        ));
    }

    if g.complete.is_some() {
        arms.push(format!(
            "            \"{snake}_complete\" => {{\n                let ids = params::opt_uuid_list(input, \"ids\")?;\n                Ok({intent}::Complete {{ ids }})\n            }}"
        ));
    }
    if g.delete.is_some() {
        arms.push(format!(
            "            \"{snake}_delete\" => {{\n                let ids = params::opt_uuid_list(input, \"ids\")?;\n                Ok({intent}::Delete {{ ids }})\n            }}"
        ));
    }
    if g.bool_col.is_some() {
        arms.push(format!(
            "            \"{snake}_toggle\" => {{\n                let id = params::req_uuid(input, \"id\")?;\n                Ok({intent}::Toggle {{ id }})\n            }}"
        ));
    }
    if !g.filter_cols.is_empty() {
        let mut parse = Vec::new();
        for f in &g.filter_cols {
            match &f.ty {
                FieldType::Bool => parse.push(format!(
                    "                let {} = params::opt_bool_patch(input, {})?;",
                    f.name,
                    rs_str(&f.name)
                )),
                FieldType::Enum(en) => parse.push(format!(
                    "                let {name} = params::opt_enum_patch(input, {key}, {en}::parse, {en}::allowed())?;",
                    name = f.name,
                    key = rs_str(&f.name),
                    en = en
                )),
                _ => {}
            }
        }
        let bindings = g
            .filter_cols
            .iter()
            .map(|f| format!("{}: {}", f.name, f.name))
            .collect::<Vec<_>>()
            .join(", ");
        arms.push(format!(
            "            \"{snake}_set_filter\" => {{\n{}\n                Ok({intent}::SetFilter {{ {bindings} }})\n            }}",
            parse.join("\n")
        ));
    }
    if !g.sort_cols.is_empty() {
        arms.push(format!(
            "            \"{snake}_sort\" => {{\n                let column = params::req_enum(input, \"column\", SortColumn::parse, SortColumn::allowed())?;\n                let direction = params::opt_enum(input, \"direction\", SortDirection::parse, \"asc, desc\")?;\n                Ok({intent}::Sort {{ column, direction }})\n            }}"
        ));
    }
    arms.push(format!(
        "            \"{snake}_select\" => {{\n                let ids = params::req_uuid_list(input, \"ids\")?;\n                Ok({intent}::Select {{ ids }})\n            }}"
    ));

    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"impl @intent@ {
    /// Parses agent input for `invoke`. The runtime has already validated it against the
    /// capability schema; these helpers only convert JSON into typed values.
    #[allow(unused_variables)]
    pub fn from_invoke(name: &str, input: &Value) -> Result<Self, UserError> {
        match name {
@arms@
            other => Err(UserError::unknown_intent(other)),
        }
    }
}

"#,
            &[("intent", &intent), ("arms", &arms.join("\n"))]
        )
    );
}

fn parse_create_field(f: &FieldDef, _g: &Gen) -> String {
    let key = rs_str(&f.name);
    let name = &f.name;
    match &f.ty {
        FieldType::Text { .. } => format!("                let {name} = params::req_str(input, {key})?;"),
        FieldType::Bool => format!(
            "                let {name} = params::opt_bool(input, {key})?.unwrap_or(false);"
        ),
        FieldType::Date => format!("                let {name} = params::req_date(input, {key})?;"),
        FieldType::Optional(inner) => match inner.as_ref() {
            FieldType::Date => format!("                let {name} = params::opt_date(input, {key})?;"),
            FieldType::Enum(en) => format!(
                "                let {name} = params::opt_enum(input, {key}, {en}::parse, {en}::allowed())?;"
            ),
            FieldType::Bool => format!("                let {name} = params::opt_bool(input, {key})?;"),
            _ => format!("                let {name} = None;"),
        },
        FieldType::Enum(en) => format!(
            "                let {name} = params::opt_enum(input, {key}, {en}::parse, {en}::allowed())?.unwrap_or_default();"
        ),
        FieldType::Uuid => format!("                let {name} = params::req_uuid(input, {key})?;"),
    }
}

fn parse_edit_field(f: &FieldDef, _g: &Gen) -> String {
    let key = rs_str(&f.name);
    let name = &f.name;
    match &f.ty {
        FieldType::Text { .. } => format!("                let {name} = params::opt_str(input, {key})?;"),
        FieldType::Bool => format!("                let {name} = params::opt_bool(input, {key})?;"),
        FieldType::Date => format!("                let {name} = params::opt_date(input, {key})?;"),
        FieldType::Optional(inner) => match inner.as_ref() {
            FieldType::Date => format!("                let {name} = params::opt_date_patch(input, {key})?;"),
            FieldType::Enum(en) => format!(
                "                let {name} = params::opt_enum_patch(input, {key}, {en}::parse, {en}::allowed())?;"
            ),
            FieldType::Bool => format!("                let {name} = params::opt_bool_patch(input, {key})?;"),
            _ => format!("                let {name} = None;"),
        },
        FieldType::Enum(en) => format!(
            "                let {name} = params::opt_enum(input, {key}, {en}::parse, {en}::allowed())?;"
        ),
        FieldType::Uuid => format!("                let {name} = params::opt_uuid(input, {key})?;"),
    }
}

fn emit_clean_helpers(s: &mut String, g: &Gen) {
    let record = &g.record.name;
    let draft = format!("{record}Draft");
    let create_call = match g.create.and_then(|d| d.handler.as_ref()) {
        Some(path) => format!("{}(draft, cx)", Gen::hook_path(path)),
        None => "super::types::default_clean_draft(draft, cx)".to_string(),
    };
    let edit_call = match g.edit.and_then(|d| d.handler.as_ref()) {
        Some(path) => format!("{}(draft, cx)", Gen::hook_path(path)),
        None => "super::types::default_clean_draft(draft, cx)".to_string(),
    };
    let noun = g.noun();
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"/// Create hook for `@record@`: validates and normalizes a draft into a record.
#[allow(dead_code)]
pub fn clean_create(draft: @draft@, cx: &mut Ctx) -> Result<@record@, UserError> {
    @create_call@
}

/// Edit hook for `@record@`: validates and normalizes a draft into a record.
#[allow(dead_code)]
pub fn clean_edit(draft: @draft@, cx: &mut Ctx) -> Result<@record@, UserError> {
    @edit_call@
}

"#,
            &[
                ("record", record),
                ("draft", &draft),
                ("create_call", &create_call),
                ("edit_call", &edit_call),
            ]
        )
    );
    let _ = noun;
}

/// `Option<Option<T>>` patch: None = keep, Some(None) = clear, Some(Some(v)) = set.
fn edit_binding(f: &FieldDef, _g: &Gen) -> String {
    let name = &f.name;
    format!("                if let Some(value) = {name} {{ draft.{name} = value; }}")
}

fn filter_predicate(f: &FieldDef) -> String {
    match &f.ty {
        FieldType::Bool => format!(
            "            if let Some(expected) = self.filter.{name} {{\n                if row.{name} != expected {{\n                    return false;\n                }}\n            }}",
            name = f.name
        ),
        FieldType::Enum(_) => format!(
            "            if let Some(expected) = &self.filter.{name} {{\n                if &row.{name} != expected {{\n                    return false;\n                }}\n            }}",
            name = f.name
        ),
        _ => String::new(),
    }
}

fn sort_arm(f: &FieldDef) -> String {
    let name = &f.name;
    let var = to_camel(name);
    match &f.ty {
        FieldType::Text { .. } => format!(
            "                SortColumn::{var} => {{\n                    let ord = a.{name}.to_lowercase().cmp(&b.{name}.to_lowercase());\n                    if desc {{ ord.reverse() }} else {{ ord }}\n                }}"
        ),
        FieldType::Enum(_) | FieldType::Date => format!(
            "                SortColumn::{var} => {{\n                    let ord = a.{name}.cmp(&b.{name});\n                    if desc {{ ord.reverse() }} else {{ ord }}\n                }}"
        ),
        FieldType::Optional(inner) => match inner.as_ref() {
            FieldType::Date => format!(
                "                SortColumn::{var} => match (&a.{name}, &b.{name}) {{\n                    (Some(x), Some(y)) => if desc {{ y.cmp(x) }} else {{ x.cmp(y) }},\n                    (Some(_), None) => std::cmp::Ordering::Less,\n                    (None, Some(_)) => std::cmp::Ordering::Greater,\n                    (None, None) => std::cmp::Ordering::Equal,\n                }}"
            ),
            _ => format!(
                "                SortColumn::{var} => {{\n                    let ord = a.{name}.cmp(&b.{name});\n                    if desc {{ ord.reverse() }} else {{ ord }}\n                }}"
            ),
        },
        _ => format!(
            "                SortColumn::{var} => {{\n                    let ord = std::cmp::Ordering::Equal;\n                    if desc {{ ord.reverse() }} else {{ ord }}\n                }}"
        ),
    }
}

fn default_expr(_g: &Gen, ty: &FieldType) -> String {
    match ty {
        FieldType::Bool => "false".into(),
        FieldType::Text { .. } => "String::new()".into(),
        FieldType::Enum(name) => format!("{name}::default()"),
        FieldType::Optional(_) => "None".into(),
        FieldType::Uuid => "Uuid::from_u128(0)".into(),
        FieldType::Date => "Date::parse(\"1970-01-01\").expect(\"epoch date\")".into(),
    }
}

fn filter_json_fields(g: &Gen) -> String {
    g.filter_cols
        .iter()
        .map(|f| format!("\"{}\": self.filter.{}", f.name, f.name))
        .collect::<Vec<_>>()
        .join(", ")
}

fn emit_impl(s: &mut String, g: &Gen) {
    let state = state_name(g);
    let record = &g.record.name;
    let intent = intent_name(g);
    let noun = g.noun();
    let init_stmt = match &g.spec.app.init {
        Some(path) => format!("let items: Vec<{record}> = {}(cx);", Gen::hook_path(path)),
        None => format!("let items: Vec<{record}> = Vec::new();"),
    };
    let toast_fields_init = if g.delete.is_some() {
        "            toast: None,\n            next_toast_id: 0,\n"
    } else {
        ""
    };
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"impl @state@ {
    /// Builds the initial state. Seed rows come from the `app.init` hook when declared.
    #[allow(unused_variables)]
    pub fn new(cx: &mut Ctx) -> Self {
        @init@
        Self {
            items,
            sort: None,
            filter: Filter::default(),
            selected: Vec::new(),
@toast_init@        }
    }
"#,
            &[
                ("state", &state),
                ("init", &init_stmt),
                ("toast_init", toast_fields_init),
            ]
        )
    );

    if g.has_persistent_store() {
        s.push_str(
            r#"
    /// Allocates a fresh UUID that does not collide with existing rows (persistent stores
    /// may reload rows created by earlier sessions that reused the same seed).
    pub fn fresh_id(&self, cx: &mut Ctx) -> Uuid {
        loop {
            let id = cx.new_uuid();
            if self.items.iter().all(|row| row.id != id) {
                return id;
            }
        }
    }
"#,
        );
    }

    // ---- visible ---------------------------------------------------------------
    let filters = g
        .filter_cols
        .iter()
        .map(|f| filter_predicate(f))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let sort_block = if g.sort_cols.is_empty() {
        String::new()
    } else {
        let arms = g
            .sort_cols
            .iter()
            .map(|f| sort_arm(f))
            .collect::<Vec<_>>()
            .join("\n");
        sub(
            r#"
        if let Some(sort) = &self.sort {
            let desc = sort.direction == SortDirection::Desc;
            rows.sort_by(|a, b| match sort.column {
@arms@
            });
        }"#,
            &[("arms", &arms)],
        )
    };
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"
    /// Rows after filtering, in display order.
    pub fn visible(&self) -> Vec<&@record@> {
        let mut rows: Vec<&@record@> = self
            .items
            .iter()
            .filter(|row| {
@filters@
                true
            })
            .collect();
@sort_block@
        rows
    }
"#,
            &[
                ("record", record),
                ("filters", &filters),
                ("sort_block", &sort_block),
            ]
        )
    );

    // ---- resolve_targets ---------------------------------------------------------
    if g.complete.is_some() || g.delete.is_some() {
        let _ = writeln!(
            s,
            "{}",
            sub(
                r#"
    /// Resolves explicit ids or the current selection into existing row ids.
    fn resolve_targets(&self, ids: Option<Vec<Uuid>>) -> Result<Vec<Uuid>, UserError> {
        let ids = match ids {
            Some(ids) => ids,
            None => {
                if self.selected.is_empty() {
                    return Err(UserError::invalid("no @plural@ selected"));
                }
                self.selected.clone()
            }
        };
        let mut targets = Vec::new();
        for id in ids {
            if !self.items.iter().any(|row| row.id == id) {
                return Err(UserError::not_found(format!("@noun@ {id} not found")));
            }
            if !targets.contains(&id) {
                targets.push(id);
            }
        }
        if targets.is_empty() {
            return Err(UserError::invalid("no @plural@ selected"));
        }
        Ok(targets)
    }
"#,
                &[("plural", &g.plural()), ("noun", &noun)]
            )
        );
    }

    // ---- apply -------------------------------------------------------------------
    let mut arms: Vec<String> = Vec::new();
    if g.create.is_some() {
        let field_inits = g
            .record
            .fields
            .iter()
            .map(|f| {
                let expr = if f.name == "id" {
                    if g.has_persistent_store() {
                        "self.fresh_id(cx)".to_string()
                    } else {
                        "cx.new_uuid()".to_string()
                    }
                } else if g.editable_fields.iter().any(|e| e.name == f.name) {
                    f.name.clone()
                } else {
                    default_expr(g, &f.ty)
                };
                format!("                    {}: {},", f.name, expr)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let bindings = g
            .editable_fields
            .iter()
            .map(|f| f.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        arms.push(sub(
            r#"            @intent@::Create { @bindings@ } => {
                let draft = @draft@ {
@field_inits@
                };
                let record = clean_create(draft, cx)?;
                let id = record.id;
                self.items.push(record);
                Ok(TransitionOutcome::ok(json!({ "id": id }))
                    .with_delta(json!({ "rows_added": [id] }))
                    .undoable(true))
            }"#,
            &[
                ("intent", &intent),
                ("bindings", &bindings),
                ("draft", &format!("{record}Draft")),
                ("field_inits", &field_inits),
            ],
        ));
    }
    if g.edit.is_some() {
        let bindings = g
            .editable_fields
            .iter()
            .map(|f| f.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let with_id = if bindings.is_empty() {
            "id".to_string()
        } else {
            format!("id, {bindings}")
        };
        let bind_lines = g
            .editable_fields
            .iter()
            .map(|f| edit_binding(f, g))
            .collect::<Vec<_>>()
            .join("\n");
        arms.push(sub(
            r#"            @intent@::Edit { @with_id@ } => {
                let index = self
                    .items
                    .iter()
                    .position(|row| row.id == id)
                    .ok_or_else(|| UserError::not_found(format!("@noun@ {id} not found")))?;
                let mut draft = self.items[index].draft();
@bind_lines@
                let record = clean_edit(draft, cx)?;
                self.items[index] = record;
                Ok(TransitionOutcome::ok(json!({ "id": id }))
                    .with_delta(json!({ "rows_updated": [id] }))
                    .undoable(true))
            }"#,
            &[
                ("intent", &intent),
                ("with_id", &with_id),
                ("noun", &noun),
                ("bind_lines", &bind_lines),
            ],
        ));
    }
    if g.complete.is_some() {
        let bool_field = g.bool_col.map(|f| f.name.clone()).unwrap_or_default();
        arms.push(sub(
            r#"            @intent@::Complete { ids } => {
                let targets = self.resolve_targets(ids)?;
                let mut completed = Vec::new();
                for id in targets {
                    if let Some(row) = self.items.iter_mut().find(|row| row.id == id) {
                        if !row.@field@ {
                            row.@field@ = true;
                            completed.push(id);
                        }
                    }
                }
                Ok(TransitionOutcome::ok(json!({ "completed": completed }))
                    .with_delta(json!({ "rows_updated": completed }))
                    .undoable(true))
            }"#,
            &[("intent", &intent), ("field", &bool_field)],
        ));
    }
    if g.delete.is_some() {
        arms.push(sub(
            r#"            @intent@::Delete { ids } => {
                let targets = self.resolve_targets(ids)?;
                self.items.retain(|row| !targets.contains(&row.id));
                self.selected.retain(|id| !targets.contains(id));
                self.next_toast_id += 1;
                let toast_id = self.next_toast_id;
                let message = if targets.len() == 1 {
                    "Deleted 1 @noun@".to_string()
                } else {
                    format!("Deleted {} @plural@", targets.len())
                };
                self.toast = Some(Toast {
                    id: toast_id,
                    message: message.clone(),
                });
                Ok(TransitionOutcome::ok(json!({ "deleted": targets }))
                    .with_delta(json!({ "rows_removed": targets }))
                    .with_effect(Effect::Notify {
                        level: NotifyLevel::Info,
                        message: message.clone(),
                    })
                    .with_effect(Effect::Timer {
                        name: format!("toast:{toast_id}"),
                        after_ms: 5000,
                    })
                    .undoable(true))
            }"#,
            &[
                ("intent", &intent),
                ("noun", &noun),
                ("plural", &g.plural()),
            ],
        ));
    }
    if let Some(bool_field) = g.bool_col {
        let fname = &bool_field.name;
        arms.push(sub(
            r#"            @intent@::Toggle { id } => {
                let row = self
                    .items
                    .iter_mut()
                    .find(|row| row.id == id)
                    .ok_or_else(|| UserError::not_found(format!("@noun@ {id} not found")))?;
                row.@field@ = !row.@field@;
                let value = row.@field@;
                Ok(TransitionOutcome::ok(json!({ "id": id, "value": value }))
                    .with_delta(json!({ "rows_updated": [id] }))
                    .undoable(true))
            }"#,
            &[("intent", &intent), ("noun", &noun), ("field", fname)],
        ));
    }
    if !g.filter_cols.is_empty() {
        let bind_lines = g
            .filter_cols
            .iter()
            .map(|f| format!("                if let Some(value) = {} {{\n                    self.filter.{} = value;\n                }}", f.name, f.name))
            .collect::<Vec<_>>()
            .join("\n");
        let bindings = g
            .filter_cols
            .iter()
            .map(|f| f.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let filter_fields = filter_json_fields(g);
        arms.push(sub(
            r#"            @intent@::SetFilter { @bindings@ } => {
@bind_lines@
                Ok(TransitionOutcome::ok(json!({ "filters": { @filter_fields@ } })))
            }"#,
            &[
                ("intent", &intent),
                ("bindings", &bindings),
                ("bind_lines", &bind_lines),
                ("filter_fields", &filter_fields),
            ],
        ));
    }
    if !g.sort_cols.is_empty() {
        arms.push(sub(
            r#"            @intent@::Sort { column, direction } => {
                let direction = match direction {
                    Some(direction) => direction,
                    None => match &self.sort {
                        Some(current) if current.column == column => current.direction.opposite(),
                        _ => SortDirection::Asc,
                    },
                };
                self.sort = Some(SortSpec { column, direction });
                Ok(TransitionOutcome::ok(json!({
                    "sort": { "column": column.as_str(), "direction": direction.as_str() }
                })))
            }"#,
            &[("intent", &intent)],
        ));
    }
    arms.push(sub(
        r#"            @intent@::Select { ids } => {
                let mut selected = Vec::new();
                for id in ids {
                    if !self.items.iter().any(|row| row.id == id) {
                        return Err(UserError::not_found(format!("@noun@ {id} not found")));
                    }
                    if !selected.contains(&id) {
                        selected.push(id);
                    }
                }
                self.selected = selected;
                Ok(TransitionOutcome::ok(json!({ "selected": self.selected })))
            }"#,
        &[("intent", &intent), ("noun", &noun)],
    ));

    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"
    /// Applies a screen intent as a pure transition. All mutations, effects and deltas are
    /// produced here; the runtime only executes what is returned.
    pub fn apply(&mut self, intent: @intent@, cx: &mut Ctx) -> Result<TransitionOutcome, UserError> {
        match intent {
@arms@
        }
    }
"#,
            &[("intent", &intent), ("arms", &arms.join("\n"))]
        )
    );

    // ---- to_state_json / describe_state ---------------------------------------------
    let filters_json = filter_json_fields(g);
    let toast_state_line = if g.delete.is_some() {
        "\n            \"toast\": self.toast,"
    } else {
        ""
    };
    let toast_desc_line = if g.delete.is_some() {
        "\n            \"toast\": self.toast.as_ref().map(|toast| toast.message.clone()),"
    } else {
        ""
    };
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"
    /// Logical state of the screen, used by `expect state` queries and as the state hash input.
    pub fn to_state_json(&self) -> Value {
        let visible = self.visible();
        json!({
            "items": visible,
            "total": self.items.len(),
            "visible": visible.len(),
            "filters": { @filters@ },
            "sort": self.sort,
            "selected": self.selected,@toast_state_line@
        })
    }

    /// Compact summary used by `describe`.
    pub fn describe_state(&self) -> Value {
        let visible = self.visible().len();
        json!({
            "total": self.items.len(),
            "visible": visible,
            "filters": { @filters@ },
            "sort": self.sort,
            "selected": self.selected,@toast_desc_line@
        })
    }
"#,
            &[
                ("filters", &filters_json),
                ("toast_state_line", toast_state_line),
                ("toast_desc_line", toast_desc_line),
            ]
        )
    );

    // ---- build_screen ----------------------------------------------------------------
    emit_build_screen(s, g, record);
}

fn filter_value_expr(f: &FieldDef, state: &str) -> String {
    match &f.ty {
        FieldType::Bool => {
            if f.name == "done" {
                format!(
                    "match {state}.filter.{name} {{ None => \"All\", Some(false) => \"Open\", Some(true) => \"Done\" }}",
                    name = f.name
                )
            } else {
                format!(
                    "match {state}.filter.{name} {{ None => \"All\", Some(false) => \"No\", Some(true) => \"Yes\" }}",
                    name = f.name
                )
            }
        }
        FieldType::Enum(_) => format!(
            "match &{state}.filter.{name} {{ None => \"All\", Some(value) => value.as_str() }}",
            name = f.name
        ),
        _ => "\"All\"".into(),
    }
}

fn filter_options_desc(f: &FieldDef) -> String {
    match &f.ty {
        FieldType::Bool => {
            if f.name == "done" {
                "Options: All, Open, Done".into()
            } else {
                "Options: All, No, Yes".into()
            }
        }
        FieldType::Enum(_) => "Options: All, {}".to_string(),
        _ => String::new(),
    }
}

fn emit_build_screen(s: &mut String, g: &Gen, record: &str) {
    let screen = &g.screen.name;
    let state = state_name(g);
    let noun = g.noun();
    let plural = g.plural();
    let _ = writeln!(
        s,
        "\n    /// Builds the semantic tree of the {screen} screen. `enabled` is false while a modal dialog is open.",
        screen = screen
    );
    let _ = writeln!(
        s,
        "    pub fn build_screen(&self, enabled: bool) -> Node {{"
    );
    let _ = writeln!(
        s,
        "        let heading = Node::new({}, Role::Heading, {}).enabled(enabled);",
        rs_str(&format!("screens.{screen}/heading")),
        rs_str(screen)
    );
    let _ = writeln!(s, "        let mut toolbar_children = Vec::new();");
    if g.open_create_from_ui {
        let label = g.create.map(|d| d.title.clone()).unwrap_or_default();
        let _ = writeln!(
            s,
            "        toolbar_children.push(Node::new({}, Role::Button, {}).action(Action::Click).enabled(enabled));",
            rs_str(&format!("screens.{screen}/toolbar/new")),
            rs_str(&label)
        );
    }
    for bulk in ["complete", "delete"] {
        let declared = if bulk == "complete" {
            g.complete
        } else {
            g.delete
        };
        if let Some(decl) = declared {
            if g.screen.table.bulk.iter().any(|b| b == bulk) {
                let _ = writeln!(
                    s,
                    "        toolbar_children.push(\n            Node::new({}, Role::Button, {})\n                .action(Action::Click)\n                .enabled(enabled && !self.selected.is_empty()),\n        );",
                    rs_str(&format!("screens.{screen}/toolbar/{bulk}")),
                    rs_str(&decl.title)
                );
            }
        }
    }
    for (i, f) in g.filter_cols.iter().enumerate() {
        let options = match &f.ty {
            FieldType::Enum(en) => format!("format!(\"Options: All, {{}}\", {en}::allowed())"),
            _ => rs_str(&filter_options_desc(f)),
        };
        let label = format!("Filter: {}", to_title(&f.name));
        let _ = writeln!(
            s,
            "        toolbar_children.push(\n            Node::new({id}, Role::Combobox, {label})\n                .value({value})\n                .description({options})\n                .action(Action::SetValue)\n                .enabled(enabled)\n                .source({source}),\n        );",
            id = rs_str(&format!("screens.{screen}/toolbar/filter/{}", f.name)),
            label = rs_str(&label),
            value = filter_value_expr(f, "self"),
            options = options,
            source = rs_str(&format!("/patterns/{screen}/table/filterable/{i}")),
        );
    }
    let _ = writeln!(
        s,
        "        let toolbar = Node::new({}, Role::Toolbar, {})\n            .enabled(enabled)\n            .children(toolbar_children);",
        rs_str(&format!("screens.{screen}/toolbar")),
        rs_str(&format!("{screen} toolbar"))
    );

    // headers
    let _ = writeln!(s, "        let mut table_children = Vec::new();");
    for (i, col) in g.screen.table.columns.iter().enumerate() {
        let Some(f) = g.record.field(col) else {
            continue;
        };
        let label = to_title(&f.name);
        let header_id = format!("screens.{screen}/table/header/{}", f.name);
        let header_expr = format!(
            "Node::new({}, Role::ColumnHeader, {})",
            rs_str(&header_id),
            rs_str(&label)
        );
        let sortable = g.sort_cols.iter().any(|c| c.name == f.name);
        let _ = writeln!(
            s,
            "        let {}header = {header_expr}.enabled(enabled).source({});",
            if sortable { "mut " } else { "" },
            rs_str(&format!("/patterns/{screen}/table/columns/{i}"))
        );
        if sortable {
            let _ = writeln!(s, "        header = header.action(Action::Click);");
            let _ = writeln!(
                s,
                "        if let Some(sort) = &self.sort {{\n            if sort.column == SortColumn::{var} {{\n                header = header.value(sort.direction.as_str());\n            }}\n        }}",
                var = to_camel(&f.name)
            );
        }
        let _ = writeln!(s, "        table_children.push(header);");
    }
    let _ = writeln!(s, "        let rows = self.visible();");
    let _ = writeln!(s, "        for row in &rows {{");
    let _ = writeln!(
        s,
        "            table_children.push(self.build_row_node(row, enabled));"
    );
    let _ = writeln!(s, "        }}");
    let _ = writeln!(
        s,
        "        if rows.is_empty() {{\n            table_children.push(self.build_empty_node(enabled));\n        }}"
    );
    let _ = writeln!(
        s,
        "        let table = Node::new({}, Role::Table, {})\n            .enabled(enabled)\n            .source({})\n            .children(table_children);",
        rs_str(&format!("screens.{screen}/table")),
        rs_str(screen),
        rs_str(&format!("/patterns/{screen}/table")),
    );
    let _ = writeln!(
        s,
        "        let mut children = vec![heading, toolbar, table];"
    );
    if g.delete.is_some() {
        let _ = writeln!(
            s,
            "        if let Some(toast) = &self.toast {{\n            children.push(\n                Node::new({}, Role::Toast, toast.message.clone())\n                    .action(Action::Click)\n                    .enabled(enabled),\n            );\n        }}",
            rs_str(&format!("screens.{screen}/toast"))
        );
    }
    let _ = writeln!(
        s,
        "        Node::new({}, Role::Screen, {})\n            .enabled(enabled)\n            .source({})\n            .children(children)\n    }}\n",
        rs_str(&format!("screens.{screen}")),
        rs_str(screen),
        rs_str(&format!("/screens/{screen}")),
    );
    let _ = state;
    let _ = record;
    let _ = noun;
    let _ = plural;

    emit_row_helpers(s, g);
    emit_patch_screen(s, g);
}

fn emit_row_helpers(s: &mut String, g: &Gen) {
    let screen = &g.screen.name;
    let record = &g.record.name;
    let snake = &g.screen_snake;
    let store = rs_str(&format!("store:{snake}"));
    let _ = writeln!(
        s,
        "\n    /// Builds the semantic node for one table row.\n    pub fn build_row_node(&self, row: &{record}, enabled: bool) -> Node {{\n        let mut cells = Vec::new();"
    );
    for (i, col) in g.screen.table.columns.iter().enumerate() {
        let Some(f) = g.record.field(col) else {
            continue;
        };
        let label = to_title(&f.name);
        let cell_id = format!(
            "format!({}, row.id)",
            rs_str(&format!("screens.{screen}/table/row/{{}}/{}", f.name))
        );
        let source = rs_str(&format!("/patterns/{screen}/table/columns/{i}"));
        let name = &f.name;
        match &f.ty {
            FieldType::Bool => {
                let _ = writeln!(
                    s,
                    "        cells.push(\n            Node::new({cell_id}, Role::Checkbox, {label})\n                .checked(row.{name})\n                .action(Action::Click)\n                .enabled(enabled)\n                .source({source}),\n        );",
                    cell_id = cell_id,
                    label = rs_str(&label),
                    name = name,
                    source = source,
                );
            }
            FieldType::Enum(en) => {
                let _ = writeln!(
                    s,
                    "        let mut cell = Node::new({cell_id}, Role::Combobox, {label})\n            .value(row.{name}.as_str())\n            .description(format!(\"Options: {{}}\", {en}::allowed()))\n            .enabled(enabled)\n            .origin(Origin::app_data({store}))\n            .source({source});",
                    cell_id = cell_id,
                    label = rs_str(&label),
                    name = name,
                    en = en,
                    store = store,
                    source = source,
                );
                if g.inline_editable(f) {
                    let _ = writeln!(s, "        cell = cell.action(Action::SetValue);");
                }
                let _ = writeln!(s, "        cells.push(cell);");
            }
            FieldType::Text { .. } => {
                let _ = writeln!(
                    s,
                    "        let mut cell = Node::new({cell_id}, Role::Cell, {label})\n            .value(row.{name}.clone())\n            .enabled(enabled)\n            .origin(Origin::app_data({store}))\n            .source({source});",
                    cell_id = cell_id,
                    label = rs_str(&label),
                    name = name,
                    store = store,
                    source = source,
                );
                if g.inline_editable(f) {
                    let _ = writeln!(s, "        cell = cell.action(Action::SetText);");
                }
                let _ = writeln!(s, "        cells.push(cell);");
            }
            FieldType::Date | FieldType::Optional(_) => {
                let value_expr = if matches!(f.ty, FieldType::Optional(_)) {
                    format!("row.{name}.map(|date| date.to_string()).unwrap_or_default()")
                } else {
                    format!("row.{name}.to_string()")
                };
                let _ = writeln!(
                    s,
                    "        let mut cell = Node::new({cell_id}, Role::Cell, {label})\n            .value({value_expr})\n            .enabled(enabled)\n            .origin(Origin::app_data({store}))\n            .source({source});",
                    cell_id = cell_id,
                    label = rs_str(&label),
                    value_expr = value_expr,
                    store = store,
                    source = source,
                );
                let date_like = match &f.ty {
                    FieldType::Date => true,
                    FieldType::Optional(inner) => matches!(**inner, FieldType::Date),
                    _ => false,
                };
                if date_like && g.inline_editable(f) {
                    let _ = writeln!(s, "        cell = cell.action(Action::SetText);");
                }
                let _ = writeln!(s, "        cells.push(cell);");
            }
            FieldType::Uuid => {
                let _ = writeln!(
                    s,
                    "        cells.push(Node::new({cell_id}, Role::Cell, {label}).value(row.{name}.to_string()).enabled(enabled).origin(Origin::app_data({store})));",
                    cell_id = cell_id,
                    label = rs_str(&label),
                    name = name,
                    store = store,
                );
            }
        }
    }
    if g.open_edit_from_ui {
        let label = g.edit.map(|d| d.title.clone()).unwrap_or_default();
        let _ = writeln!(
            s,
            "        cells.push(\n            Node::new(\n                format!({}, row.id),\n                Role::Button,\n                {},\n            )\n            .action(Action::Click)\n            .enabled(enabled),\n        );",
            rs_str(&format!("screens.{screen}/table/row/{{}}/edit")),
            rs_str(&label)
        );
    }
    let row_label = g
        .record
        .fields
        .iter()
        .find(|f| matches!(f.ty, FieldType::Text { .. }) && f.name != "id")
        .map(|f| format!("row.{}.clone()", f.name))
        .unwrap_or_else(|| format!("\"{}\"", g.record.name));
    let _ = writeln!(
        s,
        "        Node::new(format!({}, row.id), Role::Row, {row_label})\n            .action(Action::Select)\n            .selected(self.selected.contains(&row.id))\n            .enabled(enabled)\n            .origin(Origin::app_data({store}))\n            .children(cells)\n    }}",
        rs_str(&format!("screens.{screen}/table/row/{{}}")),
        row_label = row_label,
        store = store,
    );
    let _ = writeln!(
        s,
        "\n    /// Builds the empty-table status row.\n    pub fn build_empty_node(&self, enabled: bool) -> Node {{\n        let empty = if self.items.is_empty() {{ {} }} else {{ {} }};\n        Node::new({}, Role::Status, empty)\n            .enabled(enabled)\n            .origin(Origin::chrome(\"framework\"))\n    }}",
        rs_str(&format!("No {} yet.", g.plural())),
        rs_str(&format!("No {} match the current filters.", g.plural())),
        rs_str(&format!("screens.{screen}/table/empty")),
    );
}

fn toolbar_indices<'a>(g: &Gen<'a>) -> (Option<usize>, Option<usize>, Vec<(usize, &'a FieldDef)>) {
    let mut next = 0usize;
    if g.open_create_from_ui {
        next += 1;
    }
    let complete = if g.complete.is_some() && g.screen.table.bulk.iter().any(|b| b == "complete") {
        let index = next;
        next += 1;
        Some(index)
    } else {
        None
    };
    let delete = if g.delete.is_some() && g.screen.table.bulk.iter().any(|b| b == "delete") {
        let index = next;
        next += 1;
        Some(index)
    } else {
        None
    };
    let filters = g
        .filter_cols
        .iter()
        .map(|f| {
            let index = next;
            next += 1;
            (index, *f)
        })
        .collect();
    (complete, delete, filters)
}

fn emit_patch_screen(s: &mut String, g: &Gen) {
    let screen = &g.screen.name;
    let state = state_name(g);
    let record = &g.record.name;
    let screen_id = rs_str(&format!("screens.{screen}"));
    let heading_id = rs_str(&format!("screens.{screen}/heading"));
    let toolbar_id = rs_str(&format!("screens.{screen}/toolbar"));
    let table_id = rs_str(&format!("screens.{screen}/table"));
    let empty_id = rs_str(&format!("screens.{screen}/table/empty"));
    let row_fmt = rs_str(&format!("screens.{screen}/table/row/{{}}"));
    let toast_id = rs_str(&format!("screens.{screen}/toast"));
    let header_count = g.screen.table.columns.len();

    let mut header_ids: Vec<String> = Vec::new();
    for col in &g.screen.table.columns {
        let Some(f) = g.record.field(col) else {
            continue;
        };
        header_ids.push(rs_str(&format!("screens.{screen}/table/header/{}", f.name)));
    }
    let header_ids_vec = if header_ids.is_empty() {
        "Vec::new()".to_string()
    } else {
        format!(
            "vec![{}]",
            header_ids
                .iter()
                .map(|id| format!("{id}.to_string()"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };

    let old_screen_toast = if g.delete.is_some() {
        format!(
            "        if old.toast.is_some() {{\n            old_screen_ids.push({toast_id}.to_string());\n        }}\n"
        )
    } else {
        String::new()
    };
    let old_screen_mut = if g.delete.is_some() { "mut " } else { "" };

    let (complete_idx, delete_idx, filters) = toolbar_indices(g);
    let mut button_updates = String::new();
    for (maybe_idx, intent, id) in [
        (complete_idx, g.complete, "complete"),
        (delete_idx, g.delete, "delete"),
    ] {
        let (Some(idx), Some(_)) = (maybe_idx, intent) else {
            continue;
        };
        let button_id = format!("screens.{screen}/toolbar/{id}");
        let _ = writeln!(
            button_updates,
            "        if enabled_old != enabled_new || old.selected.is_empty() != self.selected.is_empty() {{\n            let path = child_path(screen_path, &[1, {idx}]);\n            let Some(node) = node_at_path(previous, &path) else {{\n                return false;\n            }};\n            if node.id != {} {{\n                return false;\n            }}\n            push_enabled_override(ops, &path, node, enabled_new && !self.selected.is_empty());\n        }}",
            rs_str(&button_id)
        );
    }

    let mut filter_updates = String::new();
    for (idx, f) in filters {
        let filter_id = format!("screens.{screen}/toolbar/filter/{}", f.name);
        let old_expr = filter_value_expr(f, "old");
        let new_expr = filter_value_expr(f, "self");
        let _ = writeln!(
            filter_updates,
            "        let old_filter_value = {old_expr};\n        let new_filter_value = {new_expr};\n        if old_filter_value != new_filter_value {{\n            let path = child_path(screen_path, &[1, {idx}]);\n            let Some(node) = node_at_path(previous, &path) else {{\n                return false;\n            }};\n            if node.id != {} {{\n                return false;\n            }}\n            let mut fields = NodeFields::from_node(node);\n            fields.value = Some(new_filter_value.to_string());\n            ops.push(NodePatch::UpdateFields {{\n                target: NodeLocation::new(path, node.id.clone()),\n                fields,\n            }});\n        }}\n",
            rs_str(&filter_id)
        );
    }

    let mut header_updates = String::new();
    for f in &g.sort_cols {
        let Some(idx) = g.screen.table.columns.iter().position(|c| c == &f.name) else {
            continue;
        };
        let header_id = format!("screens.{screen}/table/header/{}", f.name);
        let variant = format!("SortColumn::{}", to_camel(&f.name));
        let _ = writeln!(
            header_updates,
            "        let old_header_value = match &old.sort {{\n            Some(sort) if sort.column == {variant} => Some(sort.direction.as_str()),\n            _ => None,\n        }};\n        let new_header_value = match &self.sort {{\n            Some(sort) if sort.column == {variant} => Some(sort.direction.as_str()),\n            _ => None,\n        }};\n        if old_header_value != new_header_value {{\n            let path = child_path(screen_path, &[2, {idx}]);\n            let Some(node) = node_at_path(previous, &path) else {{\n                return false;\n            }};\n            if node.id != {} {{\n                return false;\n            }}\n            let mut fields = NodeFields::from_node(node);\n            fields.value = new_header_value.map(str::to_string);\n            ops.push(NodePatch::UpdateFields {{\n                target: NodeLocation::new(path, node.id.clone()),\n                fields,\n            }});\n        }}\n",
            rs_str(&header_id)
        );
    }

    let ending = if g.delete.is_some() {
        String::new()
    } else {
        "        true\n".to_string()
    };
    let toast_patch = if g.delete.is_some() {
        format!(
            "        if let (Some(old_toast), Some(new_toast)) = (&old.toast, &self.toast) {{\n            if old_toast.message != new_toast.message {{\n                let path = child_path(screen_path, &[3]);\n                let Some(node) = node_at_path(previous, &path) else {{\n                    return false;\n                }};\n                if node.id != {toast_id} {{\n                    return false;\n                }}\n                let mut fields = NodeFields::from_node(node);\n                fields.label = new_toast.message.clone();\n                ops.push(NodePatch::UpdateFields {{\n                    target: NodeLocation::new(path, node.id.clone()),\n                    fields,\n                }});\n            }}\n        }}\n        let mut desired_screen_ids = old_screen_ids;\n        let mut screen_inserts: Vec<(String, Node)> = Vec::new();\n        if let Some(toast) = &self.toast {{\n            if old.toast.is_none() {{\n                desired_screen_ids.push({toast_id}.to_string());\n                screen_inserts.push((\n                    {toast_id}.to_string(),\n                    Node::new({toast_id}, Role::Toast, toast.message.clone())\n                        .action(Action::Click)\n                        .enabled(enabled_new),\n                ));\n            }}\n        }} else {{\n            desired_screen_ids.retain(|id| id != {toast_id});\n        }}\n        let screen_location = NodeLocation::new(screen_path.to_vec(), screen.id.clone());\n        push_reconcile_children(\n            ops,\n            &screen_location,\n            &screen.children,\n            &desired_screen_ids,\n            &screen_inserts,\n        )\n"
        )
    } else {
        String::new()
    };

    let template = r#"
    /// Computes incremental screen patch operations from `old` state to `self`.
    ///
    /// Returns false when `previous` does not structurally match `old`, so the caller
    /// falls back to the full shared view.
    pub(crate) fn patch_screen(
        &self,
        old: &@state@,
        enabled_old: bool,
        enabled_new: bool,
        previous: &SemanticTree,
        screen_path: &[usize],
        ops: &mut Vec<NodePatch>,
    ) -> bool {
        let Some(screen) = node_at_path(previous, screen_path) else {
            return false;
        };
        if screen.id != @screen_id@ {
            return false;
        }
        let old_visible = old.visible();
        let new_visible = self.visible();
        let @old_screen_mut@old_screen_ids = vec![
            @heading_id@.to_string(),
            @toolbar_id@.to_string(),
            @table_id@.to_string(),
        ];
@old_screen_toast@        if !children_ids_match(&screen.children, &old_screen_ids) {
            return false;
        }
        let Some(table) = screen.children.get(2) else {
            return false;
        };
        let mut old_table_ids: Vec<String> = @header_ids_vec@;
        for row in &old_visible {
            old_table_ids.push(format!(@row_fmt@, row.id));
        }
        if old_visible.is_empty() {
            old_table_ids.push(@empty_id@.to_string());
        }
        if !children_ids_match(&table.children, &old_table_ids) {
            return false;
        }
        if enabled_old != enabled_new {
            push_subtree_enabled(ops, screen, screen_path, enabled_new);
        }
@button_updates@@filter_updates@@header_updates@        let old_row_map: HashMap<Uuid, &@record@> = old_visible.iter().map(|row| (row.id, *row)).collect();
        let new_row_map: HashMap<Uuid, &@record@> = new_visible.iter().map(|row| (row.id, *row)).collect();
        for (old_index, old_row) in old_visible.iter().enumerate() {
            let old_row = *old_row;
            let Some(new_row) = new_row_map.get(&old_row.id).copied() else {
                continue;
            };
            let selected_before = old.selected.contains(&old_row.id);
            let selected_after = self.selected.contains(&old_row.id);
            if *old_row == *new_row && selected_before == selected_after {
                continue;
            }
            let Some(old_node) = table.children.get(@header_count@ + old_index) else {
                return false;
            };
            let new_node = self.build_row_node(new_row, enabled_new);
            let path = child_path(screen_path, &[2, @header_count@ + old_index]);
            if !push_node_updates(ops, old_node, &new_node, &path) {
                return false;
            }
        }
        let mut desired_table_ids: Vec<String> = @header_ids_vec@;
        let mut table_inserts: Vec<(String, Node)> = Vec::new();
        for row in &new_visible {
            let row_id = format!(@row_fmt@, row.id);
            desired_table_ids.push(row_id.clone());
            if !old_row_map.contains_key(&row.id) {
                table_inserts.push((row_id, self.build_row_node(row, enabled_new)));
            }
        }
        if new_visible.is_empty() {
            let empty_id = @empty_id@.to_string();
            desired_table_ids.push(empty_id.clone());
            if old_visible.is_empty() {
                let Some(old_empty) = table.children.get(@header_count@) else {
                    return false;
                };
                let new_empty = self.build_empty_node(enabled_new);
                let path = child_path(screen_path, &[2, @header_count@]);
                if !push_node_updates(ops, old_empty, &new_empty, &path) {
                    return false;
                }
            } else {
                table_inserts.push((empty_id, self.build_empty_node(enabled_new)));
            }
        }
        let table_path = child_path(screen_path, &[2]);
        if !push_reconcile_children(
            ops,
            &NodeLocation::new(table_path, table.id.clone()),
            &table.children,
            &desired_table_ids,
            &table_inserts,
        ) {
            return false;
        }
@toast_patch@@ending@    }
"#;
    let rendered = sub(
        template,
        &[
            ("state", &state),
            ("screen_id", &screen_id),
            ("heading_id", &heading_id),
            ("toolbar_id", &toolbar_id),
            ("table_id", &table_id),
            ("empty_id", &empty_id),
            ("row_fmt", &row_fmt),
            ("header_ids_vec", &header_ids_vec),
            ("header_count", &header_count.to_string()),
            ("old_screen_mut", old_screen_mut),
            ("old_screen_toast", &old_screen_toast),
            ("button_updates", &button_updates),
            ("filter_updates", &filter_updates),
            ("header_updates", &header_updates),
            ("record", record),
            ("toast_patch", &toast_patch),
            ("ending", &ending),
        ],
    );
    s.push_str(&rendered);
    s.push_str("}\n");
}
