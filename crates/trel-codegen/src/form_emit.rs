use crate::{rs_str, sub, to_title, Gen};
use std::fmt::Write;
use trel_spec::{FieldDef, FieldType};

fn record_enums_with_record(g: &Gen) -> String {
    let mut names = vec![g.record.name.clone(), format!("{}Draft", g.record.name)];
    names.extend(g.record_enums());
    names.sort();
    names.dedup();
    names.join(", ")
}

fn is_date_field(f: &FieldDef) -> bool {
    match &f.ty {
        FieldType::Date => true,
        FieldType::Optional(inner) => matches!(**inner, FieldType::Date),
        _ => false,
    }
}

fn required(f: &FieldDef) -> bool {
    match &f.ty {
        FieldType::Date => true,
        FieldType::Text { min, .. } => matches!(min, Some(n) if *n > 0),
        _ => false,
    }
}

fn init_expr(g: &Gen, f: &FieldDef) -> String {
    if f.name == "id" {
        return "cx.new_uuid()".into();
    }
    let editable = g.editable_fields.iter().any(|e| e.name == f.name);
    if editable {
        match &f.ty {
            FieldType::Text { .. } => "String::new()".into(),
            FieldType::Bool => "false".into(),
            FieldType::Enum(name) => format!("{name}::default()"),
            FieldType::Optional(_) => "None".into(),
            FieldType::Date => "Date::parse(\"1970-01-01\").expect(\"epoch date\")".into(),
            FieldType::Uuid => "Uuid::from_u128(0)".into(),
        }
    } else {
        match &f.ty {
            FieldType::Bool => "false".into(),
            FieldType::Text { .. } => "String::new()".into(),
            FieldType::Enum(name) => format!("{name}::default()"),
            FieldType::Optional(_) => "None".into(),
            FieldType::Uuid => "Uuid::from_u128(0)".into(),
            FieldType::Date => "Date::parse(\"1970-01-01\").expect(\"epoch date\")".into(),
        }
    }
}

pub fn emit(g: &Gen) -> String {
    let dialog = g.dialog.expect("form_emit requires a dialog");
    let dialog_name = &dialog.name;
    let form_state = format!("{dialog_name}State");
    let record = &g.record.name;
    let draft = format!("{record}Draft");
    let _ = dialog;

    let mut s = String::new();
    s.push_str(&g.header);
    let _ = writeln!(
        s,
        "//! `{dialog_name}` form dialog: state, open helpers and semantic view.\n"
    );
    let _ = writeln!(s, "use super::types::{{{}}};", record_enums_with_record(g));
    let _ = writeln!(s, "use serde::{{Deserialize, Serialize}};");
    let _ = writeln!(s, "use std::collections::BTreeMap;");
    let _ = writeln!(s, "use trel::prelude::*;\n");

    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormMode {
    Create,
    Edit,
}

impl FormMode {
    pub fn as_str(self) -> &'static str {
        match self {
            FormMode::Create => "create",
            FormMode::Edit => "edit",
        }
    }
}

/// State of the @dialog@ dialog. Text-like fields are edited as typed values; date fields keep
/// their raw text in `<field>_text` until the form is submitted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct @form_state@ {
    pub mode: FormMode,
    pub draft: @draft@,
@text_fields@    pub errors: BTreeMap<String, String>,
}

impl @form_state@ {
    /// Opens the dialog in create mode with a fresh id and default values.
    pub fn open_create(cx: &mut Ctx) -> Self {
        let draft = @draft@ {
@init_fields@
        };
        Self {
            mode: FormMode::Create,
            draft,
@text_inits@            errors: BTreeMap::new(),
        }
    }

    /// Opens the dialog in edit mode prefilled from an existing record.
    pub fn open_edit(task: &@record@) -> Self {
        let draft = task.draft();
@edit_text@        Self {
            mode: FormMode::Edit,
            draft,
@text_edit_inits@            errors: BTreeMap::new(),
        }
    }

