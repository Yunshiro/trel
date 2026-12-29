use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use trel_core::{Confirm, Risk};

/// A parsed and validated `app.toml`. It declares facts only: no expressions, no conditions,
/// no style values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    pub schema: u32,
    pub app: AppSpec,
    pub types: BTreeMap<String, RecordType>,
    pub enums: BTreeMap<String, EnumType>,
    pub screens: BTreeMap<String, Screen>,
    pub dialogs: BTreeMap<String, Dialog>,
    pub patterns: BTreeMap<String, ScreenPatterns>,
}

impl Spec {
    /// The single table screen (MVP supports exactly one; validation enforces it).
    pub fn table_screen(&self) -> Option<&Screen> {
        self.screens.values().next()
    }

    pub fn open_dialog(&self) -> Option<&Dialog> {
        self.dialogs.values().next()
    }

    pub fn intents_for(&self, screen: &str) -> Option<&[(String, IntentDecl)]> {
        self.patterns.get(screen).map(|p| p.intents.as_slice())
    }

    pub fn intent(&self, screen: &str, name: &str) -> Option<&IntentDecl> {
        self.patterns
            .get(screen)
            .and_then(|p| p.intents.iter().find(|(n, _)| n == name).map(|(_, d)| d))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppSpec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<String>,
    /// Optional project-relative SQLite path used with `store = "sqlite"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_path: Option<String>,
    /// Binary that hosts the headless session (`trel run` spawns it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Optional hand-written initial-data hook, e.g. `rules::seed_tasks`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordType {
    pub name: String,
    pub fields: Vec<FieldDef>,
}

impl RecordType {
    pub fn field(&self, name: &str) -> Option<&FieldDef> {
        self.fields.iter().find(|f| f.name == name)
    }

    pub fn field_names(&self) -> Vec<String> {
        self.fields.iter().map(|f| f.name.clone()).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldDef {
    pub name: String,
    pub ty: FieldType,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldType {
    Uuid,
    Bool,
    Date,
    /// `Text` (bare) is non-empty with no upper bound: min = Some(1), max = None.
    Text {
        min: Option<usize>,
        max: Option<usize>,
    },
    Enum(String),
    Optional(Box<FieldType>),
}

impl FieldType {
    pub fn parse(raw: &str) -> Result<FieldType, String> {
        let s = raw.trim();
        if s.is_empty() {
            return Err("empty type".into());
        }
        if let Some(inner) = s.strip_suffix('?') {
            let inner = FieldType::parse(inner)?;
            if matches!(inner, FieldType::Optional(_)) {
                return Err("nested optional types are not allowed".into());
            }
            return Ok(FieldType::Optional(Box::new(inner)));
        }
        match s {
            "Uuid" => return Ok(FieldType::Uuid),
            "Bool" => return Ok(FieldType::Bool),
            "Date" => return Ok(FieldType::Date),
            "Text" => {
                return Ok(FieldType::Text {
                    min: Some(1),
                    max: None,
                })
            }
            _ => {}
        }
        if let Some(rest) = s.strip_prefix("Text(").and_then(|r| r.strip_suffix(')')) {
            let inner = rest.trim();
            let (min_part, max_part) = inner
                .split_once("..=")
                .or_else(|| inner.split_once(".."))
                .ok_or_else(|| {
                "expected `Text(min..=max)`, `Text(min..)` or `Text(..=max)`".to_string()
            })?;
            let inclusive = inner.contains("..=");
            let min = if min_part.trim().is_empty() {
                None
            } else {
                Some(
                    min_part
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| "min length must be a non-negative integer".to_string())?,
                )
            };
            let max = if max_part.trim().is_empty() {
                None
            } else {
                Some(
                    max_part
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| "max length must be a non-negative integer".to_string())?,
                )
            };
            if !inclusive && max.is_some() {
                return Err("use `..=` for inclusive ranges".into());
            }
            if let (Some(a), Some(b)) = (min, max) {
                if a > b {
                    return Err("min length cannot exceed max length".into());
                }
            }
            if min.is_none() && max.is_none() {
                return Err("Text(...) needs at least one bound".into());
            }
            return Ok(FieldType::Text { min, max });
        }
        if is_ident(s) {
            return Ok(FieldType::Enum(s.to_string()));
        }
        Err(format!("`{s}` is not a valid field type"))
    }

    pub fn is_optional(&self) -> bool {
        matches!(self, FieldType::Optional(_))
    }

    /// Renders the type in the compact spec notation.
    pub fn notation(&self) -> String {
        match self {
            FieldType::Uuid => "Uuid".into(),
            FieldType::Bool => "Bool".into(),
            FieldType::Date => "Date".into(),
            FieldType::Text { min, max } => match (min, max) {
                (Some(a), Some(b)) => format!("Text({a}..={b})"),
                (Some(a), None) if *a == 1 => "Text".into(),
                (Some(a), None) => format!("Text({a}..)"),
                (None, Some(b)) => format!("Text(..={b})"),
                (None, None) => "Text".into(),
            },
            FieldType::Enum(name) => name.clone(),
            FieldType::Optional(inner) => format!("{}?", inner.notation()),
        }
    }
}

pub fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    !matches!(
        s,
        "as" | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "abstract"
            | "become"
            | "box"
            | "do"
            | "final"
            | "macro"
            | "override"
            | "priv"
            | "typeof"
            | "unsized"
            | "virtual"
            | "yield"
            | "try"
    )
}

pub fn is_path(s: &str) -> bool {
    !s.is_empty() && s.split("::").all(is_ident)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnumType {
    pub name: String,
    pub variants: Vec<String>,
}

impl EnumType {
    /// Default variant: `Normal` when present, otherwise the first declared variant.
    pub fn default_variant(&self) -> &str {
        self.variants
            .iter()
            .find(|v| v.as_str() == "Normal")
            .map(|s| s.as_str())
            .unwrap_or_else(|| self.variants.first().map(|s| s.as_str()).unwrap_or(""))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatternKind {
    Table,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Selectable {
    None,
    Single,
    Multi,
}

impl Selectable {
    pub fn as_str(self) -> &'static str {
        match self {
            Selectable::None => "none",
            Selectable::Single => "single",
            Selectable::Multi => "multi",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "none" => Some(Selectable::None),
            "single" => Some(Selectable::Single),
            "multi" => Some(Selectable::Multi),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TablePattern {
    pub columns: Vec<String>,
    pub sortable: Vec<String>,
    pub filterable: Vec<String>,
    pub selectable: Selectable,
    pub bulk: Vec<String>,
    pub inline_edit: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    pub name: String,
    pub route: String,
    pub pattern: PatternKind,
    pub records: String,
    pub table: TablePattern,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogPatternKind {
    Form,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dialog {
    pub name: String,
    pub pattern: DialogPatternKind,
    pub records: String,
    pub fields: Vec<String>,
    /// `["Tasks.create", "Tasks.edit"]` — which screen intents open this dialog.
    pub open_from: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScreenPatterns {
    /// Declaration order is preserved (it is the order capabilities are listed in).
    pub intents: Vec<(String, IntentDecl)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IntentDecl {
    pub title: String,
    pub risk: Risk,
    pub confirm: Confirm,
    pub undoable: bool,
    /// Optional capability override; when absent the runtime requires the intent name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
}
