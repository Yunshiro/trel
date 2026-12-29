use crate::{rs_str, Gen};
use std::fmt::Write;
use trel_spec::{EnumType, FieldType};

pub fn emit_mod(g: &Gen) -> String {
    let mut s = String::new();
    s.push_str(&g.header);
    s.push_str("//! Generated module. Run `trel gen` after editing app.toml.\n\n");
    s.push_str("pub mod app;\n");
    s.push_str("pub mod types;\n");
    if g.has_persistent_store() {
        s.push_str("pub mod store;\n");
    }
    let _ = writeln!(s, "pub mod {};", g.screen_snake);
    if let Some(dialog_snake) = &g.dialog_snake {
        let _ = writeln!(s, "pub mod {dialog_snake};");
    }
    let _ = writeln!(s, "\npub use app::{};", g.app_struct);
    let _ = writeln!(
        s,
        "/// App type used by `#[trel::test(screen = \"{}\")]`.\npub type {} = app::{};",
        g.screen.name, g.test_alias, g.app_struct
    );
    s
}

pub fn emit_types(g: &Gen) -> String {
    let mut s = String::new();
    s.push_str(&g.header);
    s.push_str("//! Record, enum and draft types generated from app.toml.\n\n");
    s.push_str("use serde::{Deserialize, Serialize};\n");
    s.push_str("use trel::prelude::*;\n\n");
    for e in g.enums.values() {
        emit_enum(&mut s, e);
    }
    emit_record(&mut s, g);
    emit_draft(&mut s, g);
    emit_default_cleaner(&mut s, g);
    s
}

fn emit_enum(s: &mut String, e: &EnumType) {
    let name = &e.name;
    let default_variant = e.default_variant();
    let _ = writeln!(
        s,
        "#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]"
    );
    let _ = writeln!(s, "pub enum {name} {{");
    for v in &e.variants {
        if v == default_variant {
            let _ = writeln!(s, "    #[default]");
        }
        let _ = writeln!(s, "    {v},");
    }
    let _ = writeln!(s, "}}\n");

    let _ = writeln!(s, "impl {name} {{");
    let all = e
        .variants
        .iter()
        .map(|v| format!("{name}::{v}"))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(
        s,
        "    pub const ALL: [{name}; {}] = [{all}];",
        e.variants.len()
    );
    let _ = writeln!(s, "    pub fn as_str(self) -> &'static str {{");
    let _ = writeln!(s, "        match self {{");
    for v in &e.variants {
        let _ = writeln!(s, "            {name}::{v} => {v:?},");
    }
    let _ = writeln!(s, "        }}\n    }}\n");

    let _ = writeln!(s, "    pub fn parse(s: &str) -> Option<Self> {{");
    let _ = writeln!(s, "        match s {{");
    for v in &e.variants {
        let _ = writeln!(s, "            {v:?} => Some({name}::{v}),");
    }
    let _ = writeln!(s, "            _ => None,");
    let _ = writeln!(s, "        }}\n    }}\n");

    let allowed = e.variants.join(", ");
    let _ = writeln!(
        s,
        "    /// Comma-separated list of allowed values, for error messages.\n    pub fn allowed() -> &'static str {{ {allowed:?} }}"
    );
    let _ = writeln!(s, "}}\n");

    let _ = writeln!(
        s,
        "impl std::fmt::Display for {name} {{\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{\n        f.write_str(self.as_str())\n    }}\n}}\n"
    );
}

fn emit_record(s: &mut String, g: &Gen) {
    let _ = writeln!(
        s,
        "#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]"
    );
    let _ = writeln!(s, "pub struct {} {{", g.record.name);
    for f in &g.record.fields {
        let _ = writeln!(s, "    pub {}: {},", f.name, g.rust_ty(&f.ty));
    }
    let _ = writeln!(s, "}}\n");
}

fn emit_draft(s: &mut String, g: &Gen) {
    let rec = &g.record.name;
    let draft = format!("{rec}Draft");
    let _ = writeln!(
        s,
        "/// Editable copy of `{rec}`. Passed to `clean_draft` hooks; `From<{draft}>` turns it back into `{rec}`."
    );
    let _ = writeln!(
        s,
        "#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]"
    );
    let _ = writeln!(s, "pub struct {draft} {{");
    for f in &g.record.fields {
        let _ = writeln!(s, "    pub {}: {},", f.name, g.rust_ty(&f.ty));
    }
    let _ = writeln!(s, "}}\n");

    let fields_from = g
        .record
        .fields
        .iter()
        .map(|f| format!("{}: draft.{}", f.name, f.name))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(
        s,
        "impl From<{draft}> for {rec} {{\n    fn from(draft: {draft}) -> Self {{\n        {rec} {{ {fields_from} }}\n    }}\n}}\n"
    );

    let fields_clone = g
        .record
        .fields
        .iter()
        .map(|f| format!("{}: self.{}.clone()", f.name, f.name))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(
        s,
        "#[allow(dead_code, clippy::clone_on_copy)]\nimpl {rec} {{\n    /// Copies this record into an editable draft (used when opening edit forms).\n    pub fn draft(&self) -> {draft} {{\n        {draft} {{ {fields_clone} }}\n    }}\n}}\n"
    );
}

fn emit_default_cleaner(s: &mut String, g: &Gen) {
    let rec = &g.record.name;
    let draft = format!("{rec}Draft");
    let _ = writeln!(
        s,
        "/// Default create/edit hook: trims text fields and enforces `Text(min..=max)` constraints.\n/// Used when an intent declares no `handler`."
    );
    let _ = writeln!(s, "#[allow(dead_code)]");
    let _ = writeln!(
        s,
        "pub fn default_clean_draft(draft: {draft}, _cx: &mut Ctx) -> Result<{rec}, UserError> {{"
    );
    let _ = writeln!(s, "    let mut record: {rec} = draft.into();");
    for f in &g.record.fields {
        if let FieldType::Text { min, max } = &f.ty {
            let _ = writeln!(
                s,
                "    record.{name} = record.{name}.trim().to_owned();",
                name = f.name
            );
            if let Some(min) = min {
                if *min > 0 {
                    let msg = if *min == 1 {
                        format!("{} must not be empty", f.name)
                    } else {
                        format!("{} must be at least {min} characters", f.name)
                    };
                    let _ = writeln!(
                        s,
                        "    if record.{name}.chars().count() < {min} {{\n        return Err(UserError::field({field}, {msg}));\n    }}",
                        name = f.name,
                        field = rs_str(&f.name),
                        msg = rs_str(&msg)
                    );
                }
            }
            if let Some(max) = max {
                let msg = format!("{} must be at most {max} characters", f.name);
                let _ = writeln!(
                    s,
                    "    if record.{name}.chars().count() > {max} {{\n        return Err(UserError::field({field}, {msg}));\n    }}",
                    name = f.name,
                    field = rs_str(&f.name),
                    msg = rs_str(&msg)
                );
            }
        }
    }
    let _ = writeln!(s, "    Ok(record)\n}}\n");
}
