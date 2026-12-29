use crate::schema::{capabilities, json_expr};
use crate::{rs_str, sub, Gen};
use std::fmt::Write;
use trel_spec::FieldType;

pub fn emit(g: &Gen) -> String {
    let state = format!("{}State", g.screen.name);
    let intent = format!("{}Intent", g.screen.name);
    let app = &g.app_struct;
    let dialog = g.dialog.map(|d| d.name.clone());

    let mut s = String::new();
    s.push_str(&g.header);
    let _ = writeln!(
        s,
        "//! Root application state machine for `{}`. Composes screen intents, the modal dialog,\n//! capability metadata and semantic actions.\n",
        g.spec.app.name
    );

    // imports
    let types_imports: Vec<String> = g.record_enums();
    if !types_imports.is_empty() {
        let _ = writeln!(
            s,
            "#[allow(unused_imports)]\nuse super::types::{{{}}};",
            types_imports.join(", ")
        );
    }
    let mut task_items = vec![intent.clone(), state.clone()];
    if !g.sort_cols.is_empty() {
        task_items.push("SortColumn".into());
    }
    let _ = writeln!(
        s,
        "#[allow(unused_imports)]\nuse super::{}::{{{}}};",
        g.screen_snake,
        task_items.join(", ")
    );
    if let (Some(dialog_name), Some(dialog_snake)) = (&dialog, &g.dialog_snake) {
        let _ = writeln!(
            s,
            "use super::{dialog_snake}::{{FormMode, {dialog_name}State}};"
        );
    }
    let _ = writeln!(s, "use serde::{{Deserialize, Serialize}};");
    let _ = writeln!(s, "use serde_json::{{json, Value}};");
    let _ = writeln!(s, "use std::sync::Arc;");
    if g.has_persistent_store() {
        let _ = writeln!(s, "use super::store as persistent_store;");
    }
    let _ = writeln!(s, "use trel::prelude::*;\n");

    let view_state = format!("{}ViewState", g.screen.name);
    let view_state_struct = view_state_struct(g);
    let view_state_expr = view_state_expr(g);
    let full_tree_body = full_tree_body(g);
    let patch_view_body = patch_view_body(g);

    // struct
    let dialog_field = if g.has_dialog() {
        format!(
            "    #[serde(default)]\n    pub dialog: Option<{}State>,\n",
            dialog.clone().unwrap_or_default()
        )
    } else {
        String::new()
    };
    let _ = writeln!(s, "{view_state_struct}");
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"/// Root application state. Serializable so the runtime can snapshot and restore it for undo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct @app@ {
    pub @screen_snake@: @state@,
@dialog_field@    #[serde(skip)]
    view_cache: ViewCache<@view_state@>,
}

impl @app@ {
    fn view_state(&self) -> @view_state@ {
        @view_state_expr@
    }

    /// Builds the complete semantic tree used by `view` and cache rebuilds.
    fn build_full_tree(&self) -> SemanticTree {
@full_tree_body@
    }

    /// Computes an incremental view patch from the cached previous view state.
    fn patch_view(
        &self,
        previous: &SemanticTree,
        old: &@view_state@,
        new: &@view_state@,
    ) -> Option<TreePatch> {
@patch_view_body@
    }

    /// View-cache counters for incremental-view tests and benchmarks.
    pub fn view_cache_stats(&self) -> ViewCacheStats {
        self.view_cache.stats()
    }
}