    /// Semantic tree of the modal dialog.
    pub fn build_view(&self) -> Node {
        let title = match self.mode {
@title_arms@
        };
        let mut children = Vec::new();
@field_nodes@
        children.push(
            Node::new(@primary_id@, Role::Button, "Save")
                .action(Action::Click)
                .source(@dialog_source@),
        );
        children.push(
            Node::new(@cancel_id@, Role::Button, "Cancel")
                .action(Action::Click)
                .source(@dialog_source@),
        );
        Node::new(@dialog_id@, Role::Dialog, title)
            .source(@dialog_source@)
            .children(children)
    }
}
"#,
            &[
                ("dialog", dialog_name),
                ("form_state", &form_state),
                ("draft", &draft),
                ("record", record),
                (
                    "text_fields",
                    &dialog
                        .fields
                        .iter()
                        .filter_map(|name| g.record.field(name))
                        .filter(|f| is_date_field(f))
                        .map(|f| format!("    pub {}_text: String,\n", f.name))
                        .collect::<Vec<_>>()
                        .join("")
                ),
                (
                    "init_fields",
                    &g.record
                        .fields
                        .iter()
                        .map(|f| format!("            {}: {},", f.name, init_expr(g, f)))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                (
                    "text_inits",
                    &dialog
                        .fields
                        .iter()
                        .filter_map(|name| g.record.field(name))
                        .filter(|f| is_date_field(f))
                        .map(|f| format!("            {}_text: String::new(),\n", f.name))
                        .collect::<Vec<_>>()
                        .join("")
                ),
                (
                    "edit_text",
                    &dialog
                        .fields
                        .iter()
                        .filter_map(|name| g.record.field(name))
                        .filter(|f| is_date_field(f))
                        .map(|f| {
                            format!(
                                "        let {name}_text = draft.{name}.map(|date| date.to_string()).unwrap_or_default();\n",
                                name = f.name
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("")
                ),
                (
                    "text_edit_inits",
                    &dialog
                        .fields
                        .iter()
                        .filter_map(|name| g.record.field(name))
                        .filter(|f| is_date_field(f))
                        .map(|f| format!("            {}_text,\n", f.name))
                        .collect::<Vec<_>>()
                        .join("")
                ),
                (
                    "title_arms",
                    &format!(
                        "            FormMode::Create => {},\n            FormMode::Edit => {},",
                        rs_str(
                            &g.create
                                .map(|d| d.title.clone())
                                .unwrap_or_else(|| format!("New {}", g.noun()))
                        ),
                        rs_str(
                            &g.edit
                                .map(|d| d.title.clone())
                                .unwrap_or_else(|| format!("Edit {}", g.noun()))
                        )
                    )
                ),
                ("field_nodes", &field_nodes(g, dialog_name, &form_state)),
                (
                    "primary_id",
                    &rs_str(&format!("dialog.{dialog_name}/primary"))
                ),
                ("cancel_id", &rs_str(&format!("dialog.{dialog_name}/cancel"))),
                ("dialog_id", &rs_str(&format!("dialog.{dialog_name}"))),
                ("dialog_source", &rs_str(&format!("/dialogs/{dialog_name}"))),
            ]
        )
    );

    s
}

fn field_nodes(g: &Gen, dialog: &str, _form_state: &str) -> String {
    let mut out = String::new();
    for (i, field_name) in g
        .dialog
        .map(|d| d.fields.clone())
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let Some(f) = g.record.field(field_name) else {
            continue;
        };
        let id = rs_str(&format!("dialog.{dialog}/{}", f.name));
        let label = rs_str(&to_title(&f.name));
        let name = &f.name;
        let source = rs_str(&format!("/dialogs/{dialog}/fields/{i}"));
        let required_val = required(f);
        match &f.ty {
            FieldType::Text { .. } => {
                let _ = write!(
                    out,
                    "        let mut field = Node::new({id}, Role::TextInput, {label})\n            .value(self.draft.{name}.clone())\n            .action(Action::SetText)\n            .required({required_val})\n            .enabled(true)\n            .source({source});\n        if let Some(message) = self.errors.get({key}) {{\n            field = field.invalid(Some(message.clone()));\n        }}\n        children.push(field);\n",
                    id = id,
                    label = label,
                    name = name,
                    required_val = required_val,
                    source = source,
                    key = rs_str(name),
                );
            }
            FieldType::Date => {
                let _ = write!(
                    out,
                    "        let mut field = Node::new({id}, Role::TextInput, {label})\n            .value(self.{name}_text.clone())\n            .description(\"YYYY-MM-DD\")\n            .action(Action::SetText)\n            .required(true)\n            .enabled(true)\n            .source({source});\n        if let Some(message) = self.errors.get({key}) {{\n            field = field.invalid(Some(message.clone()));\n        }}\n        children.push(field);\n",
                    id = id,
                    label = label,
                    name = name,
                    source = source,
                    key = rs_str(name),
                );
            }
            FieldType::Optional(inner) if matches!(**inner, FieldType::Date) => {
                let _ = write!(
                    out,
                    "        let mut field = Node::new({id}, Role::TextInput, {label})\n            .value(self.{name}_text.clone())\n            .description(\"YYYY-MM-DD\")\n            .action(Action::SetText)\n            .required(false)\n            .enabled(true)\n            .source({source});\n        if let Some(message) = self.errors.get({key}) {{\n            field = field.invalid(Some(message.clone()));\n        }}\n        children.push(field);\n",
                    id = id,
                    label = label,
                    name = name,
                    source = source,
                    key = rs_str(name),
                );
            }
            FieldType::Enum(en) => {
                let _ = write!(
                    out,
                    "        let mut field = Node::new({id}, Role::Combobox, {label})\n            .value(self.draft.{name}.as_str())\n            .description(format!(\"Options: {{}}\", {en}::allowed()))\n            .action(Action::SetValue)\n            .enabled(true)\n            .source({source});\n        if let Some(message) = self.errors.get({key}) {{\n            field = field.invalid(Some(message.clone()));\n        }}\n        children.push(field);\n",
                    id = id,
                    label = label,
                    name = name,
                    en = en,
                    source = source,
                    key = rs_str(name),
                );
            }
            FieldType::Bool => {
                let _ = write!(
                    out,
                    "        let mut field = Node::new({id}, Role::Checkbox, {label})\n            .checked(self.draft.{name})\n            .action(Action::Click)\n            .enabled(true)\n            .source({source});\n        if let Some(message) = self.errors.get({key}) {{\n            field = field.invalid(Some(message.clone()));\n        }}\n        children.push(field);\n",
                    id = id,
                    label = label,
                    name = name,
                    source = source,
                    key = rs_str(name),
                );
            }
            _ => {}
        }
    }
    out
}
