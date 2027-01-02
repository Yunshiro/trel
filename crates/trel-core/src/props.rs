//! Component property schemas, description-token parsing and validation.
//!
//! Every [`Role`] has a [`ComponentSchema`] describing:
//!
//! - the allowed `description` token syntax (`flag`, `key=value` or free text),
//! - value constraints for tokens such as `cols=1..=12` or `pin=left|right`,
//! - the meaning of the node's `value` field,
//! - which [`StateField`]s and [`Action`]s the component uses (including transient
//!   pointer/drag state fields such as `hovered`, `pressed`, `dragging` and
//!   `drop_target`),
//! - its ARIA role mapping and accessibility notes.
//!
//! The schema layer is additive: existing `Node` constructors keep working, the HTML
//! renderer shares the parser, and callers can opt into [`Node::validate_props`],
//! [`SemanticTree::validate_props`] or [`validate_tree_props`] for structured
//! diagnostics. Description parsing (`parse_props`) only checks token grammar;
//! numeric `value` semantic bounds (for example Progress `0..=100`, Scrollbar
//! `0..=1`, Grid `1..=12` or Slider `min..=max`) are checked by node validation and
//! strict rendering. Schema descriptors implement `serde::Serialize` for external
//! tooling such as `trel catalog schema:<role>`.
//!
//! For renderers and native backends, [`CompiledProps`] compiles a `description` once
//! into owned typed [`PropValue`]s and role-shaped views (`GridProps`, `PaddingEdges`,
//! `TextInputProps`, ...) without changing `Node`'s serialized shape. Call
//! [`Node::compile_props`], [`Role::compile_props`] or [`ComponentSchema::compile_props`]
//! and reuse the result instead of re-parsing strings on every layout/paint pass.

use crate::builders::{Alignment, PinSide};
use crate::{Action, Date, Node, NodeState, Role, SemanticTree};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A `NodeState` field a component can honour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateField {
    Enabled,
    Focused,
    Selected,
    Checked,
    Expanded,
    Required,
    ReadOnly,
    Busy,
    Invalid,
    Hovered,
    Pressed,
    Dragging,
    DropTarget,
}

impl StateField {
    pub const ALL: [StateField; 13] = [
        StateField::Enabled,
        StateField::Focused,
        StateField::Selected,
        StateField::Checked,
        StateField::Expanded,
        StateField::Required,
        StateField::ReadOnly,
        StateField::Busy,
        StateField::Invalid,
        StateField::Hovered,
        StateField::Pressed,
        StateField::Dragging,
        StateField::DropTarget,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            StateField::Enabled => "enabled",
            StateField::Focused => "focused",
            StateField::Selected => "selected",
            StateField::Checked => "checked",
            StateField::Expanded => "expanded",
            StateField::Required => "required",
            StateField::ReadOnly => "read_only",
            StateField::Busy => "busy",
            StateField::Invalid => "invalid",
            StateField::Hovered => "hovered",
            StateField::Pressed => "pressed",
            StateField::Dragging => "dragging",
            StateField::DropTarget => "drop_target",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|field| field.as_str() == s)
    }
}

/// How a component interprets its `description` string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DescriptionMode {
    /// Copy is rendered text or a hint/placeholder; no tokens are parsed.
    FreeText,
    /// Only declared flags and `key=value` props are accepted.
    Tokens,
    /// Declared flags and props plus arbitrary free-form hint text.
    Mixed,
}

/// A bare description token (a flag without a value), e.g. `small` or `vertical`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct FlagSpec {
    pub name: &'static str,
    pub doc: &'static str,
}

/// Calendar month (`YYYY-MM`) parsed from a `YearMonth` description prop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct YearMonth {
    pub year: i32,
    pub month: u32,
}

impl YearMonth {
    /// Parses a strict `YYYY-MM` month (years `1..=9999`, months `1..=12`).
    pub fn parse(raw: &str) -> Option<Self> {
        let (year, month) = raw.split_once('-')?;
        let year = year
            .parse::<i32>()
            .ok()
            .filter(|year| (1..=9999).contains(year))?;
        let month = month
            .parse::<u32>()
            .ok()
            .filter(|month| (1..=12).contains(month))?;
        Some(Self { year, month })
    }

    /// Builds a month when both components are inside the supported range.
    pub fn new(year: i32, month: u32) -> Option<Self> {
        ((1..=9999).contains(&year) && (1..=12).contains(&month)).then_some(Self { year, month })
    }
}

impl fmt::Display for YearMonth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

/// Constraint applied to a `key=value` description token.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueConstraint {
    /// Unsigned integer inside the inclusive range.
    Int { min: u32, max: u32 },
    /// Finite number inside the inclusive range.
    Number { min: f64, max: f64 },
    /// One of a fixed set of string values.
    Enum(&'static [&'static str]),
    /// Non-empty literal text (for example `prefix=#`).
    Text,
    /// Calendar month in `YYYY-MM` form.
    YearMonth,
    /// Position offset: signed pixels (`-8192..=8192`, optional `px` suffix)
    /// or percentage (`0..=100%`).
    Offset,
}

impl ValueConstraint {
    pub const fn int(min: u32, max: u32) -> Self {
        ValueConstraint::Int { min, max }
    }

    pub const fn number(min: f64, max: f64) -> Self {
        ValueConstraint::Number { min, max }
    }

    pub const fn one_of(values: &'static [&'static str]) -> Self {
        ValueConstraint::Enum(values)
    }

    /// Validates a raw token value against this constraint.
    pub fn validate(&self, raw: &str) -> Result<(), ConstraintFailure> {
        match self {
            ValueConstraint::Int { min, max } => {
                let value = raw
                    .parse::<u32>()
                    .map_err(|_| ConstraintFailure::Malformed)?;
                if value < *min || value > *max {
                    return Err(ConstraintFailure::OutOfRange);
                }
            }
            ValueConstraint::Number { min, max } => {
                let value = raw
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .ok_or(ConstraintFailure::Malformed)?;
                if value < *min || value > *max {
                    return Err(ConstraintFailure::OutOfRange);
                }
            }
            ValueConstraint::Enum(values) => {
                if !values.contains(&raw) {
                    return Err(ConstraintFailure::Malformed);
                }
            }
            ValueConstraint::Text => {
                if raw.is_empty() {
                    return Err(ConstraintFailure::Malformed);
                }
            }
            ValueConstraint::YearMonth => {
                if YearMonth::parse(raw).is_none() {
                    return Err(ConstraintFailure::Malformed);
                }
            }
            ValueConstraint::Offset => {
                let raw = raw.trim();
                if raw.is_empty() {
                    return Err(ConstraintFailure::Malformed);
                }
                if let Some(percent) = raw.strip_suffix('%') {
                    let value = percent
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|value| value.is_finite())
                        .ok_or(ConstraintFailure::Malformed)?;
                    if !(0.0..=100.0).contains(&value) {
                        return Err(ConstraintFailure::OutOfRange);
                    }
                } else {
                    let text = raw
                        .strip_suffix("px")
                        .or_else(|| raw.strip_suffix("PX"))
                        .unwrap_or(raw)
                        .trim();
                    let value = text
                        .parse::<f64>()
                        .ok()
                        .filter(|value| value.is_finite())
                        .ok_or(ConstraintFailure::Malformed)?;
                    if !(-8192.0..=8192.0).contains(&value) {
                        return Err(ConstraintFailure::OutOfRange);
                    }
                }
            }
        }
        Ok(())
    }

    /// Human-readable description of the accepted values.
    pub fn describe(&self) -> String {
        match self {
            ValueConstraint::Int { min, max } => format!("integer in {min}..={max}"),
            ValueConstraint::Number { min, max } => format!("number in {min}..={max}"),
            ValueConstraint::Enum(values) => format!("one of {}", values.join("|")),
            ValueConstraint::Text => "non-empty text".to_string(),
            ValueConstraint::YearMonth => "calendar month (YYYY-MM)".to_string(),
            ValueConstraint::Offset => {
                "offset in pixels (-8192..=8192) or percent (0..=100%)".to_string()
            }
        }
    }
}

impl fmt::Display for ValueConstraint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.describe())
    }
}

/// Why a raw token value did not satisfy its [`ValueConstraint`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintFailure {
    /// Wrong syntax, unknown enum member or empty text.
    Malformed,
    /// Numeric value parsed but fell outside the allowed range.
    OutOfRange,
}

/// A `key=value` description token declaration.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct PropSpec {
    pub key: &'static str,
    pub constraint: ValueConstraint,
    pub doc: &'static str,
}

impl PropSpec {
    pub const fn new(key: &'static str, constraint: ValueConstraint, doc: &'static str) -> Self {
        Self {
            key,
            constraint,
            doc,
        }
    }
}

/// Semantic kind of a node's `value` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    None,
    Text,
    IconName,
    Options,
    Integer,
    Number,
    Percent,
    Date,
    Time,
    CsvNumbers,
    Color,
    Markdown,
    Code,
    ImageSource,
    FrameSource,
    MediaSource,
    CssLength,
    Enum(&'static [&'static str]),
}

/// Documentation and validation metadata for a node's `value` field.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ValueSpec {
    pub kind: ValueKind,
    pub meaning: &'static str,
    /// Whether a non-empty value is required for a valid node.
    pub required: bool,
}

/// Schema for a component's `description` token grammar.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct DescriptionSchema {
    pub mode: DescriptionMode,
    pub flags: &'static [FlagSpec],
    pub props: &'static [PropSpec],
}

impl DescriptionSchema {
    pub const fn free_text() -> Self {
        Self {
            mode: DescriptionMode::FreeText,
            flags: &[],
            props: &[],
        }
    }

    pub const fn tokens(flags: &'static [FlagSpec], props: &'static [PropSpec]) -> Self {
        Self {
            mode: DescriptionMode::Tokens,
            flags,
            props,
        }
    }

    pub const fn mixed(flags: &'static [FlagSpec], props: &'static [PropSpec]) -> Self {
        Self {
            mode: DescriptionMode::Mixed,
            flags,
            props,
        }
    }

    /// Returns the declaration for a bare flag name.
    pub fn flag(&self, name: &str) -> Option<&'static FlagSpec> {
        self.flags.iter().find(|flag| flag.name == name)
    }

    /// Returns the declaration for a `key=value` property key.
    pub fn prop(&self, key: &str) -> Option<&'static PropSpec> {
        self.props.iter().find(|prop| prop.key == key)
    }

    /// Parses a description using this schema. The returned [`ParsedProps`] keeps raw
    /// access to every token so render-style lookups stay backward compatible, while
    /// [`ParsedProps::diagnostics`] reports schema violations.
    pub fn parse<'a>(&self, role: Role, description: &'a str) -> ParsedProps<'a> {
        parse_description(role, self, description)
    }
}

/// Full descriptor for one semantic [`Role`].
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ComponentSchema {
    pub role: Role,
    pub summary: &'static str,
    pub description: DescriptionSchema,
    pub value: ValueSpec,
    pub state: &'static [StateField],
    pub actions: &'static [Action],
    pub aria_role: &'static str,
    pub aria_notes: &'static str,
    /// Whether the accessible/visible label must be non-empty.
    pub label_required: bool,
}

impl ComponentSchema {
    pub fn flag(&self, name: &str) -> Option<&'static FlagSpec> {
        self.description.flag(name)
    }

    pub fn prop(&self, key: &str) -> Option<&'static PropSpec> {
        self.description.prop(key)
    }

    pub fn supports_state(&self, field: StateField) -> bool {
        self.state.contains(&field)
    }

    pub fn supports_action(&self, action: Action) -> bool {
        self.actions.contains(&action)
    }

    /// Whether this role can originate a structured drag payload
    /// (`HostEvent::Drag` / `Session::act_drag`) in addition to the legacy
    /// single-string `Action::Drag` action. Structured drag reuses the same
    /// opt-in declaration: only roles whose schema lists [`Action::Drag`].
    pub fn supports_structured_drag(&self) -> bool {
        self.supports_action(Action::Drag)
    }

    /// Parses a description string with this component's grammar.
    pub fn parse<'a>(&self, description: Option<&'a str>) -> ParsedProps<'a> {
        self.description
            .parse(self.role, description.unwrap_or_default())
    }

    /// Compiles a description string into owned, typed props for this component.
    ///
    /// The result keeps the parsed typed values and structured diagnostics; invalid
    /// tokens are still reported in [`CompiledProps::diagnostics`].
    pub fn compile_props(&self, description: Option<&str>) -> CompiledProps {
        CompiledProps::compile(self.role, description)
    }

    /// Validates only the description string, returning structured diagnostics.
    pub fn validate_description(&self, description: Option<&str>) -> Vec<PropDiagnostic> {
        self.parse(description).into_diagnostics()
    }

    /// Validates label, description tokens, value, state fields and actions of a node.
    pub fn validate_node(&self, node: &Node) -> Vec<PropDiagnostic> {
        validate_node_with_schema(self, node)
    }
}

/// Parsed `key=value` token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedProp<'a> {
    pub key: &'static str,
    pub value: &'a str,
}

/// Result of parsing a `description` against a component schema.
///
/// Raw token accessors (`has_flag`, `get`, `u32`, `f64`) mirror the legacy renderer
/// helpers so rendering behavior does not change when callers migrate to this type.
#[derive(Clone, Debug)]
pub struct ParsedProps<'a> {
    pub role: Role,
    pub description: &'a str,
    /// Schema-declared flags present in the description.
    pub flags: Vec<&'static str>,
    /// Schema-declared `key=value` props with their raw values.
    pub props: Vec<ParsedProp<'a>>,
    /// Free-form text not consumed by flags or props (used by `Mixed` components).
    pub free_text: String,
    raw_tokens: Vec<&'a str>,
    raw_pairs: Vec<(&'a str, &'a str)>,
    diagnostics: Vec<PropDiagnostic>,
}

impl<'a> ParsedProps<'a> {
    /// Whether a bare token equal to `name` appears in the description.
    pub fn has_flag(&self, name: &str) -> bool {
        self.raw_tokens.contains(&name)
    }