"#,
            &[
                ("app", app),
                ("screen_snake", &g.screen_snake),
                ("state", &state),
                ("dialog_field", &dialog_field),
                ("view_state", &view_state),
                ("view_state_expr", &view_state_expr),
                ("full_tree_body", &full_tree_body),
                ("patch_view_body", &patch_view_body),
            ]
        )
    );

    // AppInit
    let init_dialog = if g.has_dialog() {
        "\n            dialog: None,\n            view_cache: ViewCache::new(),"
    } else {
        "\n            view_cache: ViewCache::new(),"
    };
    let _ = writeln!(
        s,
        "{}",
        sub(
            r#"impl AppInit for @app@ {
    fn init(cx: &mut Ctx) -> Self {
        Self {
            @screen_snake@: @state@::new(cx),@init_dialog@
        }
    }
@store_config_fn@}

impl App for @app@ {
    fn name(&self) -> &'static str {
        @app_name@
    }

    fn view(&self) -> SemanticTree {
        self.build_full_tree()
    }

    fn view_shared(&self) -> Option<Arc<SemanticTree>> {
        Some(self.view_cache.shared_or_build(self.view_state(), || {
            self.build_full_tree()
        }))
    }

    fn view_patch(&self, previous: &SemanticTree) -> Option<TreePatch> {
        let state = self.view_state();
        self.view_cache
            .patch_state(previous, &state, |old| self.patch_view(previous, old, &state))
    }

    fn describe(&self) -> Value {
        let mut state = self.@screen_snake@.describe_state();
        @describe_dialog@
        json!({ "screen": @screen_name@, "state": state })
    }

    fn state(&self) -> Value {
        let data = self.@screen_snake@.to_state_json();
        @state_dialog@
        json!({ @state_key@: data, "dialog": dialog })
    }

    fn snapshot(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        match serde_json::from_value::<@app@>(snapshot) {
            Ok(restored) => {
                let stats = self.view_cache.stats();
                *self = restored;
                self.view_cache.set_stats(stats);
                Ok(())
            }
            Err(error) => Err(UserError::internal(format!("failed to restore snapshot: {error}"))),
        }
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        capabilities()
    }

    fn invoke(&mut self, intent: &str, input: Value, cx: &mut Ctx) -> Result<TransitionOutcome, UserError> {
        let parsed = @intent@::from_invoke(intent, &input)?;
        self.@screen_snake@.apply(parsed, cx)
    }

    fn on_event(&mut self, @event_param@: HostEvent, _cx: &mut Ctx) -> Result<TransitionOutcome, UserError> {
        @on_event@
    }

    fn transitions_are_atomic(&self) -> bool {
        true
    }

    #[allow(unused_variables, unused_mut)]
    fn act(&mut self, node: &str, action: Action, arg: Option<&str>, cx: &mut Ctx) -> Result<TransitionOutcome, UserError> {
        let need_arg = || arg.ok_or_else(|| UserError::missing_arg(node, action));
        match node {
@static_arms@
            _ => {}
        }
@dynamic_arms@
        Err(UserError::unknown_node(node))
    }
@store_hooks@}

@submit_fn@

@capabilities_fn@
"#,
            &[
                ("app", app),
                ("screen_snake", &g.screen_snake),
                ("state", &state),
                ("init_dialog", init_dialog),
                ("app_name", &rs_str(&g.spec.app.name)),
                (
                    "screen_enabled",
                    if g.has_dialog() {
                        "self.dialog.is_none()"
                    } else {
                        "true"
                    }
                ),
                (
                    "view_children",
                    if g.has_dialog() {
                        "match &self.dialog {\n            Some(form) => vec![screen, form.build_view()],\n            None => vec![screen],\n        }"
                    } else {
                        "vec![screen]"
                    }
                ),
                ("window_label", &rs_str(&g.spec.app.name)),
                ("screen_name", &rs_str(&g.screen.name)),
                ("state_key", &rs_str(&g.screen_snake)),
                ("describe_dialog", &describe_dialog_stmt(g)),
                ("state_dialog", &state_dialog_expr(g)),
                ("intent", &intent),
                (
                    "event_param",
                    if g.delete.is_some() {
                        "event"
                    } else {
                        "_event"
                    }
                ),
                ("on_event", &on_event_body(g)),
                ("static_arms", &static_arms(g)),
                ("dynamic_arms", &dynamic_arms(g)),
                ("submit_fn", &submit_fn(g)),
                ("capabilities_fn", &capabilities_fn(g)),
                ("store_config_fn", &store_config_fn(g)),
                ("store_hooks", &store_hooks(g)),
            ]
        )
    );

    s
}

fn view_state_struct(g: &Gen) -> String {
    let name = format!("{}ViewState", g.screen.name);
    let snake = &g.screen_snake;
    let state = format!("{}State", g.screen.name);
    match g.dialog {
        Some(dialog) => format!(
            "#[derive(Clone, Debug, PartialEq)]\nstruct {name} {{\n    {snake}: {state},\n    dialog: Option<{}State>,\n}}\n",
            dialog.name
        ),
        None => format!(
            "#[derive(Clone, Debug, PartialEq)]\nstruct {name} {{\n    {snake}: {state},\n}}\n"
        ),
    }
}

fn view_state_expr(g: &Gen) -> String {
    let name = format!("{}ViewState", g.screen.name);
    let snake = &g.screen_snake;
    match g.dialog {
        Some(_) => format!(
            "{name} {{\n            {snake}: self.{snake}.clone(),\n            dialog: self.dialog.clone(),\n        }}"
        ),
        None => format!("{name} {{\n            {snake}: self.{snake}.clone(),\n        }}"),
    }
}

fn full_tree_body(g: &Gen) -> String {
    let snake = &g.screen_snake;
    let label = rs_str(&g.spec.app.name);
    match g.dialog {
        Some(_) => format!(
            "        let screen = self.{snake}.build_screen(self.dialog.is_none());\n        let children = match &self.dialog {{\n            Some(form) => vec![screen, form.build_view()],\n            None => vec![screen],\n        }};\n        SemanticTree::new(Node::new(\"app\", Role::Window, {label}).children(children))"
        ),
        None => format!(
            "        let screen = self.{snake}.build_screen(true);\n        SemanticTree::new(Node::new(\"app\", Role::Window, {label}).children(vec![screen]))"
        ),
    }
}

fn patch_view_body(g: &Gen) -> String {
    let snake = &g.screen_snake;
    let screen_id = rs_str(&format!("screens.{}", g.screen.name));
    let root_id = rs_str("app");
    match g.dialog {
        Some(dialog) => {
            let dialog_id = rs_str(&format!("dialog.{}", dialog.name));
            format!(
                r#"        let old_dialog = old.dialog.as_ref();
        let new_dialog = new.dialog.as_ref();
        let enabled_old = old_dialog.is_none();
        let enabled_new = new_dialog.is_none();
        let mut root_ids = vec![{screen_id}.to_string()];
        if old_dialog.is_some() {{
            root_ids.push({dialog_id}.to_string());
        }}
        if previous.root.id != {root_id} || !children_ids_match(&previous.root.children, &root_ids) {{
            return None;
        }}
        let mut ops = Vec::new();
        if !new.{snake}.patch_screen(&old.{snake}, enabled_old, enabled_new, previous, &[0], &mut ops) {{
            return None;
        }}
        match (old_dialog, new_dialog) {{
            (Some(old_form), Some(new_form)) => {{
                if old_form != new_form {{
                    let old_node = previous.root.children.get(1)?;
                    let new_node = new_form.build_view();
                    if !push_node_updates(&mut ops, old_node, &new_node, &[1]) {{
                        return None;
                    }}
                }}
            }}
            (None, Some(new_form)) => {{
                ops.push(NodePatch::Insert {{
                    parent: NodeLocation::root(previous.root.id.clone()),
                    index: 1,
                    node: new_form.build_view(),
                }});
            }}
            (Some(_), None) => {{
                ops.push(NodePatch::Remove {{
                    parent: NodeLocation::root(previous.root.id.clone()),
                    index: 1,
                    id: {dialog_id}.to_string(),
                }});
            }}
            (None, None) => {{}}
        }}
        Some(TreePatch {{
            root: previous.root.id.clone(),
            ops,
        }})"#
            )
        }
        None => format!(
            r#"        let root_ids = vec![{screen_id}.to_string()];
        if previous.root.id != {root_id} || !children_ids_match(&previous.root.children, &root_ids) {{
            return None;
        }}
        let mut ops = Vec::new();
        if !new.{snake}.patch_screen(&old.{snake}, true, true, previous, &[0], &mut ops) {{
            return None;
        }}
        Some(TreePatch {{
            root: previous.root.id.clone(),
            ops,
        }})"#
        ),
    }
}

fn store_config_fn(g: &Gen) -> String {
    if g.has_persistent_store() {
        "\n    fn store_config() -> Option<StoreConfig> {\n        Some(persistent_store::store_config())\n    }\n"
            .to_string()
    } else {
        String::new()
    }
}

fn store_hooks(g: &Gen) -> String {
    if !g.has_persistent_store() {
        return String::new();
    }
    let snake = &g.screen_snake;
    format!(
        r#"
    fn load_from_store(&mut self, store: &mut dyn Store) -> Result<bool, UserError> {{
        let Some(items) = persistent_store::load_items(store)? else {{
            return Ok(false);
        }};
        self.{snake}.items = items;
        Ok(true)
    }}

    fn save_to_store(&self, store: &mut dyn Store) -> Result<(), UserError> {{
        persistent_store::save_items(store, &self.{snake}.items)
    }}
"#
    )
}

fn describe_dialog_stmt(g: &Gen) -> String {
    match g.dialog {
        Some(dialog) => format!(
            "if let Some(object) = state.as_object_mut() {{\n            object.insert(\"dialog\".into(), match &self.dialog {{\n                None => Value::Null,\n                Some(form) => json!({{ \"name\": {}, \"mode\": form.mode.as_str() }}),\n            }});\n        }}",
            rs_str(&dialog.name)
        ),
        None => "if let Some(object) = state.as_object_mut() {\n            object.insert(\"dialog\".into(), Value::Null);\n        }"
            .to_string(),
    }
}