    /// First raw `key=value` value for `key`, regardless of schema classification.
    pub fn get(&self, key: &str) -> Option<&'a str> {
        self.raw_pairs
            .iter()
            .find_map(|(name, value)| (*name == key).then_some(*value))
    }

    /// Parses the first raw value for `key` as an unsigned integer.
    pub fn u32(&self, key: &str) -> Option<u32> {
        self.get(key).and_then(|value| value.parse::<u32>().ok())
    }

    /// Parses the first raw value for `key` as a finite number.
    pub fn f64(&self, key: &str) -> Option<f64> {
        self.get(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
    }

    /// Returns the declared prop if it was present and recognized by the schema.
    pub fn prop(&self, key: &str) -> Option<ParsedProp<'a>> {
        self.props.iter().copied().find(|prop| prop.key == key)
    }

    /// All raw whitespace-separated tokens.
    pub fn raw_tokens(&self) -> &[&'a str] {
        &self.raw_tokens
    }

    /// Validation diagnostics collected while parsing.
    pub fn diagnostics(&self) -> &[PropDiagnostic] {
        &self.diagnostics
    }

    /// Whether parsing produced no diagnostics.
    pub fn is_valid(&self) -> bool {
        self.diagnostics.is_empty()
    }

    /// Consumes the parsed values and returns only the diagnostics.
    pub fn into_diagnostics(self) -> Vec<PropDiagnostic> {
        self.diagnostics
    }
}

// ---------------------------------------------------------------------------
// Typed / compiled props layer.
// ---------------------------------------------------------------------------

/// Typed value of a compiled `key=value` description prop.
///
/// Values are parsed once when [`CompiledProps`] is compiled. Range and enum-membership
/// violations are reported separately through [`CompiledProps::diagnostics`]; callers can
/// check [`CompiledProps::is_valid`] or [`CompiledProps::validate`] for strict mode, while
/// tolerant renderers can still clamp parsed numbers as before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PropValue {
    Int(u32),
    Number(f64),
    Enum(String),
    Text(String),
    YearMonth(YearMonth),
}

impl PropValue {
    pub fn as_int(&self) -> Option<u32> {
        match self {
            PropValue::Int(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            PropValue::Number(value) => Some(*value),
            _ => None,
        }
    }

    /// Text for `Text` or valid `Enum` values.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            PropValue::Enum(value) | PropValue::Text(value) => Some(value),
            _ => None,
        }
    }

    /// Text for a valid `Enum` value only.
    pub fn as_enum(&self) -> Option<&str> {
        match self {
            PropValue::Enum(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_year_month(&self) -> Option<YearMonth> {
        match self {
            PropValue::YearMonth(value) => Some(*value),
            _ => None,
        }
    }
}

/// One schema-declared `key=value` prop compiled into its typed value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledProp {
    key: String,
    raw: String,
    value: Option<PropValue>,
    valid: bool,
}

impl CompiledProp {
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Original token value text.
    pub fn raw(&self) -> &str {
        &self.raw
    }

    /// Typed value when the raw text could be parsed for the declared constraint.
    pub fn value(&self) -> Option<&PropValue> {
        self.value.as_ref()
    }

    /// Whether the raw value satisfied its schema [`ValueConstraint`].
    pub fn is_valid(&self) -> bool {
        self.valid
    }

    pub fn as_int(&self) -> Option<u32> {
        self.value.as_ref().and_then(PropValue::as_int)
    }

    pub fn as_number(&self) -> Option<f64> {
        self.value.as_ref().and_then(PropValue::as_number)
    }

    pub fn as_str(&self) -> Option<&str> {
        self.value.as_ref().and_then(PropValue::as_str)
    }

    pub fn as_enum(&self) -> Option<&str> {
        self.value.as_ref().and_then(PropValue::as_enum)
    }

    pub fn as_year_month(&self) -> Option<YearMonth> {
        self.value.as_ref().and_then(PropValue::as_year_month)
    }
}

/// Owned, typed snapshot of a node's `description` compiled against its role schema.
///
/// [`Node`] keeps storing its props as the backward-compatible `description` string so
/// existing constructors, JSON payloads and equality remain unchanged. Renderers and
/// native backends should compile once per node (for example at the start of a component
/// renderer or when a semantic tree snapshot changes) and reuse the [`CompiledProps`]
/// instead of calling `parse_props` / string parsing repeatedly:
///
/// ```rust
/// use trel_core::{Node, Role};
///
/// let node = Node::new("grid", Role::Grid, "Grid").description("cols=3 gap=8");
/// let props = node.compile_props();
/// assert!(props.is_valid());
/// let grid = props.grid_props(None);
/// assert_eq!((grid.columns, grid.gap), (3, 8));
/// ```
///
/// Typed accessors return defaults when a prop is absent. Schema violations (out-of-range
/// numbers, unknown flags/props, invalid enum values) are available from
/// [`CompiledProps::diagnostics`] / [`CompiledProps::validate`], and
/// [`Node::compile_props_checked`] / [`Role::compile_props_checked`] fail with those
/// diagnostics when invalid tokens must be rejected.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledProps {
    role: Role,
    description: String,
    flags: Vec<String>,
    props: Vec<CompiledProp>,
    raw_tokens: Vec<String>,
    raw_pairs: Vec<(String, String)>,
    free_text: String,
    diagnostics: Vec<PropDiagnostic>,
}

impl CompiledProps {
    /// Compiles `description` (if any) with the schema for `role`.
    pub fn compile(role: Role, description: Option<&str>) -> Self {
        let description = description.unwrap_or_default();
        let parsed = schema(role).parse(Some(description));
        Self::from_parsed(&parsed)
    }

    fn from_parsed(parsed: &ParsedProps<'_>) -> Self {
        let component = schema(parsed.role);
        let props = parsed
            .props
            .iter()
            .map(|prop| {
                let spec = component
                    .prop(prop.key)
                    .expect("parsed props are schema-declared");
                let value = compile_prop_value(spec.constraint, prop.value);
                let valid = spec.constraint.validate(prop.value).is_ok();
                CompiledProp {
                    key: spec.key.to_string(),
                    raw: prop.value.to_string(),
                    value,
                    valid,
                }
            })
            .collect();
        Self {
            role: parsed.role,
            description: parsed.description.to_string(),
            flags: parsed
                .flags
                .iter()
                .map(|flag| (*flag).to_string())
                .collect(),
            props,
            raw_tokens: parsed
                .raw_tokens
                .iter()
                .map(|token| (*token).to_string())
                .collect(),
            raw_pairs: parsed
                .raw_pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
            free_text: parsed.free_text.clone(),
            diagnostics: parsed.diagnostics().to_vec(),
        }
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    /// Schema-declared flags present in the description, in token order.
    pub fn flags(&self) -> &[String] {
        &self.flags
    }

    /// Schema-declared `key=value` props in token order.
    pub fn props(&self) -> &[CompiledProp] {
        &self.props
    }

    /// Free-form text not consumed by flags or props.
    pub fn free_text(&self) -> &str {
        &self.free_text
    }

    /// All whitespace-separated tokens (legacy-compatible raw access).
    pub fn raw_tokens(&self) -> &[String] {
        &self.raw_tokens
    }

    /// Whether a bare token equal to `name` appears in the description.
    pub fn has_flag(&self, name: &str) -> bool {
        self.raw_tokens.iter().any(|token| token == name)
    }

    /// First raw `key=value` value for `key`, regardless of schema classification.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.raw_pairs
            .iter()
            .find_map(|(name, value)| (name == key).then_some(value.as_str()))
    }

    /// Legacy-compatible raw unsigned integer parse for `key`.
    pub fn u32(&self, key: &str) -> Option<u32> {
        self.get(key).and_then(|value| value.parse::<u32>().ok())
    }

    /// Legacy-compatible raw finite number parse for `key`.
    pub fn f64(&self, key: &str) -> Option<f64> {
        self.get(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
    }

    /// Returns the first schema-declared prop for `key`.
    pub fn prop(&self, key: &str) -> Option<&CompiledProp> {
        self.props.iter().find(|prop| prop.key == key)
    }

    /// Validation diagnostics collected while compiling the description.
    pub fn diagnostics(&self) -> &[PropDiagnostic] {
        &self.diagnostics
    }

    pub fn is_valid(&self) -> bool {
        self.diagnostics.is_empty()
    }

    /// Strict validation helper: `Ok(())` when no diagnostics were produced.
    pub fn validate(&self) -> Result<(), &[PropDiagnostic]> {
        if self.is_valid() {
            Ok(())
        } else {
            Err(&self.diagnostics)
        }
    }

    /// Consumes the compiled props and returns only the diagnostics.
    pub fn into_diagnostics(self) -> Vec<PropDiagnostic> {
        self.diagnostics
    }

    /// Typed value of the first schema-declared `key=value` prop.
    pub fn value(&self, key: &str) -> Option<&PropValue> {
        self.prop(key).and_then(CompiledProp::value)
    }

    /// Parsed integer for a schema-declared integer prop.
    ///
    /// Out-of-range values still return `Some(value)` for tolerant renderers that clamp
    /// (check [`Self::diagnostics`] / [`Self::is_valid`] for strict validation); malformed
    /// text returns `None`.
    pub fn int(&self, key: &str) -> Option<u32> {
        self.value(key).and_then(PropValue::as_int)
    }

    /// Parsed finite number for a schema-declared number prop (same tolerant semantics
    /// as [`Self::int`] for out-of-range values).
    pub fn number(&self, key: &str) -> Option<f64> {
        self.value(key).and_then(PropValue::as_number)
    }

    /// String value for `Text` props (including empty text, which is diagnosed) or
    /// schema-valid `Enum` props.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.value(key).and_then(PropValue::as_str)
    }

    /// String value for a valid `Enum` prop.
    pub fn enum_value(&self, key: &str) -> Option<&str> {
        self.value(key).and_then(PropValue::as_enum)
    }

    pub fn year_month(&self, key: &str) -> Option<YearMonth> {
        self.value(key).and_then(PropValue::as_year_month)
    }

    pub fn int_or(&self, key: &str, default: u32) -> u32 {
        self.int(key).unwrap_or(default)
    }

    pub fn number_or(&self, key: &str, default: f64) -> f64 {
        self.number(key).unwrap_or(default)
    }

    pub fn text_or<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.text(key).unwrap_or(default)
    }

    /// Stack/Positioned alignment: first recognized alignment flag, defaulting to top-left.
    pub fn alignment(&self) -> Alignment {
        self.flags
            .iter()
            .find_map(|token| Alignment::parse(token))
            .unwrap_or(Alignment::TopLeft)
    }

    /// Wrap cross-axis alignment, defaulting to center.
    pub fn wrap_alignment(&self) -> WrapAlignment {
        if self.has_flag("start") {
            WrapAlignment::Start
        } else if self.has_flag("end") {
            WrapAlignment::End
        } else {
            WrapAlignment::Center
        }
    }

    /// Tooltip placement flag, defaulting to top.
    pub fn tooltip_placement(&self) -> TooltipPlacement {
        if self.has_flag("bottom") {
            TooltipPlacement::Bottom
        } else if self.has_flag("left") {
            TooltipPlacement::Left
        } else if self.has_flag("right") {
            TooltipPlacement::Right
        } else {
            TooltipPlacement::Top
        }
    }

    /// Grid layout with renderer-compatible defaults and clamps.
    pub fn grid_props(&self, fallback_columns: Option<u32>) -> GridProps {
        let columns = self
            .int("cols")
            .or(fallback_columns)
            .unwrap_or(2)
            .clamp(1, 12);
        let gap = self.int("gap").unwrap_or(12).clamp(0, 96);
        GridProps { columns, gap }
    }

    /// Wrap layout with renderer-compatible defaults and clamps.
    pub fn wrap_props(&self) -> WrapProps {
        let gap = self.int("gap").unwrap_or(12).clamp(0, 96);
        WrapProps {
            gap,
            alignment: self.wrap_alignment(),
        }
    }

    /// Resolved padding sides. `fallback_base` is the node-level `value` fallback
    /// (the legacy preview lets it take precedence over `p`, then falls back to 12).
    pub fn padding(&self, fallback_base: Option<u32>) -> PaddingEdges {
        let base = fallback_base
            .or_else(|| self.int("p"))
            .unwrap_or(12)
            .clamp(0, 256);
        let px = self.int("px").unwrap_or(base).clamp(0, 256);
        let py = self.int("py").unwrap_or(base).clamp(0, 256);
        let top = self.int("pt").unwrap_or(py).clamp(0, 256);
        let right = self.int("pr").unwrap_or(px).clamp(0, 256);
        let bottom = self.int("pb").unwrap_or(py).clamp(0, 256);
        let left = self.int("pl").unwrap_or(px).clamp(0, 256);
        PaddingEdges {
            top,
            right,
            bottom,
            left,
        }
    }

    /// Scroll viewport metrics with renderer-compatible orientation and clamps.
    pub fn scroll_props(&self, fallback_extent: Option<u32>) -> ScrollProps {
        let horizontal = self.has_flag("horizontal");
        if horizontal {
            let max_width = self
                .int("max-w")
                .or(fallback_extent)
                .map(|value| value.clamp(32, 4096));
            ScrollProps {
                horizontal,
                max_width,
                max_height: None,
            }
        } else {
            let max_height = Some(
                self.int("max-h")
                    .or(fallback_extent)
                    .unwrap_or(240)
                    .clamp(32, 4096),
            );
            ScrollProps {
                horizontal,
                max_width: None,
                max_height,
            }
        }
    }

    /// Typed TextInput options (flags, maxlength, prefix/suffix and hint free text).
    pub fn text_input_props(&self) -> TextInputProps {
        TextInputProps {
            hint: self.free_text.clone(),
            password: self.has_flag("password"),
            clear: self.has_flag("clear"),
            mono: self.has_flag("mono"),
            counter: self.has_flag("counter"),
            max_length: self.int("maxlength"),
            prefix: self
                .text("prefix")
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            suffix: self
                .text("suffix")
                .filter(|value| !value.is_empty())
                .map(str::to_string),
        }
    }

    /// Typed Table options (flags, page and clamped page size).
    pub fn table_props(&self) -> TableProps {
        TableProps {
            sticky: self.has_flag("sticky"),
            virtualized: self.has_flag("virtual"),
            dense: self.has_flag("dense"),
            striped: self.has_flag("striped"),
            page: self.int("page").unwrap_or(1).max(1),
            page_size: self.int("page-size").map(|value| value.clamp(1, 500)),
        }
    }

    /// Typed ColumnHeader options.
    pub fn column_header_props(&self) -> ColumnHeaderProps {
        ColumnHeaderProps {
            hidden: self.has_flag("hidden"),
            width: self.int("w").map(|value| value.clamp(32, 960)),
            pin: self.enum_value("pin").and_then(PinSide::parse),
        }
    }

    /// Typed Row options.
    pub fn row_props(&self) -> RowProps {
        RowProps {
            depth: self.int("depth").unwrap_or(0),
        }
    }

    /// Typed Slider options with renderer-compatible normalization.
    pub fn slider_props(&self) -> SliderProps {
        let min = self.number("min").unwrap_or(0.0);
        let mut max = self.number("max").unwrap_or(100.0);
        if max <= min {
            max = min + 1.0;
        }
        let step = self
            .number("step")
            .filter(|value| *value > 0.0)
            .unwrap_or(1.0);
        let suffix = self.text("suffix").unwrap_or("").to_string();
        SliderProps {
            min,
            max,
            step,
            suffix,
        }
    }

    /// Typed NumberInput options.
    pub fn number_input_props(&self) -> NumberInputProps {
        NumberInputProps {
            min: self.number("min"),
            max: self.number("max"),
            step: self.number("step").filter(|value| *value > 0.0),
            prefix: self.text("prefix").map(str::to_string),
            suffix: self.text("suffix").map(str::to_string),
        }
    }
}