fn state_dialog_expr(g: &Gen) -> String {
    match g.dialog {
        Some(dialog) => format!(
            "let dialog = match &self.dialog {{\n            None => Value::Null,\n            Some(form) => json!({{\n                \"name\": {},\n                \"mode\": form.mode.as_str(),\n{}\n                \"errors\": form.errors,\n            }}),\n        }};",
            rs_str(&dialog.name),
            dialog_state_fields(g)
        ),
        None => "let dialog = Value::Null;".to_string(),
    }
}

fn dialog_state_fields(g: &Gen) -> String {
    let Some(dialog) = g.dialog else {
        return String::new();
    };
    let mut lines = Vec::new();
    for name in &dialog.fields {
        let Some(f) = g.record.field(name) else {
            continue;
        };
        let expr = match &f.ty {
            FieldType::Date => format!("form.{}_text", f.name),
            FieldType::Optional(inner) if matches!(**inner, FieldType::Date) => {
                format!("form.{}_text", f.name)
            }
            _ => format!("form.draft.{}", f.name),
        };
        lines.push(format!("                {}: {},", rs_str(&f.name), expr));
    }
    lines.join("\n")
}

fn on_event_body(g: &Gen) -> String {
    if g.delete.is_some() {
        r#"if let HostEvent::TimerFired { name } = event {
            if let Some(rest) = name.strip_prefix("toast:") {
                if let Ok(toast_id) = rest.parse::<u64>() {
                    if self.@screen_snake@.toast.as_ref().map(|toast| toast.id) == Some(toast_id) {
                        self.@screen_snake@.toast = None;
                    }
                }
            }
        }
        Ok(TransitionOutcome::unit())"#
            .replace("@screen_snake@", &g.screen_snake)
    } else {
        "Ok(TransitionOutcome::unit())".to_string()
    }
}

fn static_arms(g: &Gen) -> String {
    let screen = &g.screen.name;
    let snake = &g.screen_snake;
    let intent = format!("{}Intent", screen);
    let mut arms: Vec<String> = Vec::new();

    if g.open_create_from_ui {
        let dialog_name = g.dialog.map(|d| d.name.as_str()).unwrap_or("");
        let form_state = format!("{dialog_name}State");
        let open_body = if g.has_persistent_store() {
            format!(
                "                let mut form = {form_state}::open_create(cx);\n                form.draft.id = self.{snake}.fresh_id(cx);\n                self.dialog = Some(form);"
            )
        } else {
            format!("                self.dialog = Some({form_state}::open_create(cx));")
        };
        arms.push(sub(
            r#"            "screens.@screen@/toolbar/new" => {
@body@
                return Ok(TransitionOutcome::ok(json!({ "dialog": @dialog@ })));
            }"#,
            &[
                ("screen", screen),
                ("dialog", &rs_str(dialog_name)),
                ("body", &open_body),
            ],
        ));
    }
    if g.complete.is_some() && g.screen.table.bulk.iter().any(|b| b == "complete") {
        arms.push(format!(
            "            \"screens.{screen}/toolbar/complete\" => {{\n                return self.{snake}.apply({intent}::Complete {{ ids: None }}, cx);\n            }}"
        ));
    }
    if g.delete.is_some() && g.screen.table.bulk.iter().any(|b| b == "delete") {
        arms.push(format!(
            "            \"screens.{screen}/toolbar/delete\" => {{\n                return self.{snake}.apply({intent}::Delete {{ ids: None }}, cx);\n            }}"
        ));
    }

    // Filter comboboxes
    for f in &g.filter_cols {
        let id = format!("screens.{screen}/toolbar/filter/{}", f.name);
        let bindings = g
            .filter_cols
            .iter()
            .map(|other| {
                if other.name == f.name {
                    format!("{}: Some(value)", other.name)
                } else {
                    format!("{}: None", other.name)
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let arm = match &f.ty {
            FieldType::Bool => {
                let options = if f.name == "done" {
                    "\"All\" | \"all\" => None,\n                    \"Open\" | \"open\" | \"false\" | \"No\" | \"no\" => Some(false),\n                    \"Done\" | \"done\" | \"true\" | \"Yes\" | \"yes\" => Some(true),"
                        .to_string()
                } else {
                    "\"All\" | \"all\" => None,\n                    \"No\" | \"no\" | \"false\" => Some(false),\n                    \"Yes\" | \"yes\" | \"true\" => Some(true),"
                        .to_string()
                };
                let expected = if f.name == "done" {
                    "All, Open, Done"
                } else {
                    "All, No, Yes"
                };
                sub(
                    r#"            "@id@" => {
                let raw = need_arg()?;
                let value: Option<bool> = match raw {
                    @options@
                    _ => return Err(UserError::invalid_input(@expected@).with_field(@field@)),
                };
                return self.@snake@.apply(@intent@::SetFilter { @bindings@ }, cx);
            }"#,
                    &[
                        ("id", &id),
                        ("options", &options),
                        (
                            "expected",
                            &rs_str(&format!("filter must be one of: {expected}")),
                        ),
                        ("field", &rs_str(&f.name)),
                        ("snake", snake),
                        ("intent", &intent),
                        ("bindings", &bindings),
                    ],
                )
            }
            FieldType::Enum(en) => sub(
                r#"            "@id@" => {
                let raw = need_arg()?;
                let value = if raw.eq_ignore_ascii_case("all") {
                    None
                } else {
                    Some(@en@::parse(raw).ok_or_else(|| {
                        UserError::invalid_input(format!("filter must be one of: All, {}", @en@::allowed()))
                            .with_field(@field@)
                    })?)
                };
                return self.@snake@.apply(@intent@::SetFilter { @bindings@ }, cx);
            }"#,
                &[
                    ("id", &id),
                    ("en", en),
                    ("field", &rs_str(&f.name)),
                    ("snake", snake),
                    ("intent", &intent),
                    ("bindings", &bindings),
                ],
            ),
            _ => String::new(),
        };
        if !arm.is_empty() {
            arms.push(arm);
        }
    }

    if g.delete.is_some() {
        arms.push(format!(
            "            \"screens.{screen}/toast\" => {{\n                self.{snake}.toast = None;\n                return Ok(TransitionOutcome::ok(json!({{ \"dismissed\": true }})));\n            }}"
        ));
    }

    // Dialog field + button arms
    if let Some(dialog) = g.dialog {
        let dialog_name = &dialog.name;
        for name in &dialog.fields {
            let Some(f) = g.record.field(name) else {
                continue;
            };
            let node_id = format!("dialog.{dialog_name}/{}", f.name);
            let field = &f.name;
            let screen_snake = snake;
            let arm = match &f.ty {
                FieldType::Text { .. } => sub(
                    r#"            "@id@" => {
                let value = need_arg()?.to_string();
                let Some(form) = self.dialog.as_mut() else {
                    return Err(UserError::new("dialog/not-open", @not_open@));
                };
                form.draft.@field@ = value.clone();
                form.errors.remove(@field_str@);
                return Ok(TransitionOutcome::ok(json!({ "field": @field_str@, "value": value })));
            }"#,
                    &[
                        ("id", &node_id),
                        ("not_open", &rs_str(&format!("{dialog_name} is not open"))),
                        ("field", field),
                        ("field_str", &rs_str(field)),
                    ],
                ),
                FieldType::Date => sub(
                    r#"            "@id@" => {
                let value = need_arg()?.to_string();
                let Some(form) = self.dialog.as_mut() else {
                    return Err(UserError::new("dialog/not-open", @not_open@));
                };
                form.@field@_text = value.clone();
                form.errors.remove(@field_str@);
                return Ok(TransitionOutcome::ok(json!({ "field": @field_str@, "value": value })));
            }"#,
                    &[
                        ("id", &node_id),
                        ("not_open", &rs_str(&format!("{dialog_name} is not open"))),
                        ("field", field),
                        ("field_str", &rs_str(field)),
                    ],
                ),
                FieldType::Optional(inner) if matches!(**inner, FieldType::Date) => sub(
                    r#"            "@id@" => {
                let value = need_arg()?.to_string();
                let Some(form) = self.dialog.as_mut() else {
                    return Err(UserError::new("dialog/not-open", @not_open@));
                };
                form.@field@_text = value.clone();
                form.errors.remove(@field_str@);
                return Ok(TransitionOutcome::ok(json!({ "field": @field_str@, "value": value })));
            }"#,
                    &[
                        ("id", &node_id),
                        ("not_open", &rs_str(&format!("{dialog_name} is not open"))),
                        ("field", field),
                        ("field_str", &rs_str(field)),
                    ],
                ),
                FieldType::Enum(en) => sub(
                    r#"            "@id@" => {
                let raw = need_arg()?;
                let value = @en@::parse(raw).ok_or_else(|| {
                    UserError::invalid_input(format!("{} must be one of: {}", @field_str@, @en@::allowed()))
                        .with_field(@field_str@)
                })?;
                let Some(form) = self.dialog.as_mut() else {
                    return Err(UserError::new("dialog/not-open", @not_open@));
                };
                form.draft.@field@ = value;
                form.errors.remove(@field_str@);
                return Ok(TransitionOutcome::ok(json!({ "field": @field_str@, "value": value.as_str() })));
            }"#,
                    &[
                        ("id", &node_id),
                        ("en", en),
                        ("field", field),
                        ("field_str", &rs_str(field)),
                        ("not_open", &rs_str(&format!("{dialog_name} is not open"))),
                    ],
                ),
                FieldType::Bool => sub(
                    r#"            "@id@" => {
                let Some(form) = self.dialog.as_mut() else {
                    return Err(UserError::new("dialog/not-open", @not_open@));
                };
                form.draft.@field@ = !form.draft.@field@;
                let value = form.draft.@field@;
                form.errors.remove(@field_str@);
                return Ok(TransitionOutcome::ok(json!({ "field": @field_str@, "value": value })));
            }"#,
                    &[
                        ("id", &node_id),
                        ("not_open", &rs_str(&format!("{dialog_name} is not open"))),
                        ("field", field),
                        ("field_str", &rs_str(field)),
                    ],
                ),
                _ => String::new(),
            };
            let _ = screen_snake;
            if !arm.is_empty() {
                arms.push(arm);
            }
        }
        arms.push(format!(
            "            \"dialog.{dialog_name}/primary\" => {{\n                return self.submit_form(cx);\n            }}"
        ));
        arms.push(format!(
            "            \"dialog.{dialog_name}/cancel\" => {{\n                self.dialog = None;\n                return Ok(TransitionOutcome::ok(json!({{ \"cancelled\": true }})));\n            }}"
        ));
    }

    arms.join("\n")
}