fn compile_prop_value(constraint: ValueConstraint, raw: &str) -> Option<PropValue> {
    match constraint {
        ValueConstraint::Int { .. } => raw.parse::<u32>().ok().map(PropValue::Int),
        ValueConstraint::Number { .. } => raw
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(PropValue::Number),
        ValueConstraint::Enum(values) => values
            .contains(&raw)
            .then(|| PropValue::Enum(raw.to_string())),
        ValueConstraint::Text => Some(PropValue::Text(raw.to_string())),
        ValueConstraint::YearMonth => YearMonth::parse(raw).map(PropValue::YearMonth),
        ValueConstraint::Offset => Some(
            raw.parse::<u32>()
                .map(PropValue::Int)
                .unwrap_or_else(|_| PropValue::Text(raw.to_string())),
        ),
    }
}

/// Wrap cross-axis alignment (`start`, `center`, `end`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WrapAlignment {
    Start,
    Center,
    End,
}

impl WrapAlignment {
    pub const ALL: [WrapAlignment; 3] = [
        WrapAlignment::Start,
        WrapAlignment::Center,
        WrapAlignment::End,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            WrapAlignment::Start => "start",
            WrapAlignment::Center => "center",
            WrapAlignment::End => "end",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|value| value.as_str() == raw)
    }
}

/// Tooltip bubble placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TooltipPlacement {
    Top,
    Bottom,
    Left,
    Right,
}

impl TooltipPlacement {
    pub const ALL: [TooltipPlacement; 4] = [
        TooltipPlacement::Top,
        TooltipPlacement::Bottom,
        TooltipPlacement::Left,
        TooltipPlacement::Right,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TooltipPlacement::Top => "top",
            TooltipPlacement::Bottom => "bottom",
            TooltipPlacement::Left => "left",
            TooltipPlacement::Right => "right",
        }
    }
}

/// Resolved four-side padding in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaddingEdges {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

/// Resolved Grid layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridProps {
    pub columns: u32,
    pub gap: u32,
}

/// Resolved Wrap layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrapProps {
    pub gap: u32,
    pub alignment: WrapAlignment,
}

/// Resolved Scroll viewport metrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollProps {
    pub horizontal: bool,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
}

/// Resolved TextInput options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInputProps {
    pub hint: String,
    pub password: bool,
    pub clear: bool,
    pub mono: bool,
    pub counter: bool,
    pub max_length: Option<u32>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
}

/// Resolved Table options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableProps {
    pub sticky: bool,
    pub virtualized: bool,
    pub dense: bool,
    pub striped: bool,
    pub page: u32,
    pub page_size: Option<u32>,
}

/// Resolved ColumnHeader options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnHeaderProps {
    pub hidden: bool,
    pub width: Option<u32>,
    pub pin: Option<PinSide>,
}

/// Resolved Row options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowProps {
    pub depth: u32,
}

/// Resolved Slider options.
#[derive(Clone, Debug, PartialEq)]
pub struct SliderProps {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub suffix: String,
}

/// Resolved NumberInput options.
#[derive(Clone, Debug, PartialEq)]
pub struct NumberInputProps {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
}

/// Stable error code for a [`PropDiagnostic`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PropDiagnosticKind {
    UnknownToken {
        token: String,
    },
    UnknownProp {
        key: String,
    },
    InvalidValue {
        key: String,
        value: String,
        expected: String,
    },
    OutOfRange {
        key: String,
        value: String,
        expected: String,
    },
    MissingField {
        field: String,
    },
    UnsupportedState {
        field: StateField,
    },
    UnsupportedAction {
        action: Action,
    },
    UnknownStyleToken {
        key: String,
        token: String,
    },
    InvalidStyleValue {
        key: String,
        value: String,
        expected: String,
    },
    StyleOutOfRange {
        key: String,
        value: String,
        expected: String,
    },
    StyleWarning {
        key: String,
    },
}

impl PropDiagnosticKind {
    pub fn code(&self) -> &'static str {
        match self {
            PropDiagnosticKind::UnknownToken { .. } => "props/unknown-token",
            PropDiagnosticKind::UnknownProp { .. } => "props/unknown-prop",
            PropDiagnosticKind::InvalidValue { .. } => "props/invalid-value",
            PropDiagnosticKind::OutOfRange { .. } => "props/out-of-range",
            PropDiagnosticKind::MissingField { .. } => "props/missing-field",
            PropDiagnosticKind::UnsupportedState { .. } => "props/unsupported-state",
            PropDiagnosticKind::UnsupportedAction { .. } => "props/unsupported-action",
            PropDiagnosticKind::UnknownStyleToken { .. } => "style/unknown-token",
            PropDiagnosticKind::InvalidStyleValue { .. } => "style/invalid-value",
            PropDiagnosticKind::StyleOutOfRange { .. } => "style/out-of-range",
            PropDiagnosticKind::StyleWarning { .. } => "style/warning",
        }
    }
}

/// Structured validation diagnostic for a semantic node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropDiagnostic {
    pub role: Role,
    pub kind: PropDiagnosticKind,
    pub message: String,
}

impl PropDiagnostic {
    pub fn code(&self) -> &'static str {
        self.kind.code()
    }
}

impl fmt::Display for PropDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code(), self.message)
    }
}

impl std::error::Error for PropDiagnostic {}

/// A diagnostic attached to a node inside a tree validation pass.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropIssue {
    pub node_id: String,
    pub role: Role,
    pub diagnostic: PropDiagnostic,
}

impl fmt::Display for PropIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.node_id, self.diagnostic)
    }
}

/// Returns the schema descriptor for a role.
pub fn schema(role: Role) -> &'static ComponentSchema {
    let index = Role::ALL
        .iter()
        .position(|candidate| *candidate == role)
        .unwrap_or(0);
    &SCHEMAS[index]
}

/// All component schemas in [`Role::ALL`] order.
pub fn all_schemas() -> &'static [ComponentSchema] {
    &SCHEMAS
}

impl Role {
    /// Returns this role's component schema.
    pub fn schema(self) -> &'static ComponentSchema {
        schema(self)
    }

    /// Parses a description string with this role's schema (borrowed raw tokens).
    pub fn parse_props<'a>(self, description: &'a str) -> ParsedProps<'a> {
        schema(self).description.parse(self, description)
    }

    /// Compiles a description string into owned, typed props for this role.
    pub fn compile_props(self, description: &str) -> CompiledProps {
        CompiledProps::compile(self, Some(description))
    }

    /// Compiles a description and returns its diagnostics when any token is invalid.
    pub fn compile_props_checked(
        self,
        description: &str,
    ) -> Result<CompiledProps, Vec<PropDiagnostic>> {
        let props = self.compile_props(description);
        if props.is_valid() {
            Ok(props)
        } else {
            Err(props.diagnostics().to_vec())
        }
    }

    /// Validates a description string against this role's token schema.
    pub fn validate_description(self, description: &str) -> Vec<PropDiagnostic> {
        schema(self).validate_description(Some(description))
    }
}

impl Node {
    /// Parses this node's `description` with its role schema.
    pub fn parse_props(&self) -> ParsedProps<'_> {
        schema(self.role).parse(self.description.as_deref())
    }

    /// Compiles this node's `description` into owned, typed props.
    ///
    /// Call this once per node render / native layout pass and reuse the result instead
    /// of re-parsing strings. `Node` itself is unchanged so its serde shape, `Clone` and
    /// equality semantics stay backward compatible.
    pub fn compile_props(&self) -> CompiledProps {
        CompiledProps::compile(self.role, self.description.as_deref())
    }

    /// Compiles this node's description and fails with diagnostics when any token is invalid.
    pub fn compile_props_checked(&self) -> Result<CompiledProps, Vec<PropDiagnostic>> {
        let props = self.compile_props();
        if props.is_valid() {
            Ok(props)
        } else {
            Err(props.diagnostics().to_vec())
        }
    }

    /// Validates this node's label, description tokens, value, state and actions.
    pub fn validate_props(&self) -> Vec<PropDiagnostic> {
        validate_node_props(self)
    }
}

impl SemanticTree {
    /// Validates every node in the tree against its component schema.
    pub fn validate_props(&self) -> Vec<PropIssue> {
        validate_tree_props(self)
    }
}

/// Parses a description with an explicit schema, collecting structured diagnostics.
pub fn parse_description<'a>(
    role: Role,
    schema: &DescriptionSchema,
    description: &'a str,
) -> ParsedProps<'a> {
    let mut parsed = ParsedProps {
        role,
        description,
        flags: Vec::new(),
        props: Vec::new(),
        free_text: String::new(),
        raw_tokens: Vec::new(),
        raw_pairs: Vec::new(),
        diagnostics: Vec::new(),
    };
    if schema.mode == DescriptionMode::FreeText {
        parsed.raw_tokens = description.split_whitespace().collect();
        parsed.raw_pairs = description
            .split_whitespace()
            .filter_map(|token| token.split_once('='))
            .collect();
        parsed.free_text = description.to_string();
        return parsed;
    }

    let mut free_parts: Vec<&str> = Vec::new();
    for token in description.split_whitespace() {
        parsed.raw_tokens.push(token);
        if let Some((key, value)) = token.split_once('=') {
            parsed.raw_pairs.push((key, value));
            match schema.prop(key) {
                Some(spec) => {
                    parsed.props.push(ParsedProp {
                        key: spec.key,
                        value,
                    });
                    match spec.constraint.validate(value) {
                        Ok(()) => {}
                        Err(ConstraintFailure::OutOfRange) => {
                            parsed.diagnostics.push(PropDiagnostic {
                                role,
                                kind: PropDiagnosticKind::OutOfRange {
                                    key: key.to_string(),
                                    value: value.to_string(),
                                    expected: spec.constraint.describe(),
                                },
                                message: format!(
                                    "value `{value}` for `{key}` on {} is out of range: expected {}",
                                    role.as_str(),
                                    spec.constraint.describe()
                                ),
                            });
                        }
                        Err(ConstraintFailure::Malformed) => {
                            parsed.diagnostics.push(PropDiagnostic {
                                role,
                                kind: PropDiagnosticKind::InvalidValue {
                                    key: key.to_string(),
                                    value: value.to_string(),
                                    expected: spec.constraint.describe(),
                                },
                                message: format!(
                                    "invalid value `{value}` for `{key}` on {}: expected {}",
                                    role.as_str(),
                                    spec.constraint.describe()
                                ),
                            });
                        }
                    }
                }
                None => {
                    parsed.diagnostics.push(PropDiagnostic {
                        role,
                        kind: PropDiagnosticKind::UnknownProp {
                            key: key.to_string(),
                        },
                        message: format!(
                            "unknown description property `{key}` for {}",
                            role.as_str()
                        ),
                    });
                    if schema.mode == DescriptionMode::Mixed {
                        free_parts.push(token);
                    }
                }
            }
        } else {
            match schema.flag(token) {
                Some(flag) => parsed.flags.push(flag.name),
                None => match schema.mode {
                    DescriptionMode::Tokens => parsed.diagnostics.push(PropDiagnostic {
                        role,
                        kind: PropDiagnosticKind::UnknownToken {
                            token: token.to_string(),
                        },
                        message: format!(
                            "unknown description token `{token}` for {}",
                            role.as_str()
                        ),
                    }),
                    DescriptionMode::Mixed => free_parts.push(token),
                    DescriptionMode::FreeText => {}
                },
            }
        }
    }
    if matches!(schema.mode, DescriptionMode::Mixed) {
        parsed.free_text = free_parts.join(" ");
    }
    parsed
}

fn validate_node_with_schema(schema: &ComponentSchema, node: &Node) -> Vec<PropDiagnostic> {
    let role = node.role;
    let parsed = schema.parse(node.description.as_deref());
    let mut diagnostics = parsed.diagnostics().to_vec();

    if schema.label_required && node.label.trim().is_empty() {
        diagnostics.push(PropDiagnostic {
            role,
            kind: PropDiagnosticKind::MissingField {
                field: "label".to_string(),
            },
            message: format!("missing required field `label` for {}", role.as_str()),
        });
    }
    if schema.value.required
        && node
            .value
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
    {
        diagnostics.push(PropDiagnostic {
            role,
            kind: PropDiagnosticKind::MissingField {
                field: "value".to_string(),
            },
            message: format!("missing required field `value` for {}", role.as_str()),
        });
    }
    if let Some(value) = node.value.as_deref() {
        let outcome = validate_value_kind(schema.value.kind, value)
            .and_then(|()| validate_value_semantics(schema, node, &parsed, value));
        if let Err((failure, expected)) = outcome {
            let (kind, message) = match failure {
                ConstraintFailure::OutOfRange => (
                    PropDiagnosticKind::OutOfRange {
                        key: "value".to_string(),
                        value: value.to_string(),
                        expected: expected.clone(),
                    },
                    format!(
                        "value `{value}` for `value` on {} is out of range: expected {expected}",
                        role.as_str()
                    ),
                ),
                ConstraintFailure::Malformed => (
                    PropDiagnosticKind::InvalidValue {
                        key: "value".to_string(),
                        value: value.to_string(),
                        expected: expected.clone(),
                    },
                    format!(
                        "invalid value `{value}` for `value` on {}: expected {expected}",
                        role.as_str()
                    ),
                ),
            };
            diagnostics.push(PropDiagnostic {
                role,
                kind,
                message,
            });
        }
    }

    for field in active_state_fields(&node.state) {
        if !schema.supports_state(field) {
            diagnostics.push(PropDiagnostic {
                role,
                kind: PropDiagnosticKind::UnsupportedState { field },
                message: format!(
                    "state field `{}` is not used by {}",
                    field.as_str(),
                    role.as_str()
                ),
            });
        }
    }
    for action in &node.actions {
        if !schema.supports_action(*action) {
            diagnostics.push(PropDiagnostic {
                role,
                kind: PropDiagnosticKind::UnsupportedAction { action: *action },
                message: format!("action `{action}` is not supported by {}", role.as_str()),
            });
        }
    }
    diagnostics.extend(node.validate_style(None));
    diagnostics
}