fn dynamic_arms(g: &Gen) -> String {
    let screen = &g.screen.name;
    let snake = &g.screen_snake;
    let intent = format!("{}Intent", screen);
    let mut out = String::new();

    if !g.sort_cols.is_empty() {
        let arms = g
            .sort_cols
            .iter()
            .map(|f| {
                format!(
                    "            {:?} => SortColumn::{},",
                    f.name,
                    crate::to_camel(&f.name)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let _ = writeln!(
            out,
            "        if let Some(rest) = node.strip_prefix({}) {{\n            let column = match rest {{\n{}\n                _ => return Err(UserError::unknown_node(node)),\n            }};\n            return self.{snake}.apply({intent}::Sort {{ column, direction: None }}, cx);\n        }}",
            rs_str(&format!("screens.{screen}/table/header/")),
            arms
        );
    }

    // Row sub-actions
    let mut field_arms: Vec<String> = Vec::new();
    if let Some(bool_col) = g.bool_col {
        field_arms.push(format!(
            "                    {:?} => return self.{snake}.apply({intent}::Toggle {{ id }}, cx),",
            bool_col.name
        ));
    }
    if g.open_edit_from_ui {
        let dialog_name = g.dialog.map(|d| d.name.as_str()).unwrap_or("");
        field_arms.push(sub(
            r#"                    "edit" => {
                        let record = self.@snake@.items.iter().find(|row| row.id == id)
                            .ok_or_else(|| UserError::not_found(format!("@noun@ {id} not found")))?;
                        self.dialog = Some(@form_state@::open_edit(record));
                        return Ok(TransitionOutcome::ok(json!({ "dialog": @dialog@, "mode": "edit" })));
                    }"#,
            &[
                ("snake", snake),
                ("noun", &g.noun()),
                ("dialog", &rs_str(dialog_name)),
                ("form_state", &format!("{dialog_name}State")),
            ],
        ));
    }
    if g.edit.is_some() && g.screen.table.inline_edit {
        for f in &g.editable_fields {
            if !g.screen.table.columns.contains(&f.name) {
                continue;
            }
            let bindings = g
                .editable_fields
                .iter()
                .map(|other| {
                    if other.name == f.name {
                        format!("{}: Some(value)", other.name)
                    } else {
                        format!("{}: None", other.name)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let arm = match &f.ty {
                FieldType::Bool => continue, // toggled via the checkbox, not inline-edited
                FieldType::Text { .. } => sub(
                    r#"                    "@field@" => {
                        let value = need_arg()?.to_string();
                        return self.@snake@.apply(@intent@::Edit { id, @bindings@ }, cx);
                    }"#,
                    &[
                        ("field", &f.name),
                        ("snake", snake),
                        ("intent", &intent),
                        ("bindings", &bindings),
                    ],
                ),
                FieldType::Enum(en) => sub(
                    r#"                    "@field@" => {
                        let raw = need_arg()?;
                        let value = @en@::parse(raw).ok_or_else(|| {
                            UserError::invalid_input(format!("{} must be one of: {}", @field_str@, @en@::allowed()))
                                .with_field(@field_str@)
                        })?;
                        return self.@snake@.apply(@intent@::Edit { id, @bindings@ }, cx);
                    }"#,
                    &[
                        ("field", &f.name),
                        ("field_str", &rs_str(&f.name)),
                        ("en", en),
                        ("snake", snake),
                        ("intent", &intent),
                        ("bindings", &bindings),
                    ],
                ),
                FieldType::Date => sub(
                    r#"                    "@field@" => {
                        let raw = need_arg()?.trim().to_string();
                        let value = Date::parse(&raw).ok_or_else(|| {
                            UserError::invalid_input(@msg@).with_field(@field_str@)
                        })?;
                        return self.@snake@.apply(@intent@::Edit { id, @bindings@ }, cx);
                    }"#,
                    &[
                        ("field", &f.name),
                        ("field_str", &rs_str(&f.name)),
                        (
                            "msg",
                            &rs_str(&format!("{} must be a date in YYYY-MM-DD format", f.name)),
                        ),
                        ("snake", snake),
                        ("intent", &intent),
                        ("bindings", &bindings),
                    ],
                ),
                FieldType::Optional(inner) if matches!(**inner, FieldType::Date) => sub(
                    r#"                    "@field@" => {
                        let raw = need_arg()?.trim().to_string();
                        let value = if raw.is_empty() {
                            None
                        } else {
                            Some(Date::parse(&raw).ok_or_else(|| {
                                UserError::invalid_input(@msg@).with_field(@field_str@)
                            })?)
                        };
                        return self.@snake@.apply(@intent@::Edit { id, @bindings@ }, cx);
                    }"#,
                    &[
                        ("field", &f.name),
                        ("field_str", &rs_str(&f.name)),
                        (
                            "msg",
                            &rs_str(&format!("{} must be a date in YYYY-MM-DD format", f.name)),
                        ),
                        ("snake", snake),
                        ("intent", &intent),
                        ("bindings", &bindings),
                    ],
                ),
                _ => String::new(),
            };
            if !arm.is_empty() {
                field_arms.push(arm);
            }
        }
    }

    let _ = writeln!(
        out,
        "{}",
        sub(
            r#"        if let Some(rest) = node.strip_prefix(@row_prefix@) {
            if let Some((id_part, field)) = rest.split_once('/') {
                let id = Uuid::parse_str(id_part).ok_or_else(|| UserError::unknown_node(node))?;
                match field {
@field_arms@
                    _ => {}
                }
            } else {
                let id = Uuid::parse_str(rest).ok_or_else(|| UserError::unknown_node(node))?;
                if !self.@snake@.items.iter().any(|row| row.id == id) {
                    return Err(UserError::not_found(format!("@noun@ {id} not found")));
                }
                let mut selected = self.@snake@.selected.clone();
                if let Some(position) = selected.iter().position(|selected_id| *selected_id == id) {
                    selected.remove(position);
                } else {
                    selected.push(id);
                }
                return self.@snake@.apply(@intent@::Select { ids: selected }, cx);
            }
        }"#,
            &[
                (
                    "row_prefix",
                    &rs_str(&format!("screens.{screen}/table/row/"))
                ),
                ("field_arms", &field_arms.join("\n")),
                ("snake", snake),
                ("noun", &g.noun()),
                ("intent", &intent),
            ]
        )
    );

    out
}