/// Validates a node `value` against the structural constraints implied by its
/// [`ValueKind`]. Documentation-only kinds (`Text`, `IconName`, media URLs, ...) are
/// accepted as-is because the renderer handles their fallbacks.
fn validate_value_kind(kind: ValueKind, raw: &str) -> Result<(), (ConstraintFailure, String)> {
    let malformed = |expected: &str| (ConstraintFailure::Malformed, expected.to_string());
    match kind {
        ValueKind::Integer => raw
            .trim()
            .parse::<i64>()
            .map(|_| ())
            .map_err(|_| malformed("integer")),
        ValueKind::Number => raw
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|_| ())
            .ok_or_else(|| malformed("finite number")),
        ValueKind::Percent => {
            let trimmed = raw.trim();
            let number = trimmed.strip_suffix('%').unwrap_or(trimmed).trim();
            let value = number
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| malformed("percentage 0..=100"))?;
            if !(0.0..=100.0).contains(&value) {
                return Err((
                    ConstraintFailure::OutOfRange,
                    "percentage 0..=100".to_string(),
                ));
            }
            Ok(())
        }
        ValueKind::Date => Date::parse(raw.trim())
            .map(|_| ())
            .ok_or_else(|| malformed("date in YYYY-MM-DD form")),
        ValueKind::Time => validate_time(raw.trim())
            .then_some(())
            .ok_or_else(|| malformed("time in HH:MM form")),
        ValueKind::CsvNumbers => {
            for part in raw.split(',') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                if part
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite())
                    .is_none()
                {
                    return Err(malformed("comma-separated finite numbers"));
                }
            }
            Ok(())
        }
        ValueKind::Color => validate_hex_color(raw.trim())
            .then_some(())
            .ok_or_else(|| malformed("hex color #RGB or #RRGGBB")),
        ValueKind::Enum(allowed) => {
            if allowed.contains(&raw) {
                Ok(())
            } else {
                Err(malformed(&format!("one of {}", allowed.join("|"))))
            }
        }
        _ => Ok(()),
    }
}

/// Numeric bounds implied by a role's `value` semantics.
#[derive(Clone, Copy, Debug)]
enum NumericValueRange {
    Integer { min: i64, max: i64 },
    Number { min: f64, max: f64 },
}

impl NumericValueRange {
    fn describe(self) -> String {
        match self {
            NumericValueRange::Integer { min, max } => format!("integer in {min}..={max}"),
            NumericValueRange::Number { min, max } => format!("number in {min}..={max}"),
        }
    }
}

/// Parses a declared numeric `description` prop only when it satisfies its own schema
/// constraint, so invalid tokens never widen or narrow the effective value range.
fn valid_number_prop(schema: &ComponentSchema, parsed: &ParsedProps<'_>, key: &str) -> Option<f64> {
    let spec = schema.prop(key)?;
    let prop = parsed.prop(key)?;
    spec.constraint.validate(prop.value).ok()?;
    prop.value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn valid_u32_prop(schema: &ComponentSchema, parsed: &ParsedProps<'_>, key: &str) -> Option<u32> {
    let spec = schema.prop(key)?;
    let prop = parsed.prop(key)?;
    spec.constraint.validate(prop.value).ok()?;
    prop.value.trim().parse::<u32>().ok()
}

/// Semantic bounds for roles whose `value` is an integer or number. Roles with `min`,
/// `max`, `pages` or slide children derive their upper/lower bounds from the parsed
/// description props or node structure, mirroring the renderer's effective fallbacks.
fn numeric_value_range(
    schema: &ComponentSchema,
    node: &Node,
    parsed: &ParsedProps<'_>,
) -> Option<NumericValueRange> {
    match schema.role {
        Role::Grid => Some(NumericValueRange::Integer { min: 1, max: 12 }),
        Role::Padding => Some(NumericValueRange::Integer { min: 0, max: 256 }),
        Role::Scroll => Some(NumericValueRange::Integer { min: 32, max: 4096 }),
        Role::Pagination => {
            let pages = valid_u32_prop(schema, parsed, "pages").unwrap_or(1);
            Some(NumericValueRange::Integer {
                min: 1,
                max: i64::from(pages),
            })
        }
        Role::Carousel => {
            let max = i64::try_from(node.children.len().saturating_sub(1)).unwrap_or(i64::MAX);
            Some(NumericValueRange::Integer { min: 0, max })
        }
        Role::Scrollbar => Some(NumericValueRange::Number { min: 0.0, max: 1.0 }),
        Role::Rating => {
            let max = f64::from(valid_u32_prop(schema, parsed, "max").unwrap_or(5));
            Some(NumericValueRange::Number { min: 0.0, max })
        }
        Role::Slider => {
            let min = valid_number_prop(schema, parsed, "min").unwrap_or(0.0);
            let mut max = valid_number_prop(schema, parsed, "max").unwrap_or(100.0);
            if max <= min {
                max = min + 1.0;
            }
            Some(NumericValueRange::Number { min, max })
        }
        Role::NumberInput => {
            let min = valid_number_prop(schema, parsed, "min").unwrap_or(-1.0e9);
            let max = valid_number_prop(schema, parsed, "max").unwrap_or(1.0e9);
            (min <= max).then_some(NumericValueRange::Number { min, max })
        }
        _ => None,
    }
}

/// Checks role-specific numeric bounds after [`validate_value_kind`] has verified the
/// format. `Percent` already carries its `0..=100` check in the kind validator.
fn validate_value_semantics(
    schema: &ComponentSchema,
    node: &Node,
    parsed: &ParsedProps<'_>,
    raw: &str,
) -> Result<(), (ConstraintFailure, String)> {
    if !matches!(schema.value.kind, ValueKind::Integer | ValueKind::Number) {
        return Ok(());
    }
    let Some(range) = numeric_value_range(schema, node, parsed) else {
        return Ok(());
    };
    let expected = range.describe();
    match range {
        NumericValueRange::Integer { min, max } => {
            if let Ok(value) = raw.trim().parse::<i64>() {
                if value < min || value > max {
                    return Err((ConstraintFailure::OutOfRange, expected));
                }
            }
        }
        NumericValueRange::Number { min, max } => {
            if let Ok(value) = raw.trim().parse::<f64>() {
                if value.is_finite() && (value < min || value > max) {
                    return Err((ConstraintFailure::OutOfRange, expected));
                }
            }
        }
    }
    Ok(())
}

fn validate_time(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(i, byte)| i == 2 || byte.is_ascii_digit())
    {
        return false;
    }
    let hours = raw[0..2].parse::<u32>().ok();
    let minutes = raw[3..5].parse::<u32>().ok();
    matches!(hours, Some(0..=23)) && matches!(minutes, Some(0..=59))
}

fn validate_hex_color(raw: &str) -> bool {
    let Some(hex) = raw.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 3 || hex.len() == 6) && hex.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn active_state_fields(state: &NodeState) -> Vec<StateField> {
    let mut fields = Vec::new();
    if !state.enabled {
        fields.push(StateField::Enabled);
    }
    if state.focused {
        fields.push(StateField::Focused);
    }
    if state.selected {
        fields.push(StateField::Selected);
    }
    if state.checked.is_some() {
        fields.push(StateField::Checked);
    }
    if state.expanded.is_some() {
        fields.push(StateField::Expanded);
    }
    if state.required {
        fields.push(StateField::Required);
    }
    if state.read_only {
        fields.push(StateField::ReadOnly);
    }
    if state.busy {
        fields.push(StateField::Busy);
    }
    if state.invalid.is_some() {
        fields.push(StateField::Invalid);
    }
    if state.hovered {
        fields.push(StateField::Hovered);
    }
    if state.pressed {
        fields.push(StateField::Pressed);
    }
    if state.dragging {
        fields.push(StateField::Dragging);
    }
    if state.drop_target {
        fields.push(StateField::DropTarget);
    }
    fields
}

/// Validates a single node with its role schema.
pub fn validate_node_props(node: &Node) -> Vec<PropDiagnostic> {
    validate_node_with_schema(schema(node.role), node)
}

/// Validates every node in a semantic tree, in pre-order traversal order.
pub fn validate_tree_props(tree: &SemanticTree) -> Vec<PropIssue> {
    let mut issues = Vec::new();
    for (node, _depth) in tree.root.flatten() {
        for diagnostic in node.validate_props() {
            issues.push(PropIssue {
                node_id: node.id.clone(),
                role: node.role,
                diagnostic,
            });
        }
    }
    issues
}

/// Small schema-aware builder for `Node::description` strings.
///
/// It keeps declared flags and `key=value` props in insertion order and appends any
/// free-form text after them. Typed component builders use it so token names and prop
/// keys stay tied to the schema table.
#[derive(Clone, Debug)]
pub struct DescriptionBuilder {
    role: Role,
    tokens: Vec<String>,
    free_text: Vec<String>,
}

impl DescriptionBuilder {
    pub fn new(role: Role) -> Self {
        Self {
            role,
            tokens: Vec::new(),
            free_text: Vec::new(),
        }
    }

    pub fn role(&self) -> Role {
        self.role
    }

    /// Adds a declared bare flag (no-op if already present).
    pub fn flag(mut self, name: &'static str) -> Self {
        let schema = self.role.schema();
        assert!(
            schema.flag(name).is_some(),
            "flag `{name}` is not declared for {}",
            self.role.as_str()
        );
        if !self.tokens.iter().any(|token| token == name) {
            self.tokens.push(name.to_string());
        }
        self
    }

    /// Sets a declared `key=value` prop, replacing an earlier value for the same key.
    ///
    /// Value constraints are checked by validation; callers should prefer typed builder
    /// methods which clamp or encode valid values.
    pub fn prop(mut self, key: &'static str, value: impl Into<String>) -> Self {
        let schema = self.role.schema();
        assert!(
            schema.prop(key).is_some(),
            "prop `{key}` is not declared for {}",
            self.role.as_str()
        );
        let prefix = format!("{key}=");
        self.tokens.retain(|token| !token.starts_with(&prefix));
        self.tokens.push(format!("{prefix}{}", value.into()));
        self
    }

    /// Appends free-form text (used by `Mixed` and `FreeText` descriptions).
    pub fn text(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        if !text.trim().is_empty() {
            self.free_text.push(text);
        }
        self
    }

    /// Removes a previously added flag.
    pub fn without_flag(mut self, name: &str) -> Self {
        self.tokens.retain(|token| token != name);
        self
    }

    /// Removes a previously added `key=value` prop.
    pub fn without_prop(mut self, key: &str) -> Self {
        let prefix = format!("{key}=");
        self.tokens.retain(|token| !token.starts_with(&prefix));
        self
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty() && self.free_text.is_empty()
    }

    /// Joins flags, props and free text into a description string.
    pub fn build(self) -> Option<String> {
        let mut parts = self.tokens;
        parts.extend(self.free_text);
        let joined = parts.join(" ");
        if joined.trim().is_empty() {
            None
        } else {
            Some(joined)
        }
    }
}

// ---------------------------------------------------------------------------
// Shared state/action slices used by the schema table.
// ---------------------------------------------------------------------------

// `enabled` is honored generically (parents can disable their subtree), so every role
// schema accepts it even when the role itself has no other state fields.
// Transient pointer/drag states (hovered/pressed/dragging/drop_target) are declared
// only on the roles that can actually observe or render them.
const S_NONE: &[StateField] = &[StateField::Enabled];
const S_ENABLED_FOCUSED: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
];
const S_BUTTON: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Selected,
    StateField::Hovered,
    StateField::Pressed,
    StateField::Busy,
];
const S_CLICKABLE: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
    StateField::Busy,
];
const S_TOGGLE: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
    StateField::Checked,
    StateField::Required,
    StateField::Invalid,
];
const S_INPUT: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Required,
    StateField::ReadOnly,
    StateField::Invalid,
];
const S_INPUT_SIMPLE: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Required,
    StateField::Invalid,
];
const S_SLIDER: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
    StateField::Dragging,
    StateField::Required,
    StateField::Invalid,
];
const S_SELECTABLE: &[StateField] = &[
    StateField::Enabled,
    StateField::Selected,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
];
const S_ROW: &[StateField] = &[
    StateField::Enabled,
    StateField::Selected,
    StateField::Expanded,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
    StateField::Dragging,
    StateField::DropTarget,
];
const S_EXPANDABLE: &[StateField] = &[
    StateField::Enabled,
    StateField::Expanded,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
];
const S_EXPANDED: &[StateField] = &[StateField::Enabled, StateField::Expanded];
const S_FOCUSED: &[StateField] = &[StateField::Enabled, StateField::Focused];
const S_HOVER_FOCUSED: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
];
const S_INTERACTIVE_FOCUSED: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
];
const S_SELECTED: &[StateField] = &[StateField::Enabled, StateField::Selected];
const S_INVALID: &[StateField] = &[StateField::Enabled, StateField::Invalid];
const S_BUSY: &[StateField] = &[StateField::Enabled, StateField::Busy];
const S_MULTISELECT: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Expanded,
    StateField::Required,
    StateField::ReadOnly,
    StateField::Invalid,
];
const S_SCROLLBAR: &[StateField] = &[
    StateField::Enabled,
    StateField::Hovered,
    StateField::Pressed,
    StateField::Dragging,
];
const S_COLUMN_HEADER: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
    StateField::Dragging,
    StateField::DropTarget,
];
const S_UPLOAD: &[StateField] = &[
    StateField::Enabled,
    StateField::Focused,
    StateField::Hovered,
    StateField::Pressed,
    StateField::DropTarget,
];
const S_CARD: &[StateField] = &[
    StateField::Enabled,
    StateField::Hovered,
    StateField::Dragging,
    StateField::DropTarget,
];
const S_LIST: &[StateField] = &[
    StateField::Enabled,
    StateField::Hovered,
    StateField::DropTarget,
];