fn submit_fn(g: &Gen) -> String {
    let Some(dialog) = g.dialog else {
        return String::new();
    };
    let dialog_name = &dialog.name;
    let form_state = format!("{dialog_name}State");
    let intent = format!("{}Intent", g.screen.name);
    let snake = &g.screen_snake;
    let _ = intent;

    let mut date_lines = Vec::new();
    let mut assign_lines = Vec::new();
    for name in &dialog.fields {
        let Some(f) = g.record.field(name) else {
            continue;
        };
        match &f.ty {
            FieldType::Optional(inner) if matches!(**inner, FieldType::Date) => {
                date_lines.push(format!(
                    r#"        let {name} = if form.{name}_text.trim().is_empty() {{
            None
        }} else {{
            match Date::parse(form.{name}_text.trim()) {{
                Some(date) => Some(date),
                None => {{
                    form.errors.insert({key}.into(), "must be a date in YYYY-MM-DD format".into());
                    None
                }}
            }}
        }};"#,
                    name = f.name,
                    key = rs_str(&f.name)
                ));
                assign_lines.push(format!(
                    "        form.draft.{name} = {name};",
                    name = f.name
                ));
            }
            FieldType::Date => {
                date_lines.push(format!(
                    r#"        let {name} = match Date::parse(form.{name}_text.trim()) {{
            Some(date) => Some(date),
            None => {{
                let message = if form.{name}_text.trim().is_empty() {{ "is required" }} else {{ "must be a date in YYYY-MM-DD format" }};
                form.errors.insert({key}.into(), message.into());
                None
            }}
        }};"#,
                    name = f.name,
                    key = rs_str(&f.name)
                ));
                assign_lines.push(format!(
                    "        form.draft.{name} = {name}.expect(\"validated date\");",
                    name = f.name
                ));
            }
            _ => {}
        }
    }

    let app_struct = format!("{}App", g.screen.name);
    sub(
        r#"
impl @app@ {
    #[allow(unused_variables)]
    fn submit_form(&mut self, cx: &mut Ctx) -> Result<TransitionOutcome, UserError> {
        let Some(current) = self.dialog.as_ref() else {
            return Err(UserError::new("dialog/not-open", @not_open@));
        };
        let mut form = current.clone();
        form.errors.clear();
@date_lines@
        if !form.errors.is_empty() {
            let errors = form.errors.clone();
            self.dialog = Some(form);
            return Ok(TransitionOutcome::ok(json!({ "saved": false, "errors": errors })));
        }
@assign_lines@
        let draft = form.draft.clone();
        let cleaned = match form.mode {
            FormMode::Create => super::@snake@::clean_create(draft, cx),
            FormMode::Edit => super::@snake@::clean_edit(draft, cx),
        };
        let record = match cleaned {
            Ok(record) => record,
            Err(error) => {
                if let Some(field) = &error.field {
                    form.errors.insert(field.clone(), error.message.clone());
                    let errors = form.errors.clone();
                    self.dialog = Some(form);
                    return Ok(TransitionOutcome::ok(json!({ "saved": false, "errors": errors })));
                }
                return Err(error);
            }
        };
        let id = record.id;
        match form.mode {
            FormMode::Create => {
                self.@snake@.items.push(record);
                self.dialog = None;
                Ok(TransitionOutcome::ok(json!({ "saved": true, "id": id }))
                    .with_delta(json!({ "rows_added": [id] }))
                    .undoable(true))
            }
            FormMode::Edit => {
                let Some(slot) = self.@snake@.items.iter_mut().find(|row| row.id == id) else {
                    return Err(UserError::not_found(format!("@noun@ {id} not found")));
                };
                *slot = record;
                self.dialog = None;
                Ok(TransitionOutcome::ok(json!({ "saved": true, "id": id }))
                    .with_delta(json!({ "rows_updated": [id] }))
                    .undoable(true))
            }
        }
    }
}
"#,
        &[
            ("app", &app_struct),
            ("not_open", &rs_str(&format!("{dialog_name} is not open"))),
            ("date_lines", &date_lines.join("\n")),
            ("assign_lines", &assign_lines.join("\n")),
            ("snake", snake),
            ("noun", &g.noun()),
            ("form_state", &form_state),
        ],
    )
}

fn capabilities_fn(g: &Gen) -> String {
    let caps = capabilities(g);
    let entries: Vec<String> = caps
        .iter()
        .map(|cap| {
            let risk = format!("Risk::{:?}", cap.risk);
            let confirm = format!("Confirm::{:?}", cap.confirm);
            let mut line = format!(
                "        IntentSpec::new({}, {}, {})\n            .schema(json!({}))\n            .risk({})\n            .confirm({})\n            .undoable({})",
                rs_str(&cap.name),
                rs_str(&cap.title),
                rs_str(&cap.description),
                json_expr(&cap.input_schema),
                risk,
                confirm,
                cap.undoable
            );
            if let Some(capability) = &cap.capability {
                line.push_str(&format!("\n            .capability({})", rs_str(capability)));
            }
            if let Some(maps_to) = &cap.maps_to {
                line.push_str(&format!("\n            .maps_to({})", rs_str(maps_to)));
            }
            line.push(',');
            line
        })
        .collect();
    format!(
        "/// Capability manifest: every intent an agent may invoke, with its JSON Schema and policy.\npub fn capabilities() -> Vec<IntentSpec> {{\n    vec![\n{}\n    ]\n}}\n",
        entries.join("\n")
    )
}