const A_NONE: &[Action] = &[];
const A_WINDOW: &[Action] = &[Action::Close, Action::Resize, Action::WindowEvent];
const A_DIALOG: &[Action] = &[Action::Close];
const A_TOAST: &[Action] = &[Action::Click, Action::Focus, Action::Close, Action::Hover];
const A_CLICK_FOCUS_KEY: &[Action] = &[Action::Click, Action::Focus, Action::Key, Action::Hover];
const A_CLICK_SELECT_FOCUS_KEY: &[Action] = &[
    Action::Click,
    Action::Select,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_REORDERABLE: &[Action] = &[
    Action::Click,
    Action::Select,
    Action::Focus,
    Action::Key,
    Action::Hover,
    Action::Drag,
];
const A_CLICK_SELECT_SELECTABLE: &[Action] = &[
    Action::Click,
    Action::Select,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_SET_TEXT: &[Action] = &[
    Action::SetText,
    Action::ComposeText,
    Action::Click,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_SET_VALUE: &[Action] = &[
    Action::SetValue,
    Action::Click,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_SET_VALUE_CLICK: &[Action] = &[
    Action::SetValue,
    Action::Click,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_SET_VALUE_SELECT: &[Action] = &[
    Action::SetValue,
    Action::Click,
    Action::Select,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_SET_VALUE_TEXT: &[Action] = &[
    Action::SetValue,
    Action::SetText,
    Action::Click,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_EDIT_CELL: &[Action] = &[
    Action::SetText,
    Action::ComposeText,
    Action::SetValue,
    Action::Click,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_ROW: &[Action] = &[
    Action::Click,
    Action::Select,
    Action::Drag,
    Action::Focus,
    Action::Hover,
];
const A_SCROLL: &[Action] = &[
    Action::Scroll,
    Action::ScrollIntoView,
    Action::Focus,
    Action::Hover,
];
const A_FOCUS: &[Action] = &[Action::Focus];
const A_MENU: &[Action] = &[Action::Focus, Action::Key, Action::Close];
const A_CHIP: &[Action] = &[
    Action::Click,
    Action::Select,
    Action::SetValue,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_UPLOAD: &[Action] = &[
    Action::Click,
    Action::Drag,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_SCROLLBAR: &[Action] = &[
    Action::Drag,
    Action::Scroll,
    Action::ScrollIntoView,
    Action::Focus,
    Action::Hover,
];
const A_MULTISELECT: &[Action] = &[
    Action::Click,
    Action::SetValue,
    Action::Select,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_COLUMN_HEADER: &[Action] = &[
    Action::Click,
    Action::Resize,
    Action::Drag,
    Action::Focus,
    Action::Key,
    Action::Hover,
];
const A_CARD: &[Action] = &[
    Action::Click,
    Action::Drag,
    Action::Focus,
    Action::Key,
    Action::Hover,
];

const PIN_VALUES: &[&str] = &["left", "right"];
const SORT_VALUES: &[&str] = &["asc", "desc"];
const ALIGNMENT_FLAGS: &[FlagSpec] = &[
    FlagSpec {
        name: "top-left",
        doc: "Align to the start of both axes.",
    },
    FlagSpec {
        name: "top-right",
        doc: "Align to the top and end.",
    },
    FlagSpec {
        name: "bottom-left",
        doc: "Align to the bottom and start.",
    },
    FlagSpec {
        name: "bottom-right",
        doc: "Align to the bottom and end.",
    },
    FlagSpec {
        name: "center",
        doc: "Center on both axes.",
    },
    FlagSpec {
        name: "top",
        doc: "Align to the top, centered horizontally.",
    },
    FlagSpec {
        name: "bottom",
        doc: "Align to the bottom, centered horizontally.",
    },
    FlagSpec {
        name: "left",
        doc: "Align left, centered vertically.",
    },
    FlagSpec {
        name: "right",
        doc: "Align right, centered vertically.",
    },
    FlagSpec {
        name: "stretch",
        doc: "Stretch across both axes.",
    },
];

const ROLE_ALIGNMENT_FLAGS: &[FlagSpec] = ALIGNMENT_FLAGS;

static SCHEMAS: [ComponentSchema; 94] = [
    ComponentSchema {
        role: Role::Window,
        summary: "Top-level application window: brand label, screen, overlays and toasts.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the window label is the brand/page name.", required: false },
        state: S_NONE,
        actions: A_WINDOW,
        aria_role: "document",
        aria_notes: "Window title is used for the page heading and preview top bar; body contains main content and overlay layers.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Screen,
        summary: "Logical screen grouping a heading, toolbar, table and free-form body content.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; screen content comes from children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "region",
        aria_notes: "No wrapper element; children are laid into the page stage or body fallback.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Toolbar,
        summary: "Horizontal action bar grouping primary buttons on the left and filter comboboxes on the right.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; toolbar items come from children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "toolbar",
        aria_notes: "Labelled with `aria-label` from the node label; buttons render left, comboboxes right.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Heading,
        summary: "Page or group title.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the heading text is the label.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "heading",
        aria_notes: "Screen headings render as the page `<h1>`; group headings render as `<h3>`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Text,
        summary: "Plain body copy; an optional value is appended after the label.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Optional suffix appended to the label inside the paragraph.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "paragraph",
        aria_notes: "Rendered as a plain `<p class=\"body-text\">` without an explicit ARIA role.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Button,
        summary: "Text action button with primary/secondary emphasis, busy and disabled states.",
        description: DescriptionSchema::mixed(
            &[FlagSpec { name: "small", doc: "Compact button height." }],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::IconName, meaning: "Optional icon name when rendered as a NavigationBar/NavigationRail/NavigationDrawer item; otherwise unused (the caption is the label).", required: false },
        state: S_BUTTON,
        actions: A_CLICK_FOCUS_KEY,
        aria_role: "button",
        aria_notes: "Native `<button type=\"button\">`; `aria-busy` reflects busy. Primary emphasis is derived from an id ending in `/primary` or `/new` or a label starting with Save/Create/New, not from `description`. Free-form description text is rendered as menu meta when the button is a PopupMenu/CommandPalette child (for example `⌘E`), and `selected` is used when the button acts as a segmented/navigation item.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::IconButton,
        summary: "Square icon-only button with emphasis, size variants and optional tooltip child.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "primary", doc: "Primary emphasis." },
                FlagSpec { name: "ghost", doc: "Ghost (borderless) emphasis." },
                FlagSpec { name: "sm", doc: "Small icon button and glyph." },
                FlagSpec { name: "lg", doc: "Large icon button and glyph." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::IconName, meaning: "Icon name from the built-in line icon set; defaults to `plus`.", required: true },
        state: S_CLICKABLE,
        actions: A_CLICK_FOCUS_KEY,
        aria_role: "button",
        aria_notes: "`aria-label` is the node label; a Tooltip child replaces the native title with `aria-describedby`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::TextInput,
        summary: "Single-line text input with hint text and optional password/clear/mono/counter features.",
        description: DescriptionSchema::mixed(
            &[
                FlagSpec { name: "password", doc: "Render as a password input." },
                FlagSpec { name: "clear", doc: "Show a clear button." },
                FlagSpec { name: "mono", doc: "Use the monospace input style." },
                FlagSpec { name: "counter", doc: "Show a character counter." },
            ],
            &[
                PropSpec::new("maxlength", ValueConstraint::int(1, 1_000_000), "Maximum character length."),
                PropSpec::new("prefix", ValueConstraint::Text, "Affix text before the input."),
                PropSpec::new("suffix", ValueConstraint::Text, "Affix text after the input."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Current input text.", required: false },
        state: S_INPUT,
        actions: A_SET_TEXT,
        aria_role: "textbox",
        aria_notes: "Native `<input>` tied to its `<label for>`; `aria-invalid` and the error message come from `state.invalid`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Textarea,
        summary: "Multi-line text input.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Current textarea content.", required: false },
        state: S_INPUT,
        actions: A_SET_TEXT,
        aria_role: "textbox",
        aria_notes: "Native `<textarea>` labelled by `<label for>`; free-text `description` is both hint and placeholder.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Combobox,
        summary: "Option picker rendered as a dialog/toolbar select trigger or a table-cell badge.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Options, meaning: "Selected option text, or the badge text inside a table cell.", required: false },
        state: S_INPUT,
        actions: A_SET_VALUE_SELECT,
        aria_role: "button",
        aria_notes: "Dialog and toolbar triggers are buttons labelled by `aria-label`/`aria-labelledby` with options in `title`/`data-options`; table cells render a static badge.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Checkbox,
        summary: "Checkbox toggle, with choice-row, dialog-field and table-cell forms.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the checkbox label is the label (table cells use it as accessible name).", required: false },
        state: S_TOGGLE,
        actions: A_CLICK_FOCUS_KEY,
        aria_role: "checkbox",
        aria_notes: "`role=\"checkbox\"` with `aria-checked`; table-cell variant uses `aria-label`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Radio,
        summary: "Radio button choice row.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the radio label is the label.", required: false },
        state: S_TOGGLE,
        actions: A_CLICK_FOCUS_KEY,
        aria_role: "radio",
        aria_notes: "`role=\"radio\"` with `aria-checked`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Switch,
        summary: "On/off switch row.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the switch label is the label.", required: false },
        state: S_TOGGLE,
        actions: A_CLICK_FOCUS_KEY,
        aria_role: "switch",
        aria_notes: "`role=\"switch\"` with `aria-checked`; dialog variant uses `role=\"checkbox\"`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Table,
        summary: "Data table with column metadata, row selection, expansion, tree depth and pagination slicing.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "sticky", doc: "Sticky header styling." },
                FlagSpec { name: "virtual", doc: "Virtualized table styling." },
                FlagSpec { name: "dense", doc: "Compact row density." },
                FlagSpec { name: "striped", doc: "Alternating row striping." },
            ],
            &[
                PropSpec::new("page", ValueConstraint::int(1, 1_000_000), "1-based page number (requires `page-size`)."),
                PropSpec::new("page-size", ValueConstraint::int(1, 500), "Rows per page; slices rows when present."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; columns and rows are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "grid",
        aria_notes: "Rendered as `<table role=\"grid\">` with `<th scope=\"col\">` headers and native row/cell elements.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::ColumnHeader,
        summary: "Table column header with width, pinning, visibility and sort direction.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "hidden", doc: "Hide the column from the table." }],
            &[
                PropSpec::new("w", ValueConstraint::int(32, 960), "Column width in pixels."),
                PropSpec::new("pin", ValueConstraint::one_of(PIN_VALUES), "Pin the column to the left or right edge."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::Enum(SORT_VALUES), meaning: "Optional sort direction: `asc` or `desc` (requires the Click action to render as a sortable header).", required: false },
        state: S_COLUMN_HEADER,
        actions: A_COLUMN_HEADER,
        aria_role: "columnheader",
        aria_notes: "Native `<th scope=\"col\">`; sortable headers wrap a button with sort arrows.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Row,
        summary: "Table row (also used as a horizontal layout row).",
        description: DescriptionSchema::tokens(
            &[],
            &[PropSpec::new("depth", ValueConstraint::int(0, 256), "Tree indentation depth for table rows.")],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; row cells/children carry values.", required: false },
        state: S_ROW,
        actions: A_ROW,
        aria_role: "row",
        aria_notes: "Table rows render as `<tr>`; layout rows render a horizontal flex row. Expanded rows add a detail row.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Cell,
        summary: "Table data cell with text or monospace formatting and optional inline editing.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Cell text; empty cells render an em dash in monospace columns.", required: false },
        state: S_INTERACTIVE_FOCUSED,
        actions: A_EDIT_CELL,
        aria_role: "cell",
        aria_notes: "Native `<td>`; editable cells expose `data-editable` and `data-value` hooks.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Tag,
        summary: "Small label tag with an optional tone dot and selected state.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "ink", doc: "Ink-coloured status dot." },
                FlagSpec { name: "slate", doc: "Slate-coloured status dot." },
                FlagSpec { name: "low", doc: "Low-contrast status dot." },
                FlagSpec { name: "live", doc: "Live (green) status dot." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the tag caption is the label.", required: false },
        state: S_SELECTABLE,
        actions: A_CLICK_SELECT_SELECTABLE,
        aria_role: "none",
        aria_notes: "Rendered as a span; selected tags add `aria-pressed=\"true\"`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Avatar,
        summary: "User/entity avatar with initials fallback, image source, size and presence status.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "sm", doc: "Small avatar." },
                FlagSpec { name: "md", doc: "Medium (default) avatar." },
                FlagSpec { name: "lg", doc: "Large avatar." },
                FlagSpec { name: "online", doc: "Online presence status." },
                FlagSpec { name: "away", doc: "Away presence status." },
                FlagSpec { name: "offline", doc: "Offline presence status." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::ImageSource, meaning: "Optional image URL through the safe image allowlist; otherwise initials derived from the label.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "img",
        aria_notes: "`role=\"img\"` with `aria-label` and `title` set to the node label.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Progress,
        summary: "Linear or circular progress indicator; missing value renders indeterminate.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "circular", doc: "Render as a circular ring." }],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::Percent, meaning: "Progress percentage 0..100 (trailing `%` accepted); absent means indeterminate.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "progressbar",
        aria_notes: "`aria-valuenow/min/max` for determinate progress; `aria-valuetext=\"loading\"` when indeterminate.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Spinner,
        summary: "Loading spinner in small, default or large size.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "sm", doc: "Small spinner." },
                FlagSpec { name: "md", doc: "Medium (default) spinner." },
                FlagSpec { name: "lg", doc: "Large spinner." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the label is the accessible name.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "progressbar",
        aria_notes: "`role=\"progressbar\"` with `aria-label`; animation respects reduced motion.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Skeleton,
        summary: "Loading placeholder line, title, circle, pill or block.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "line", doc: "Single text line (default)." },
                FlagSpec { name: "title", doc: "Title-sized placeholder." },
                FlagSpec { name: "circle", doc: "Circular placeholder." },
                FlagSpec { name: "pill", doc: "Pill-shaped placeholder." },
                FlagSpec { name: "block", doc: "Rectangular block placeholder." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::CssLength, meaning: "Optional CSS width for the placeholder, e.g. `46%` or `120px`.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Decorative placeholder hidden with `aria-hidden=\"true\"`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Scrollbar,
        summary: "Custom scrollbar track/thumb, optionally wrapping real scroll content.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "horizontal", doc: "Horizontal orientation." }],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::Number, meaning: "Thumb position ratio in 0..1; parsed as a number and clamped.", required: false },
        state: S_SCROLLBAR,
        actions: A_SCROLLBAR,
        aria_role: "scrollbar",
        aria_notes: "`role=\"scrollbar\"`, `aria-orientation`, `aria-valuenow/min/max`; with children wraps a focusable scroll view.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Card,
        summary: "Section card with a title and body children.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "wide", doc: "Span both columns in the page grid." }],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the card title is the label.", required: false },
        state: S_CARD,
        actions: A_CARD,
        aria_role: "region",
        aria_notes: "Rendered as a `<section>` with an `<h3>` title; no explicit ARIA role.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Banner,
        summary: "Inline status banner with title, body copy, optional navigation and busy state.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "inverse", doc: "Inverted colour treatment." }],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Optional body copy rendered under the title.", required: false },
        state: S_BUSY,
        actions: A_NONE,
        aria_role: "status",
        aria_notes: "`role=\"status\"`; busy swaps the marker for a spinner and adds `is-busy`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Tooltip,
        summary: "Tooltip bubble; rendered inline inside an IconButton or as a static specimen.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "top", doc: "Place the bubble above (default)." },
                FlagSpec { name: "bottom", doc: "Place the bubble below." },
                FlagSpec { name: "left", doc: "Place the bubble to the left." },
                FlagSpec { name: "right", doc: "Place the bubble to the right." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Optional rich body text shown under the title.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "tooltip",
        aria_notes: "`role=\"tooltip\"` with a stable id; the parent control references it via `aria-describedby`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Dialog,
        summary: "Modal dialog with form fields, actions and a title.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; fields and buttons are children.", required: false },
        state: S_NONE,
        actions: A_DIALOG,
        aria_role: "dialog",
        aria_notes: "`role=\"dialog\"` with `aria-modal=\"true\"` and `aria-label` from the node label.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Drawer,
        summary: "Side sheet overlay anchored right by default, left with the `left` token.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "left", doc: "Anchor the drawer to the left." }],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; drawer content is children.", required: false },
        state: S_NONE,
        actions: A_DIALOG,
        aria_role: "dialog",
        aria_notes: "Rendered as an `<aside class=\"drawer\" role=\"dialog\" aria-modal=\"true\" aria-label=...>` over a scrim.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Status,
        summary: "Inline status row used as a table empty-state message.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the message is the label.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Inside a table with no rows, the label fills the empty-row message.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Empty,
        summary: "Empty-state panel with title, supporting copy and optional action children.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the title is the label.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "status",
        aria_notes: "`role=\"status\"`; description renders as supporting copy.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Toast,
        summary: "Transient notification toast with optional action children.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the toast message is the label.", required: false },
        state: S_INTERACTIVE_FOCUSED,
        actions: A_TOAST,
        aria_role: "status",
        aria_notes: "`role=\"status\"`; stacked toasts render in a `toast-stack` container.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::List,
        summary: "Vertical list container with optional virtualization styling and max height.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "virtual", doc: "Apply the virtualized list style." }],
            &[PropSpec::new("max-h", ValueConstraint::int(32, 4096), "Maximum height in pixels.")],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; items are children.", required: false },
        state: S_LIST,
        actions: A_SCROLL,
        aria_role: "list",
        aria_notes: "`role=\"list\"`; the label is used as `aria-label` when present.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::ListItem,
        summary: "List item with optional title/description, swipe hint, tree children or breadcrumb/menu use.",
        description: DescriptionSchema::mixed(
            &[FlagSpec { name: "swipe", doc: "Apply the swipe-action item style." }],
            &[PropSpec::new("gap", ValueConstraint::int(0, 96), "Gap token accepted in description; excluded from detail text.")],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the item title is the label and free description is detail copy.", required: false },
        state: S_ROW,
        actions: A_REORDERABLE,
        aria_role: "listitem",
        aria_notes: "`role=\"listitem\"`; inside TreeView children render as `role=\"treeitem\"` with `aria-expanded`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::TabList,
        summary: "Container of tab buttons.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; tabs are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "tablist",
        aria_notes: "`role=\"tablist\"` with `aria-label` from the node label.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Tab,
        summary: "Selectable tab button.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::IconName, meaning: "Optional icon name when used as a navigation item; otherwise unused (the tab caption is the label).", required: false },
        state: S_SELECTABLE,
        actions: A_REORDERABLE,
        aria_role: "tab",
        aria_notes: "`role=\"tab\"` with `aria-selected`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Separator,
        summary: "Horizontal rule or vertical separator.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "vertical", doc: "Render a vertical separator." }],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "separator",
        aria_notes: "Horizontal uses `<hr role=\"separator\">`; vertical uses `aria-orientation=\"vertical\"`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Stack,
        summary: "Vertical stack container aligning children within a grid cell.",
        description: DescriptionSchema::tokens(ROLE_ALIGNMENT_FLAGS, &[]),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; children carry content.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "group",
        aria_notes: "`role=\"group\"` with `aria-label` when the label is non-empty; alignment maps to CSS align/justify items.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Positioned,
        summary: "Positioned child inside a Stack, using Stack alignment tokens or absolute edge offsets.",
        description: DescriptionSchema::tokens(
            ROLE_ALIGNMENT_FLAGS,
            &[
                PropSpec::new("top", ValueConstraint::Offset, "Top offset in pixels or percent from the parent edge; implies absolute positioning."),
                PropSpec::new("right", ValueConstraint::Offset, "Right offset in pixels or percent from the parent edge; implies absolute positioning."),
                PropSpec::new("bottom", ValueConstraint::Offset, "Bottom offset in pixels or percent from the parent edge; implies absolute positioning."),
                PropSpec::new("left", ValueConstraint::Offset, "Left offset in pixels or percent from the parent edge; implies absolute positioning."),
                PropSpec::new("x", ValueConstraint::Offset, "Horizontal offset alias for `left` (pixels or percent)."),
                PropSpec::new("y", ValueConstraint::Offset, "Vertical offset alias for `top` (pixels or percent)."),
                PropSpec::new("offset-x", ValueConstraint::Offset, "Horizontal offset alias for `left` (pixels or percent)."),
                PropSpec::new("offset-y", ValueConstraint::Offset, "Vertical offset alias for `top` (pixels or percent)."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; children carry content.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Rendered as a plain div with `align-self`/`justify-self` alignment or absolute `top`/`right`/`bottom`/`left` offsets.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Grid,
        summary: "Responsive column grid with configurable columns and gap.",
        description: DescriptionSchema::tokens(
            &[],
            &[
                PropSpec::new("cols", ValueConstraint::int(1, 12), "Column count; falls back to `value`, then 2."),
                PropSpec::new("gap", ValueConstraint::int(0, 96), "Gap in pixels; defaults to 12."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::Integer, meaning: "Fallback column count when the `cols` token is absent.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "group",
        aria_notes: "`role=\"group\"` with `aria-label` when the label is non-empty; lays children out on a CSS grid.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Wrap,
        summary: "Wrapping flex row with gap and cross-axis alignment.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "start", doc: "Align items to the start." },
                FlagSpec { name: "center", doc: "Center items (default)." },
                FlagSpec { name: "end", doc: "Align items to the end." },
            ],
            &[PropSpec::new("gap", ValueConstraint::int(0, 96), "Gap in pixels; defaults to 12.")],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; children carry content.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "group",
        aria_notes: "`role=\"group\"` with `aria-label` when the label is non-empty.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Padding,
        summary: "Padding container with independent horizontal, vertical and per-side spacing.",
        description: DescriptionSchema::tokens(
            &[],
            &[
                PropSpec::new("p", ValueConstraint::int(0, 256), "Base padding for all sides (falls back to `value`, then 12)."),
                PropSpec::new("px", ValueConstraint::int(0, 256), "Left/right padding; defaults to the base."),
                PropSpec::new("py", ValueConstraint::int(0, 256), "Top/bottom padding; defaults to the base."),
                PropSpec::new("pt", ValueConstraint::int(0, 256), "Top padding; defaults to `py`."),
                PropSpec::new("pr", ValueConstraint::int(0, 256), "Right padding; defaults to `px`."),
                PropSpec::new("pb", ValueConstraint::int(0, 256), "Bottom padding; defaults to `py`."),
                PropSpec::new("pl", ValueConstraint::int(0, 256), "Left padding; defaults to `px`."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::Integer, meaning: "Fallback base padding in pixels when the `p` token is absent.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Rendered as a plain div with inline padding style.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Spacer,
        summary: "Flexible spacer occupying remaining space in a row or stack.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Decorative `aria-hidden=\"true\"` div.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Scroll,
        summary: "Scrollable viewport in vertical or horizontal orientation with max size bounds.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "horizontal", doc: "Scroll horizontally instead of vertically." }],
            &[
                PropSpec::new("max-h", ValueConstraint::int(32, 4096), "Maximum height in pixels for vertical scrolling."),
                PropSpec::new("max-w", ValueConstraint::int(32, 4096), "Maximum width in pixels for horizontal scrolling."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::Integer, meaning: "Fallback max height/width in pixels when the matching token is absent.", required: false },
        state: S_HOVER_FOCUSED,
        actions: A_SCROLL,
        aria_role: "group",
        aria_notes: "Focusable `role=\"group\"` with `tabindex=\"0\"` and `aria-label` when labelled.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Icon,
        summary: "Standalone line icon with size and tone tokens.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "sm", doc: "Small icon." },
                FlagSpec { name: "lg", doc: "Large icon." },
                FlagSpec { name: "muted", doc: "Muted tone." },
                FlagSpec { name: "accent", doc: "Accent tone." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::IconName, meaning: "Icon name from the built-in line icon set; defaults to `plus`.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "img",
        aria_notes: "Labelled icons use `role=\"img\"` with `aria-label`; unlabelled icons are `aria-hidden=\"true\"`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Image,
        summary: "Responsive image with safe-source allowlist and fallback placeholder.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "sm", doc: "Small default size (48x48)." },
                FlagSpec { name: "md", doc: "Medium default size (120x80)." },
                FlagSpec { name: "lg", doc: "Large default size (180x120)." },
                FlagSpec { name: "rounded", doc: "Rounded corners." },
                FlagSpec { name: "circle", doc: "Circular crop with equal width/height." },
                FlagSpec { name: "contain", doc: "Preserve aspect ratio inside the box." },
            ],
            &[
                PropSpec::new("w", ValueConstraint::int(16, 640), "Width in pixels."),
                PropSpec::new("h", ValueConstraint::int(16, 640), "Height in pixels."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::ImageSource, meaning: "Image source through the safe image allowlist (http/https, relative paths, safe data:image/*); unsafe or missing URLs fall back to a placeholder.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "img",
        aria_notes: "Image alt text is the node label; fallback placeholder uses `role=\"img\"` with the same label.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Badge,
        summary: "Standalone count/label badge or dot marker wrapping children.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "dot", doc: "Render a dot-only marker." },
                FlagSpec { name: "accent", doc: "Accent tone." },
                FlagSpec { name: "muted", doc: "Muted tone." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Marker text/count; when absent a standalone badge falls back to the label and a wrapping badge uses a dot.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Rendered as spans; when wrapping children the label is exposed with `aria-label`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Slider,
        summary: "Range slider with numeric bounds, step, suffix and live output.",
        description: DescriptionSchema::tokens(
            &[],
            &[
                PropSpec::new("min", ValueConstraint::number(-1.0e9, 1.0e9), "Minimum value; defaults to 0."),
                PropSpec::new("max", ValueConstraint::number(-1.0e9, 1.0e9), "Maximum value; defaults to 100."),
                PropSpec::new("step", ValueConstraint::number(0.000_001, 1.0e9), "Positive step; non-positive values fall back to 1."),
                PropSpec::new("suffix", ValueConstraint::Text, "Text appended to the output value."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::Number, meaning: "Current numeric value, clamped to min..max.", required: false },
        state: S_SLIDER,
        actions: A_SET_VALUE,
        aria_role: "slider",
        aria_notes: "Native `<input type=\"range\">` tied to its label and paired with an output element.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::NumberInput,
        summary: "Numeric input with optional bounds, step and prefix/suffix affixes.",
        description: DescriptionSchema::tokens(
            &[],
            &[
                PropSpec::new("min", ValueConstraint::number(-1.0e9, 1.0e9), "Minimum allowed value attribute."),
                PropSpec::new("max", ValueConstraint::number(-1.0e9, 1.0e9), "Maximum allowed value attribute."),
                PropSpec::new("step", ValueConstraint::number(0.000_001, 1.0e9), "Positive step attribute."),
                PropSpec::new("prefix", ValueConstraint::Text, "Affix text before the input."),
                PropSpec::new("suffix", ValueConstraint::Text, "Affix text after the input."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::Number, meaning: "Current numeric text value.", required: false },
        state: S_INPUT,
        actions: A_SET_VALUE_TEXT,
        aria_role: "spinbutton",
        aria_notes: "Native `<input type=\"number\">` tied to its label; `aria-invalid` from `state.invalid`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Search,
        summary: "Search input with leading icon and optional result list in a listbox panel.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Current search query text.", required: false },
        state: S_INPUT,
        actions: A_SET_TEXT,
        aria_role: "searchbox",
        aria_notes: "Native `<input type=\"search\">`; child results render in a `role=\"listbox\"` panel.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::MultiSelect,
        summary: "Multi-choice selector rendered as a checkbox list or a compact trigger summary.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; selected options are child nodes with checked state.", required: false },
        state: S_MULTISELECT,
        actions: A_MULTISELECT,
        aria_role: "group",
        aria_notes: "Closed state renders a trigger button with `aria-expanded=\"false\"` and selected count; open list is a labelled group.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::SegmentedButton,
        summary: "Segmented control whose Button children act as single-select segments.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; selected state lives on child segments.", required: false },
        state: S_NONE,
        actions: A_CLICK_SELECT_FOCUS_KEY,
        aria_role: "group",
        aria_notes: "`role=\"group\"`; children expose `aria-pressed` from their selected state.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::DatePicker,
        summary: "Calendar date picker with month navigation and selected-date footer.",
        description: DescriptionSchema::tokens(
            &[],
            &[PropSpec::new("month", ValueConstraint::YearMonth, "Initial or fallback month (YYYY-MM) when no date value is set.")],
        ),
        value: ValueSpec { kind: ValueKind::Date, meaning: "Selected date in `YYYY-MM-DD` form.", required: false },
        state: S_INPUT_SIMPLE,
        actions: A_SET_VALUE_CLICK,
        aria_role: "group",
        aria_notes: "`role=\"group\"` with `aria-label`; day buttons use `aria-current=\"date\"` for the selection.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::TimePicker,
        summary: "Time input with step granularity.",
        description: DescriptionSchema::tokens(
            &[],
            &[PropSpec::new("step", ValueConstraint::int(1, 3600), "Step in seconds; defaults to 60.")],
        ),
        value: ValueSpec { kind: ValueKind::Time, meaning: "Time value in `HH:MM` form.", required: false },
        state: S_INPUT_SIMPLE,
        actions: A_SET_VALUE_TEXT,
        aria_role: "textbox",
        aria_notes: "Native `<input type=\"time\">` tied to its label.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::PopupMenu,
        summary: "Anchored menu of button and static list-item entries; hidden when `expanded=false`.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; menu entries are children.", required: false },
        state: S_EXPANDED,
        actions: A_MENU,
        aria_role: "menu",
        aria_notes: "`role=\"menu\"` containing `role=\"menuitem\"` buttons; hidden when `state.expanded == Some(false)`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::BottomSheet,
        summary: "Bottom modal sheet with title, subtitle and body children; hidden when `expanded=false`.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; sheet content is children.", required: false },
        state: S_EXPANDED,
        actions: A_DIALOG,
        aria_role: "dialog",
        aria_notes: "`role=\"dialog\"` with `aria-modal=\"true\"` over a scrim; description renders as subtitle.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::LoadingOverlay,
        summary: "Loading overlay with spinner, title and optional detail copy.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the label defaults to `Loading`.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "status",
        aria_notes: "`role=\"status\"` with `aria-live=\"polite\"`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::ConfirmDialog,
        summary: "Confirmation alert dialog with message and action children; hidden when `expanded=false`.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the dialog title is the label and description is the message.", required: false },
        state: S_EXPANDED,
        actions: A_DIALOG,
        aria_role: "alertdialog",
        aria_notes: "`role=\"alertdialog\"` with `aria-modal=\"true\"`; label defaults to `Confirm`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Form,
        summary: "Form container grouping field and action children.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; fields are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "form",
        aria_notes: "`role=\"form\"` with `aria-label` when the label is non-empty.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::FormField,
        summary: "Form field wrapper with label, hint and error message around a control child.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the control child carries the value.", required: false },
        state: S_INVALID,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Field grouping div; `state.invalid` renders a `role=\"alert\"` error message.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Pagination,
        summary: "Page navigation with previous/next and numbered page buttons.",
        description: DescriptionSchema::tokens(
            &[],
            &[PropSpec::new("pages", ValueConstraint::int(1, 1_000_000), "Total page count; defaults to 1.")],
        ),
        value: ValueSpec { kind: ValueKind::Integer, meaning: "Current 1-based page number, clamped to 1..pages.", required: false },
        state: S_ENABLED_FOCUSED,
        actions: A_SET_VALUE_CLICK,
        aria_role: "navigation",
        aria_notes: "`<nav role=\"navigation\">` labelled from the label or `Pagination`; current page uses `aria-current=\"page\"`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::ExpansionTile,
        summary: "Collapsible section with header button, subtitle and expanded body children.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the section title is the label and description is the subtitle.", required: false },
        state: S_EXPANDABLE,
        actions: A_CLICK_FOCUS_KEY,
        aria_role: "group",
        aria_notes: "Header button exposes `aria-expanded`; body children render only when `expanded == Some(true)`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Breadcrumb,
        summary: "Breadcrumb navigation; the last child is the current page.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; crumbs are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "navigation",
        aria_notes: "`<nav role=\"navigation\">`; the last crumb gets `aria-current=\"page\"`, clickable crumbs with Click become buttons.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::TreeView,
        summary: "Hierarchical tree whose ListItem children render as tree items with expandable groups.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; tree nodes are children.", required: false },
        state: S_NONE,
        actions: A_SCROLL,
        aria_role: "tree",
        aria_notes: "Root is `role=\"tree\"`; nested ListItem children use `role=\"treeitem\"` and `aria-expanded` when they have children.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Stepper,
        summary: "Ordered step list where the selected child marks the current step and earlier steps are done.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; steps are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "list",
        aria_notes: "`<ol>` step list; child descriptions render as subtitles.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Chip,
        summary: "Filter/choice/input/action chip with selected state and optional dismiss button.",
        description: DescriptionSchema::tokens(
            &[
                FlagSpec { name: "filter", doc: "Filter chip variant." },
                FlagSpec { name: "choice", doc: "Choice chip variant." },
                FlagSpec { name: "input", doc: "Input chip that shows a dismiss button." },
                FlagSpec { name: "action", doc: "Action chip variant." },
                FlagSpec { name: "dismissible", doc: "Show a dismiss button on non-input chips." },
            ],
            &[],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the chip caption is the label.", required: false },
        state: S_SELECTABLE,
        actions: A_CHIP,
        aria_role: "button",
        aria_notes: "Interactive chips render as buttons with `aria-pressed`; static/dismissible chips render a span with a trailing remove button.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Upload,
        summary: "File drop zone with title, helper copy and action children.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the title is the label and description is helper copy.", required: false },
        state: S_UPLOAD,
        actions: A_UPLOAD,
        aria_role: "group",
        aria_notes: "`role=\"group\"` with `aria-label`; description renders as helper copy.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::ColorPicker,
        summary: "Native colour input with hex value display.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Color, meaning: "Hex colour (`#RGB` or `#RRGGBB`); defaults to `#171717` when invalid.", required: false },
        state: S_INPUT_SIMPLE,
        actions: A_SET_VALUE_CLICK,
        aria_role: "none",
        aria_notes: "Native `<input type=\"color\">` tied to its label.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Rating,
        summary: "Star rating with configurable star count.",
        description: DescriptionSchema::tokens(
            &[],
            &[PropSpec::new("max", ValueConstraint::int(1, 10), "Number of stars; defaults to 5.")],
        ),
        value: ValueSpec { kind: ValueKind::Number, meaning: "Current rating value in 0..=max.", required: false },
        state: S_ENABLED_FOCUSED,
        actions: A_SET_VALUE_CLICK,
        aria_role: "group",
        aria_notes: "`role=\"group\"`; each star button has an `aria-label` of the form `N of max`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::TagInput,
        summary: "Comma-separated tag input with removable-looking tag items and placeholder.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Comma-separated tag list rendered as tag items.", required: false },
        state: S_INPUT,
        actions: A_SET_TEXT,
        aria_role: "textbox",
        aria_notes: "The editable field is a text input tied to its label; description is the placeholder.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::MaskedInput,
        summary: "Text input with a mask placeholder and maxlength derived from the mask.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Current formatted value.", required: false },
        state: S_INPUT_SIMPLE,
        actions: A_SET_TEXT,
        aria_role: "textbox",
        aria_notes: "Text input tied to its label; description is the mask/placeholder (defaults to `XXXX-XXXX`).",
        label_required: true,
    },
    ComponentSchema {
        role: Role::OtpInput,
        summary: "One-time-code input with configurable code length.",
        description: DescriptionSchema::tokens(
            &[],
            &[PropSpec::new("length", ValueConstraint::int(4, 10), "Code length/maxlength; defaults to 6.")],
        ),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Entered one-time code.", required: false },
        state: S_INPUT_SIMPLE,
        actions: A_SET_TEXT,
        aria_role: "textbox",
        aria_notes: "Text input with `autocomplete=\"one-time-code\"` and `aria-label` from the label.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Timeline,
        summary: "Ordered timeline of activity entries.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; entries are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "list",
        aria_notes: "`<ol class=\"trel-timeline\">` with `aria-label` when labelled.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Carousel,
        summary: "Slide carousel with previous/next controls and dot indicators.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Integer, meaning: "Zero-based active slide index, clamped to the child count.", required: false },
        state: S_ENABLED_FOCUSED,
        actions: A_SET_VALUE_CLICK,
        aria_role: "group",
        aria_notes: "`role=\"group\"` with `aria-roledescription=\"carousel\"`; controls expose previous/next labels.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Calendar,
        summary: "Calendar view sharing the DatePicker renderer.",
        description: DescriptionSchema::tokens(
            &[],
            &[PropSpec::new("month", ValueConstraint::YearMonth, "Initial or fallback month (YYYY-MM) when no date value is set.")],
        ),
        value: ValueSpec { kind: ValueKind::Date, meaning: "Selected date in `YYYY-MM-DD` form.", required: false },
        state: S_INPUT_SIMPLE,
        actions: A_SET_VALUE_CLICK,
        aria_role: "group",
        aria_notes: "Identical markup to DatePicker: `role=\"group\"` calendar grid with `aria-current=\"date\"`.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Statistic,
        summary: "Single statistic with label, value and delta/subtitle.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Displayed value; defaults to `-`.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Plain spans; description renders as the delta/subtitle.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::Chart,
        summary: "Simple bar chart from comma-separated numeric values.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::CsvNumbers, meaning: "Comma-separated numeric series; heights are relative to the maximum.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "img",
        aria_notes: "`role=\"img\"` with `aria-label` when labelled; bars expose titles with series index and value.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Heatmap,
        summary: "Heatmap grid from comma-separated intensity levels and column count.",
        description: DescriptionSchema::tokens(
            &[],
            &[PropSpec::new("cols", ValueConstraint::int(1, 52), "Grid column count; defaults to 7.")],
        ),
        value: ValueSpec { kind: ValueKind::CsvNumbers, meaning: "Comma-separated intensity levels rounded/clamped to 0..4.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "img",
        aria_notes: "`role=\"img\"` with `aria-label` when labelled.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::CodeViewer,
        summary: "Code block with optional diff line highlighting and language metadata.",
        description: DescriptionSchema::tokens(
            &[FlagSpec { name: "diff", doc: "Highlight `+`/`-` lines as additions/deletions." }],
            &[PropSpec::new("lang", ValueConstraint::Text, "Language label written to `data-lang`.")],
        ),
        value: ValueSpec { kind: ValueKind::Code, meaning: "Code text; falls back to the label when absent.", required: false },
        state: S_FOCUSED,
        actions: A_FOCUS,
        aria_role: "none",
        aria_notes: "Focusable `<pre tabindex=\"0\">` with `aria-label` from the label or `Code`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::RichText,
        summary: "Basic Markdown-rich text supporting headings, lists, quotes, code, emphasis and safe links.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Markdown, meaning: "Markdown source; falls back to the label when absent.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "All text and attributes are HTML-escaped; links pass the safe-link allowlist.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::TabPanel,
        summary: "Tab content panel shown only when selected.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; panel body is children.", required: false },
        state: S_SELECTED,
        actions: A_NONE,
        aria_role: "tabpanel",
        aria_notes: "`role=\"tabpanel\"`; hidden unless `state.selected` is true.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Popover,
        summary: "Anchored popover panel with title, body copy and children.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; title is the label and description is body copy.", required: false },
        state: S_NONE,
        actions: A_DIALOG,
        aria_role: "dialog",
        aria_notes: "`role=\"dialog\"` with `aria-label` when labelled.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::HoverCard,
        summary: "Hover card variant of Popover with rich preview content.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; title is the label and description is body copy.", required: false },
        state: S_NONE,
        actions: A_DIALOG,
        aria_role: "dialog",
        aria_notes: "`role=\"dialog\"` styled as a hover card.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::CommandPalette,
        summary: "Command palette with search input, placeholder and command buttons.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; commands are Button children.", required: false },
        state: S_NONE,
        actions: A_CLICK_FOCUS_KEY,
        aria_role: "dialog",
        aria_notes: "`role=\"dialog\"`; search input's `aria-label` defaults to `Command palette`; command list is a `role=\"menu\"`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::ContextMenu,
        summary: "Context menu variant of PopupMenu adding context-menu styling.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; menu entries are children.", required: false },
        state: S_EXPANDED,
        actions: A_MENU,
        aria_role: "menu",
        aria_notes: "Same semantics as PopupMenu: `role=\"menu\"` with `role=\"menuitem\"` entries, hidden when `expanded=false`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::RefreshIndicator,
        summary: "Small inline refreshing indicator with spinner and label.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the label defaults to `Refreshing…`.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "status",
        aria_notes: "`role=\"status\"` with `aria-live=\"polite\"`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::AppBar,
        summary: "Application top bar with title and action children.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the app bar title is the label.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "banner",
        aria_notes: "`<header role=\"banner\">` with a title and grouped actions.",
        label_required: true,
    },
    ComponentSchema {
        role: Role::NavigationBar,
        summary: "Horizontal navigation bar; children render as nav items.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; nav items are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "navigation",
        aria_notes: "`<nav role=\"navigation\">`; selected child items get `aria-current=\"page\"`.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::NavigationRail,
        summary: "Vertical navigation rail sharing NavigationBar item rendering.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; nav items are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "navigation",
        aria_notes: "`<nav role=\"navigation\">` styled as a vertical rail.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::NavigationDrawer,
        summary: "Navigation drawer with optional title and navigation items.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; nav items are children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "navigation",
        aria_notes: "`<nav role=\"navigation\">` with an optional title element.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Scaffold,
        summary: "Page scaffold container for app bar/body composition.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; scaffold content is children.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Plain wrapper div; semantics come from its children.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Map,
        summary: "Map placeholder with location pin, label and formatted coordinates.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::Text, meaning: "Optional coordinate text shown beside the pin.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "img",
        aria_notes: "`role=\"img\"` with `aria-label` when labelled; rendered as a stylized placeholder, not an interactive map.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::WebView,
        summary: "Sandboxed embedded web view accepting only explicit http(s) URLs.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::FrameSource, meaning: "Frame URL; only explicit `http://` or `https://` URLs are allowed, otherwise a blocked fallback renders.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Sandboxed `<iframe>` with a title; unsafe or missing URLs render a labelled fallback.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Video,
        summary: "Native video player with URL allowlist and fallback notice.",
        description: DescriptionSchema::free_text(),
        value: ValueSpec { kind: ValueKind::MediaSource, meaning: "Media URL (http/https, relative paths or safe `data:video`/`data:audio`); unsafe or missing URLs render a fallback.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "none",
        aria_notes: "Native `<video controls>` with `aria-label`; fallback is a labelled placeholder with a note.",
        label_required: false,
    },
    ComponentSchema {
        role: Role::Canvas,
        summary: "Canvas placeholder element with explicit width/height tokens.",
        description: DescriptionSchema::tokens(
            &[],
            &[
                PropSpec::new("w", ValueConstraint::int(16, 1920), "Canvas width in pixels; defaults to 240."),
                PropSpec::new("h", ValueConstraint::int(16, 1080), "Canvas height in pixels; defaults to 140."),
            ],
        ),
        value: ValueSpec { kind: ValueKind::None, meaning: "Unused; the label is the accessible name and fallback content.", required: false },
        state: S_NONE,
        actions: A_NONE,
        aria_role: "img",
        aria_notes: "`<canvas role=\"img\">` with `aria-label` and fallback text.",
        label_required: false,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Role;

    #[test]
    fn schema_table_matches_role_order_and_covers_all_roles() {
        assert_eq!(SCHEMAS.len(), Role::ALL.len());
        assert_eq!(all_schemas().len(), 94);
        for (role, schema) in Role::ALL.iter().zip(all_schemas()) {
            assert_eq!(*role, schema.role, "schema table out of order");
            assert!(!schema.summary.is_empty());
            assert!(!schema.aria_role.is_empty());
            assert!(!schema.value.meaning.is_empty());
            let looked_up = role.schema();
            assert_eq!(looked_up.role, *role);
            assert_eq!(std::ptr::addr_of!(*looked_up), std::ptr::addr_of!(*schema));
            assert!(
                schema.supports_state(StateField::Enabled),
                "{} must accept generic enabled state",
                role.as_str()
            );
        }
    }

    #[test]
    fn component_schemas_serialize_for_external_catalogs() {
        let value = serde_json::to_value(Role::Grid.schema()).unwrap();
        assert_eq!(value["role"], "grid");
        assert_eq!(value["description"]["mode"], "tokens");
        assert_eq!(value["description"]["props"][0]["key"], "cols");
        assert_eq!(
            value["description"]["props"][0]["constraint"]["int"]["min"],
            1
        );
        assert_eq!(
            value["description"]["props"][0]["constraint"]["int"]["max"],
            12
        );
        assert_eq!(value["value"]["kind"], "integer");
        assert_eq!(value["state"][0], "enabled");
        assert_eq!(value["aria_role"], "group");
        let all = serde_json::to_value(all_schemas()).unwrap();
        assert_eq!(all.as_array().unwrap().len(), 94);
    }

    #[test]
    fn node_value_kinds_validate_formats() {
        let cases = [
            (Role::Progress, "61", true),
            (Role::Progress, "61%", true),
            (Role::Progress, "101", false),
            (Role::Progress, "abc", false),
            (Role::DatePicker, "2026-12-25", true),
            (Role::DatePicker, "2026-02-29", false),
            (Role::TimePicker, "09:30", true),
            (Role::TimePicker, "24:00", false),
            (Role::ColorPicker, "#0070F3", true),
            (Role::ColorPicker, "#000", true),
            (Role::ColorPicker, "blue", false),
            (Role::Chart, "1, 2.5, 3", true),
            (Role::Chart, "1, nope", false),
            (Role::Grid, "3", true),
            (Role::Grid, "three", false),
            (Role::Slider, "2.5", true),
            (Role::Slider, "NaN", false),
        ];
        for (role, value, valid) in cases {
            let node = Node::new("node", role, "Label").value(value);
            let diagnostics = node.validate_props();
            assert_eq!(
                diagnostics.is_empty(),
                valid,
                "{} value `{value}` diagnostics: {diagnostics:?}",
                role.as_str()
            );
        }
        let bad = Node::new("date", Role::DatePicker, "Date").value("not-a-date");
        let diagnostic = &bad.validate_props()[0];
        assert_eq!(diagnostic.code(), "props/invalid-value");
        let percentile = Node::new("ring", Role::Progress, "Done").value("120");
        assert_eq!(percentile.validate_props()[0].code(), "props/out-of-range");

        // Generic `enabled` state is accepted on containers and display roles used by generated views.
        let heading = Node::new("heading", Role::Heading, "Title").enabled(false);
        assert!(heading.validate_props().is_empty());
        let cell = Node::new("cell", Role::Cell, "Cell").enabled(false);
        assert!(cell.validate_props().is_empty());
    }

    #[test]
    fn enum_constraints_and_ranges_are_reported() {
        assert_eq!(
            ValueConstraint::one_of(&["left", "right"]).validate("left"),
            Ok(())
        );
        assert_eq!(
            ValueConstraint::one_of(&["left", "right"]).validate("center"),
            Err(ConstraintFailure::Malformed)
        );
        assert_eq!(ValueConstraint::int(1, 12).validate("12"), Ok(()));
        assert_eq!(
            ValueConstraint::int(1, 12).validate("13"),
            Err(ConstraintFailure::OutOfRange)
        );
        assert_eq!(
            ValueConstraint::int(1, 12).validate("0"),
            Err(ConstraintFailure::OutOfRange)
        );
        assert_eq!(
            ValueConstraint::int(1, 12).validate("x"),
            Err(ConstraintFailure::Malformed)
        );
        assert_eq!(ValueConstraint::number(0.0, 10.0).validate("2.5"), Ok(()));
        assert_eq!(
            ValueConstraint::number(0.0, 10.0).validate("NaN"),
            Err(ConstraintFailure::Malformed)
        );
        assert_eq!(
            ValueConstraint::number(0.0, 10.0).validate("-1"),
            Err(ConstraintFailure::OutOfRange)
        );
        assert_eq!(ValueConstraint::YearMonth.validate("2026-12"), Ok(()));
        assert_eq!(
            ValueConstraint::YearMonth.validate("2026-13"),
            Err(ConstraintFailure::Malformed)
        );
        assert_eq!(
            ValueConstraint::YearMonth.validate("Dec 2026"),
            Err(ConstraintFailure::Malformed)
        );
        assert_eq!(
            ValueConstraint::Text.validate(""),
            Err(ConstraintFailure::Malformed)
        );
    }

    #[test]
    fn grid_parse_extracts_flags_props_and_diagnostics() {
        let schema = Role::Grid.schema();
        let parsed = schema.parse(Some("cols=3 gap=8"));
        assert!(parsed.is_valid());
        assert_eq!(parsed.u32("cols"), Some(3));
        assert_eq!(parsed.u32("gap"), Some(8));
        assert!(!parsed.has_flag("cols"));
        assert_eq!(parsed.prop("cols").unwrap().value, "3");

        let parsed = schema.parse(Some("cols=99 gap=x extra=1 unknown"));
        let kinds: Vec<_> = parsed.diagnostics().iter().map(|d| d.code()).collect();
        assert_eq!(
            kinds,
            vec![
                "props/out-of-range",
                "props/invalid-value",
                "props/unknown-prop",
                "props/unknown-token"
            ]
        );
        assert_eq!(parsed.u32("cols"), Some(99));
        assert_eq!(parsed.get("extra"), Some("1"));
        assert!(matches!(
            parsed.diagnostics()[0].kind,
            PropDiagnosticKind::OutOfRange { .. }
        ));
    }

    #[test]
    fn mixed_description_routes_unknown_bare_words_to_free_text() {
        let schema = Role::TextInput.schema();
        let parsed = schema.parse(Some("password maxlength=20 prefix=# Enter your email"));
        assert!(parsed.is_valid());
        assert_eq!(parsed.flags, vec!["password"]);
        assert_eq!(parsed.prop("maxlength").unwrap().value, "20");
        assert_eq!(parsed.free_text, "Enter your email");
        let node = Node::new("f", Role::TextInput, "Email")
            .description("password maxlength=20 prefix=# Enter your email");
        assert!(node.validate_props().is_empty());

        let bad = schema.parse(Some("maxlenght=20 hint"));
        assert_eq!(bad.diagnostics().len(), 1);
        assert_eq!(bad.diagnostics()[0].code(), "props/unknown-prop");
        assert_eq!(bad.free_text, "maxlenght=20 hint");
    }

    #[test]
    fn free_text_roles_do_not_flag_tokens() {
        let parsed = Role::Textarea.schema().parse(Some("Note=anything; a=b c"));
        assert!(parsed.is_valid());
        assert_eq!(parsed.free_text, "Note=anything; a=b c");
    }

    #[test]
    fn node_validation_covers_label_value_state_and_action() {
        let missing_label = Node::new("b", Role::Button, "");
        let diags = missing_label.validate_props();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code(), "props/missing-field");
        assert!(matches!(
            &diags[0].kind,
            PropDiagnosticKind::MissingField { field } if field == "label"
        ));

        let no_icon = Node::new("icon", Role::IconButton, "Search");
        let diags = no_icon.validate_props();
        assert_eq!(diags.len(), 1);
        assert!(matches!(
            &diags[0].kind,
            PropDiagnosticKind::MissingField { field } if field == "value"
        ));

        let mut bad = Node::new("b", Role::Button, "Save")
            .description("small")
            .action(Action::Click)
            .checked(true)
            .busy(true);
        bad.actions.push(Action::Drag);
        let diags = bad.validate_props();
        let codes: Vec<_> = diags.iter().map(|d| d.code()).collect();
        assert!(codes.contains(&"props/unsupported-state"));
        assert!(codes.contains(&"props/unsupported-action"));

        let dup = Node::new("h", Role::ColumnHeader, "Due").value("sideways");
        let diags = dup.validate_props();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code(), "props/invalid-value");
    }

    #[test]
    fn tree_validation_collects_issues_in_preorder() {
        let tree = SemanticTree::new(
            Node::new("app", Role::Window, "Demo")
                .child(Node::new("grid", Role::Grid, "Go").description("bogus")),
        );
        let issues = validate_tree_props(&tree);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].node_id, "grid");
        assert_eq!(issues[0].diagnostic.code(), "props/unknown-token");
        assert!(issues[0].to_string().contains("grid"));
    }

    #[test]
    fn diagnostics_serialize_with_stable_codes() {
        let diag = Role::Grid
            .schema()
            .parse(Some("cols=42"))
            .into_diagnostics()
            .into_iter()
            .next()
            .unwrap();
        let value = serde_json::to_value(&diag).unwrap();
        assert_eq!(value["role"], "grid");
        assert_eq!(value["kind"]["kind"], "out_of_range");
        assert_eq!(value["kind"]["key"], "cols");
        assert_eq!(diag.code(), "props/out-of-range");
        assert!(diag.to_string().starts_with("[props/out-of-range]"));
    }

    #[test]
    fn key_roles_expose_tokens_state_actions_and_aria() {
        let button = Role::Button.schema();
        assert!(button.flag("small").is_some());
        assert!(button.supports_state(StateField::Busy));
        assert!(button.supports_action(Action::Click));
        assert_eq!(button.aria_role, "button");

        let input = Role::TextInput.schema();
        assert_eq!(input.description.mode, DescriptionMode::Mixed);
        assert_eq!(
            input.prop("maxlength").unwrap().constraint,
            ValueConstraint::int(1, 1_000_000)
        );
        assert!(input.supports_state(StateField::ReadOnly));
        assert_eq!(input.value.kind, ValueKind::Text);

        let table = Role::Table.schema();
        assert_eq!(
            table.prop("page-size").unwrap().constraint,
            ValueConstraint::int(1, 500)
        );
        assert_eq!(table.aria_role, "grid");

        let combo = Role::Combobox.schema();
        assert!(combo.supports_action(Action::SetValue));
        assert_eq!(combo.value.kind, ValueKind::Options);

        let cell = Role::Cell.schema();
        assert!(cell.supports_action(Action::SetText));

        let toast = Role::Toast.schema();
        assert!(toast.supports_action(Action::Click));
        assert_eq!(toast.aria_role, "status");

        let badge = Role::Badge.schema();
        assert!(badge.flag("dot").is_some());
        assert!(badge.flag("accent").is_some());

        let grid = Role::Grid.schema();
        assert_eq!(
            grid.prop("cols").unwrap().constraint,
            ValueConstraint::int(1, 12)
        );
        assert_eq!(grid.value.kind, ValueKind::Integer);

        let padding = Role::Padding.schema();
        assert!(padding.prop("p").is_some());
        assert!(padding.prop("pl").is_some());
    }

    #[test]
    fn positioned_schema_accepts_offsets_and_alignment_flags() {
        let schema = Role::Positioned.schema();
        let parsed = schema.parse(Some("top=20 left=30 bottom-right"));
        assert!(parsed.is_valid(), "{:?}", parsed.diagnostics());
        assert_eq!(parsed.u32("top"), Some(20));
        assert_eq!(parsed.u32("left"), Some(30));
        assert_eq!(parsed.flags, vec!["bottom-right"]);

        let edge = schema.parse(Some("bottom=10 right=15"));
        assert!(edge.is_valid(), "{:?}", edge.diagnostics());
        assert_eq!(edge.u32("bottom"), Some(10));
        assert_eq!(edge.u32("right"), Some(15));

        let compiled = schema.compile_props(Some("top=20 left=30"));
        assert!(compiled.is_valid());
        assert_eq!(compiled.int("top"), Some(20));
        assert_eq!(compiled.int("left"), Some(30));
        assert!(compiled.flags().is_empty());

        let bad = schema.parse(Some("top=9000 right=abc mystery=1"));
        let codes: Vec<_> = bad.diagnostics().iter().map(|d| d.code()).collect();
        assert_eq!(
            codes,
            vec![
                "props/out-of-range",
                "props/invalid-value",
                "props/unknown-prop"
            ]
        );

        // Tolerant offset grammar accepted by both HTML and native renderers.
        for description in [
            "top=8px right=10%",
            "top=-10 left=30",
            "x=12 y=50%",
            "offset-x=4px offset-y=20",
        ] {
            let parsed = schema.parse(Some(description));
            assert!(
                parsed.is_valid(),
                "{description}: {:?}",
                parsed.diagnostics()
            );
        }
        for bad in ["top=101%", "right=-9000px", "bottom=abc", "left=1em"] {
            let parsed = schema.parse(Some(bad));
            assert!(!parsed.is_valid(), "{bad} should be rejected");
        }

        let tree = SemanticTree::new(
            Node::new("app", Role::Window, "App").child(
                Node::new("pos", Role::Positioned, "Badge")
                    .description("top=8px right=10% x=2 y=-4")
                    .child(Node::new("badge", Role::Text, "Badge")),
            ),
        );
        assert!(validate_tree_props(&tree).is_empty());
    }

    #[test]
    fn state_field_round_trips() {
        for field in StateField::ALL {
            assert_eq!(StateField::parse(field.as_str()), Some(field));
        }
        assert_eq!(StateField::parse("unknown"), None);
    }
}
